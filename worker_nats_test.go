package main

import (
	"encoding/json"
	"errors"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	"smt/broker"
)

func testSourceBundle(text string) *SourceBundle {
	files := []SourceBundleFile{{Path: "Thing/Thing.st", Data: []byte(text)}}
	return &SourceBundle{Digest: digestSourceBundle(files), Files: files}
}

// A worker with no listener is reached on its spawn subject.  The request
// names the bundle by digest only, and the coordinator then serves the bundle.
func TestSpawnOverNATSSendsBundleByDigest(t *testing.T) {
	withBrokerTestServer(t, func() {
		if err := initBrokerTransport(); err != nil {
			t.Fatal(err)
		} else {
		}
		subject := workerSpawnSubject("w-nats")
		received := make(chan SpawnRequest, 1)
		sub, err := brokerConn.Subscribe(subject, func(msg *broker.Msg) {
			var req SpawnRequest
			json.Unmarshal(msg.Data, &req)
			received <- req
			body, _ := json.Marshal(SpawnResponse{ObjectID: "obj-nats", Subject: brokerSubjectForObject("obj-nats")})
			msg.Respond(body)
		})
		if err != nil {
			t.Fatal(err)
		} else {
			defer sub.Unsubscribe()
		}
		bundle := testSourceBundle("Object subclass: #Thing")
		c := &Coordinator{workers: map[string]*WorkerEntry{"w-nats": {ID: "w-nats", Host: "remote", SpawnSubject: subject}}}
		resp, err := c.spawnRequest(SpawnRequest{ClassName: "Thing", SourceBundle: bundle})
		if err != nil {
			t.Fatalf("spawn over NATS failed: %v", err)
		} else if resp.ObjectID != "obj-nats" {
			t.Fatalf("spawn response = %+v, want obj-nats", resp)
		} else {
		}
		req := <-received
		if req.SourceBundle == nil || req.SourceBundle.Digest != bundle.Digest || len(req.SourceBundle.Files) != 0 {
			t.Fatalf("worker received bundle %+v, want digest %s with no files", req.SourceBundle, bundle.Digest)
		} else {
		}
		rec := httptest.NewRecorder()
		c.handleSourceBundle(rec, httptest.NewRequest(http.MethodGet, "/source-bundle?digest="+bundle.Digest, nil))
		var served SourceBundle
		if err := json.NewDecoder(rec.Body).Decode(&served); err != nil || served.Digest != bundle.Digest || len(served.Files) != 1 {
			t.Fatalf("coordinator served %+v (status %d, decode %v), want the offered bundle", served, rec.Code, err)
		} else {
		}
	})
}

// A worker whose subscription is gone answers with no responders at once; the
// coordinator evicts it and places the object elsewhere without waiting.
func TestSpawnOverNATSNoRespondersEvictsWorker(t *testing.T) {
	withBrokerTestServer(t, func() {
		c := &Coordinator{workers: map[string]*WorkerEntry{
			"a-gone": {ID: "a-gone", Host: "remote", SpawnSubject: workerSpawnSubject("a-gone")},
			"b-live": {ID: "b-live", Host: "127.0.0.1", Port: liveWorker(t, "obj-b")},
		}}
		started := time.Now()
		resp, err := c.spawnRequest(SpawnRequest{ClassName: "Counter", PreferWorker: "a-gone"})
		if err != nil {
			t.Fatalf("spawn failed although b-live was registered: %v", err)
		} else if resp.ObjectID != "obj-b" {
			t.Fatalf("spawn response = %+v, want obj-b from b-live", resp)
		} else if _, ok := c.workers["a-gone"]; ok {
			t.Fatal("worker a-gone, with no NATS responder, is still registered for routing")
		} else if elapsed := time.Since(started); elapsed > 5*time.Second {
			t.Fatalf("spawn took %s; no responders should fail over at once", elapsed)
		} else {
		}
	})
}

// A subject the broker still routes but that nobody answers (seen across a
// leaf-node link after the worker died) fails over after the acknowledgement
// timeout, not the spawn timeout.
func TestSpawnOverNATSSilentWorkerFailsOverAtAckTimeout(t *testing.T) {
	t.Setenv(workerAckTimeoutVar, "300")
	withBrokerTestServer(t, func() {
		if err := initBrokerTransport(); err != nil {
			t.Fatal(err)
		} else {
		}
		subject := workerSpawnSubject("a-silent")
		sub, err := brokerConn.Subscribe(subject, func(*broker.Msg) {})
		if err != nil {
			t.Fatal(err)
		} else {
			defer sub.Unsubscribe()
		}
		c := &Coordinator{workers: map[string]*WorkerEntry{
			"a-silent": {ID: "a-silent", Host: "remote", SpawnSubject: subject},
			"b-live":   {ID: "b-live", Host: "127.0.0.1", Port: liveWorker(t, "obj-b")},
		}}
		started := time.Now()
		resp, err := c.spawnRequest(SpawnRequest{ClassName: "Counter", PreferWorker: "a-silent"})
		if err != nil || resp.ObjectID != "obj-b" {
			t.Fatalf("spawn = %+v, %v; want obj-b from b-live", resp, err)
		} else if _, ok := c.workers["a-silent"]; ok {
			t.Fatal("silent worker a-silent is still registered for routing")
		} else if elapsed := time.Since(started); elapsed > 3*time.Second {
			t.Fatalf("spawn took %s; the 300ms acknowledgement timeout should have failed over", elapsed)
		} else {
		}
	})
}

// A worker that acknowledges and then answers delivers its result.
func TestSpawnOverNATSAcknowledgedResult(t *testing.T) {
	withBrokerTestServer(t, func() {
		if err := initBrokerTransport(); err != nil {
			t.Fatal(err)
		} else {
		}
		w := &Worker{id: "w-ack", children: map[string]*localChild{}}
		subject := workerSpawnSubject(w.id)
		sub, err := brokerConn.Subscribe(subject, func(msg *broker.Msg) {
			msg.RespondMsg(&broker.Msg{Header: broker.Header{spawnAckHeader: []string{"accepted"}}})
			time.Sleep(200 * time.Millisecond)
			body, _ := json.Marshal(SpawnResponse{ObjectID: "obj-ack"})
			msg.Respond(body)
		})
		if err != nil {
			t.Fatal(err)
		} else {
			defer sub.Unsubscribe()
		}
		c := &Coordinator{}
		resp, err := c.spawnOverBroker(&WorkerEntry{ID: w.id, SpawnSubject: subject}, SpawnRequest{ClassName: "Counter"})
		if err != nil || resp.ObjectID != "obj-ack" {
			t.Fatalf("spawn = %+v, %v; want obj-ack after the acknowledgement", resp, err)
		} else {
		}
	})
}

func TestSpawnOverNATSRejectsOversizedRequest(t *testing.T) {
	t.Setenv(brokerMaxCallBytesVar, "64")
	c := &Coordinator{}
	_, err := c.spawnOverBroker(&WorkerEntry{ID: "w", SpawnSubject: "smt.test.worker.w.spawn"}, SpawnRequest{ClassName: strings.Repeat("X", 200)})
	if !errors.Is(err, errSpawnTooLargeForBroker) || errors.Is(err, errWorkerUnreachable) {
		t.Fatalf("oversized spawn error = %v, want errSpawnTooLargeForBroker and not errWorkerUnreachable", err)
	} else {
	}
}

// A worker given a digest it has not cached fetches the bundle from the
// coordinator, checks its digest, and afterwards finds it in its cache.
func TestWorkerCompletesDigestOnlyBundle(t *testing.T) {
	isolateUserCache(t)
	bundle := testSourceBundle("Object subclass: #Fetched")
	fetches := 0
	srv := httptest.NewServer(http.HandlerFunc(func(rw http.ResponseWriter, r *http.Request) {
		fetches++
		if r.URL.Path != "/source-bundle" || r.URL.Query().Get("digest") != bundle.Digest {
			http.Error(rw, "unexpected request "+r.URL.String(), http.StatusNotFound)
		} else {
			json.NewEncoder(rw).Encode(bundle)
		}
	}))
	defer srv.Close()
	w := &Worker{id: "w", coordinatorURL: srv.URL}
	got, err := w.completeSourceBundle(&SourceBundle{Digest: bundle.Digest})
	if err != nil || got.Digest != bundle.Digest || len(got.Files) != 1 {
		t.Fatalf("completeSourceBundle = %+v, %v; want the fetched bundle", got, err)
	} else if _, err := stageSourceBundle(got); err != nil {
		t.Fatalf("stage fetched bundle: %v", err)
	} else {
	}
	again, err := w.completeSourceBundle(&SourceBundle{Digest: bundle.Digest})
	if err != nil || len(again.Files) != 1 || fetches != 1 {
		t.Fatalf("second completion = %+v, %v after %d fetches; want a cache hit and one fetch", again, err, fetches)
	} else {
	}
}

func TestWorkerRejectsBadBundleDigests(t *testing.T) {
	isolateUserCache(t)
	wrong := testSourceBundle("served by a confused coordinator")
	srv := httptest.NewServer(http.HandlerFunc(func(rw http.ResponseWriter, r *http.Request) {
		json.NewEncoder(rw).Encode(wrong)
	}))
	defer srv.Close()
	w := &Worker{id: "w", coordinatorURL: srv.URL}
	requested := testSourceBundle("what the spawn asked for").Digest
	if _, err := w.completeSourceBundle(&SourceBundle{Digest: requested}); err == nil || !strings.Contains(err.Error(), requested) {
		t.Fatalf("mismatched fetched bundle error = %v, want one naming %s", err, requested)
	} else if _, err := w.completeSourceBundle(&SourceBundle{Digest: "../../etc"}); err == nil || !strings.Contains(err.Error(), "not a hex digest") {
		t.Fatalf("path-like digest error = %v, want a hex digest rejection", err)
	} else {
	}
}

func TestSourceBundleEndpointExplainsUnknownDigest(t *testing.T) {
	rec := httptest.NewRecorder()
	(&Coordinator{}).handleSourceBundle(rec, httptest.NewRequest(http.MethodGet, "/source-bundle?digest=abc123", nil))
	if rec.Code != http.StatusNotFound || !strings.Contains(rec.Body.String(), "abc123") {
		t.Fatalf("unknown digest answered %d %q, want 404 naming the digest", rec.Code, rec.Body.String())
	} else {
	}
}
