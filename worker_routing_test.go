package main

import (
	"encoding/json"
	"net"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
)

func TestNATSURLForLogRedactsCredentials(t *testing.T) {
	t.Setenv(natsURLVar, "nats://tok3n-secret@127.0.0.1:4222, nats://user:pa55@10.0.0.2:4222,nats://127.0.0.1:4223")
	got := natsURLForLog()
	if strings.Contains(got, "tok3n-secret") || strings.Contains(got, "pa55") || strings.Contains(got, "user") {
		t.Fatalf("natsURLForLog() = %q, still shows a credential", got)
	} else if !strings.Contains(got, "127.0.0.1:4222") || !strings.Contains(got, "10.0.0.2:4222") || !strings.Contains(got, "nats://127.0.0.1:4223") {
		t.Fatalf("natsURLForLog() = %q, lost a server address", got)
	} else {
	}
}

// resettingListener accepts and closes every connection, the way an SSH -L
// forward behaves when nothing listens at the far end.
func resettingListener(t *testing.T) int {
	listener, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	} else {
		t.Cleanup(func() { listener.Close() })
	}
	go func() {
		for {
			conn, err := listener.Accept()
			if err != nil {
				return
			} else {
				conn.Close()
			}
		}
	}()
	return listener.Addr().(*net.TCPAddr).Port
}

func liveWorker(t *testing.T, objectID string) int {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		json.NewEncoder(w).Encode(SpawnResponse{ObjectID: objectID, Subject: "smt.test.obj." + objectID + ".call"})
	}))
	t.Cleanup(srv.Close)
	return srv.Listener.Addr().(*net.TCPAddr).Port
}

func TestUnreachableWorkerIsEvictedAndSpawnMovesOn(t *testing.T) {
	c := &Coordinator{workers: map[string]*WorkerEntry{
		"a-dead": {ID: "a-dead", Host: "127.0.0.1", Port: resettingListener(t)},
		"b-live": {ID: "b-live", Host: "127.0.0.1", Port: liveWorker(t, "obj1")},
	}}
	resp, err := c.spawnObject("Counter", nil, false, 60)
	if err != nil {
		t.Fatalf("spawn failed although a live worker was registered: %v", err)
	} else if resp.ObjectID != "obj1" {
		t.Fatalf("spawn response = %+v, want object obj1 from b-live", resp)
	} else if _, ok := c.workers["a-dead"]; ok {
		t.Fatal("unreachable worker a-dead is still registered for routing")
	} else if c.workers["b-live"].InFlightSpawns != 0 {
		t.Fatalf("b-live in-flight = %d after the spawn finished, want 0", c.workers["b-live"].InFlightSpawns)
	} else {
	}
}

func TestRegistryByIDReturnsOnlyThatEntry(t *testing.T) {
	c := &Coordinator{registry: map[string]*ObjectEntry{
		"one": {ID: "one", ClassName: "Counter"},
		"two": {ID: "two", ClassName: "Counter"},
	}}
	cases := map[string]int{"/registry?id=one": 1, "/registry?id=missing": 0, "/registry": 2}
	for path, want := range cases {
		rec := httptest.NewRecorder()
		c.handleRegistry(rec, httptest.NewRequest(http.MethodGet, path, nil))
		var got HeartbeatResponse
		if err := json.NewDecoder(rec.Body).Decode(&got); err != nil {
			t.Fatalf("%s: decode: %v", path, err)
		} else if len(got.Registry) != want {
			t.Fatalf("%s returned %d entries %+v, want %d", path, len(got.Registry), got.Registry, want)
		} else if want == 1 && got.Registry[0].ID != "one" {
			t.Fatalf("%s returned %+v, want entry one", path, got.Registry)
		} else {
		}
	}
}

func TestReserveWorkerForPrefersNamedWorker(t *testing.T) {
	c := &Coordinator{workers: map[string]*WorkerEntry{
		"near": {ID: "near", Host: "127.0.0.1", Port: 9001, InFlightSpawns: 5, AssignedSpawns: 50},
		"far":  {ID: "far", Host: "127.0.0.1", Port: 9002},
	}}
	if got := c.reserveWorkerFor("near", nil); got == nil || got.ID != "near" {
		t.Fatalf("reserveWorkerFor(near) = %+v, want the busier preferred worker near", got)
	} else {
		c.releaseWorker(got.ID)
	}
	if got := c.reserveWorkerFor("gone", nil); got == nil || got.ID != "far" {
		t.Fatalf("reserveWorkerFor(gone) = %+v, want least-loaded far when the preferred worker is not registered", got)
	} else {
		c.releaseWorker(got.ID)
	}
	if got := c.reserveWorkerFor("near", map[string]bool{"near": true}); got == nil || got.ID != "far" {
		t.Fatalf("reserveWorkerFor(near, tried near) = %+v, want far", got)
	} else {
		c.releaseWorker(got.ID)
	}
}
