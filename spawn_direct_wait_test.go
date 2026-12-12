package main

import (
	"errors"
	"strings"
	"testing"
	"time"
)

// A worker answers a spawn as soon as the new process says it is ready, and
// fails it as soon as the process exits, instead of polling the coordinator
// until the spawn timeout.
func TestWorkerWaitForRegistrationEndsOnReadyOrExit(t *testing.T) {
	w := &Worker{id: "w", coordinatorURL: "http://127.0.0.1:1", spawnSubject: "subject"}
	ready := make(chan struct{}, 1)
	ready <- struct{}{}
	start := time.Now()
	if err := w.waitForRegistration("ready-object", ready, make(chan error), time.Minute); err != nil {
		t.Fatalf("ready signal: %v", err)
	} else if elapsed := time.Since(start); elapsed > time.Second {
		t.Fatalf("ready signal took %s", elapsed)
	} else {
	}

	exited := make(chan error, 1)
	exited <- errors.New("exit status 1")
	start = time.Now()
	err := w.waitForRegistration("dead-object", make(chan struct{}), exited, time.Minute)
	if err == nil || !strings.Contains(err.Error(), "exited before it registered") || !strings.Contains(err.Error(), "exit status 1") {
		t.Fatalf("child exit: got %v", err)
	} else if elapsed := time.Since(start); elapsed > time.Second {
		t.Fatalf("child exit took %s to report", elapsed)
	} else {
	}
}
