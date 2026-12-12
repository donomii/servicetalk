package main

import (
	"encoding/json"
	"errors"
	"net/http"
	"net/http/httptest"
	"net/url"
	"strconv"
	"strings"
	"sync/atomic"
	"testing"
)

func TestReserveWorkerPlacesOnWorkersWithMemoryFirst(t *testing.T) {
	full := &MemoryReport{FreeMB: 10, MinFreeMB: 256}
	room := &MemoryReport{FreeMB: 4096, MinFreeMB: 256}
	c := &Coordinator{workers: map[string]*WorkerEntry{
		"a": {ID: "a", Host: "127.0.0.1", Port: 9001, Memory: full},
		"b": {ID: "b", Host: "127.0.0.1", Port: 9002, Memory: room},
	}}
	if got := c.reserveWorkerFor("", map[string]bool{}); got == nil || got.ID != "b" {
		t.Fatalf("worker = %+v, want b, the one with memory", got)
	} else {
		c.releaseWorker(got.ID)
	}
	if got := c.reserveWorkerFor("a", map[string]bool{}); got == nil || got.ID != "b" {
		t.Fatalf("preferring the full worker a gave %+v, want b", got)
	} else {
		c.releaseWorker(got.ID)
	}
	// A full worker is still tried last: its memory may have come back
	// since its report, and it checks again when the spawn arrives.
	if got := c.reserveWorkerFor("", map[string]bool{"b": true}); got == nil || got.ID != "a" {
		t.Fatalf("with b tried, worker = %+v, want a", got)
	} else {
		c.releaseWorker(got.ID)
	}
}

func TestWorkerRefusesSpawnBelowMinimumFreeMemory(t *testing.T) {
	w := &Worker{id: "w", children: map[string]*localChild{}, memory: &workerMemory{limitMB: 1, reserveMB: 0, minFreeMB: 256}}
	resp, err := w.spawnLocal(SpawnRequest{ClassName: "Counter"})
	if !errors.Is(err, errWorkerFull) {
		t.Fatalf("spawnLocal error = %v, want errWorkerFull", err)
	} else if !resp.NoMemory || resp.Memory == nil || resp.Memory.FreeMB != 1 || resp.Memory.MinFreeMB != 256 {
		t.Fatalf("spawnLocal reply = %+v, memory %+v; want NoMemory with 1 MB free of a 256 MB minimum", resp, resp.Memory)
	} else if len(w.children) != 0 {
		t.Fatalf("the worker started %d processes; it should start none", len(w.children))
	} else {
	}
}

// When every worker refuses for lack of memory the spawn fails; it does not
// fall back to starting the object on the coordinator's machine.
func TestSpawnFailsWhenEveryWorkerIsOutOfMemory(t *testing.T) {
	var requests atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(rw http.ResponseWriter, r *http.Request) {
		requests.Add(1)
		_ = json.NewEncoder(rw).Encode(SpawnResponse{Error: "worker w cannot start Counter: 0 MB free", NoMemory: true, Memory: &MemoryReport{FreeMB: 0, MinFreeMB: 256}})
	}))
	defer server.Close()
	address, err := url.Parse(server.URL)
	if err != nil {
		t.Fatal(err)
	} else {
	}
	port, err := strconv.Atoi(address.Port())
	if err != nil {
		t.Fatal(err)
	} else {
	}
	c := &Coordinator{workers: map[string]*WorkerEntry{"w": {ID: "w", Host: address.Hostname(), Port: port}}}
	_, err = c.spawnRequest(SpawnRequest{ClassName: "Counter", SourceBundle: &SourceBundle{Digest: "00"}})
	if err == nil || !strings.Contains(err.Error(), "no worker has memory for Counter") {
		t.Fatalf("spawn error = %v, want no worker has memory", err)
	} else if requests.Load() != 1 {
		t.Fatalf("worker got %d spawn requests, want 1", requests.Load())
	} else if memory := c.workers["w"].Memory; memory == nil || !memory.full() {
		t.Fatalf("worker memory after the refusal = %+v, want the full report from the reply", memory)
	} else {
	}
}

func TestOversizedReplyBecomesAnError(t *testing.T) {
	body := replyBytes(ReplyRequest{MsgID: "m", Result: StrVal(strings.Repeat("x", brokerMaxReplyBytes))})
	var reply ReplyRequest
	if err := json.Unmarshal(body, &reply); err != nil {
		t.Fatal(err)
	} else if !reply.Signaled || reply.MsgID != "m" || !strings.Contains(reply.SignalMsg, "limit for one reply") {
		t.Fatalf("reply = %+v, want a signalled error naming the limit", reply)
	} else if len(body) > 4096 {
		t.Fatalf("the error reply is %d bytes", len(body))
	} else {
	}
}
