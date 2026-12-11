package main

import (
	"os"
	"testing"
)

func TestStartEmbeddedNATSProvidesBrokerForChildProcesses(t *testing.T) {
	t.Setenv(embedBrokerVar, "1")
	t.Setenv(brokerURLVar, "")
	stop, err := startEmbeddedBroker()
	if err != nil {
		t.Fatal(err)
	}
	defer stop()
	if got := os.Getenv(brokerURLVar); got == "" || got == brokerDefaultURL {
		t.Fatalf("%s = %q, want the embedded broker URL", brokerURLVar, got)
	}
	if got := os.Getenv(embedBrokerVar); got != "" {
		t.Fatalf("%s = %q, want empty so child processes reuse the parent broker", embedBrokerVar, got)
	}
}
