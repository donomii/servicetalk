//go:build !windows

package main

import (
	"encoding/json"
	"fmt"
	"net/http"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"syscall"
	"testing"
	"time"
)

// An object on a worker gets its blocks from that worker directly: the
// coordinator starts none of them, and they still register with it.
func TestIntegrationBlocksSpawnOnTheirOwnWorker(t *testing.T) {
	if testing.Short() {
		t.Skip("skipping integration test in -short mode")
	} else {
	}
	isolateUserCache(t)
	classes := t.TempDir()
	probe := "class BlockProbe [\n    pick [ ^ (1 < 2) ifTrue: [ 'yes' ] ifFalse: [ 'no' ] ]\n]\n"
	if err := os.WriteFile(filepath.Join(classes, "BlockProbe.st"), []byte(probe), 0o644); err != nil {
		t.Fatal(err)
	} else {
	}
	bin, err := os.Executable()
	if err != nil {
		t.Fatalf("os.Executable: %v", err)
	} else {
	}
	brokerSrv := startBrokerTestServerOnPort(t, -1)
	defer brokerSrv.Shutdown()
	env := append(os.Environ(), brokerURLVar+"="+brokerSrv.ClientURL(), "SMT_PATH="+classes)

	coordPort := freePort(t)
	coordCmd := exec.Command(bin, "coordinator", "--port", strconv.Itoa(coordPort), "--main", "", "--verbose=false")
	coordCmd.Env = env
	coordCmd.Stdout = os.Stderr
	coordCmd.Stderr = os.Stderr
	if err := coordCmd.Start(); err != nil {
		t.Fatalf("start coordinator: %v", err)
	} else {
	}
	coordBase := fmt.Sprintf("http://localhost:%d", coordPort)
	coordDone := make(chan error, 1)
	go func() { coordDone <- coordCmd.Wait() }()
	defer postShutdownAndWait(t, "coordinator", coordBase, coordDone)
	waitForPing(t, coordBase+"/ping")

	workerCmd := exec.Command(bin, "worker", "--coordinator", coordBase, "--no-listen", "--verbose=false")
	workerCmd.Env = env
	workerCmd.Stdout = os.Stderr
	workerCmd.Stderr = os.Stderr
	if err := workerCmd.Start(); err != nil {
		t.Fatalf("start worker: %v", err)
	} else {
	}
	workerDone := make(chan error, 1)
	go func() { workerDone <- workerCmd.Wait() }()
	// SIGTERM, not Kill: the worker then stops its objects, which would
	// otherwise live until their pulse timeout holding the test's output open.
	defer func() {
		_ = workerCmd.Process.Signal(syscall.SIGTERM)
		select {
		case <-workerDone:
		case <-time.After(15 * time.Second):
			workerCmd.Process.Kill()
		}
	}()
	waitForWorkerCount(t, coordBase+"/metrics", 1)

	created := testInteraction(t, coordBase, InteractionRequest{Kind: "eval", Code: "p := BlockProbe new. p"})
	if created.Error != "" {
		t.Fatalf("spawn BlockProbe: %s", created.Error)
	} else {
	}
	before := directTestMetrics(t, coordBase)
	picked := testInteraction(t, coordBase, InteractionRequest{Kind: "eval", Code: "p pick"})
	if picked.Error != "" || picked.Result.Str != "yes" {
		t.Fatalf("p pick = %+v, want 'yes'", picked)
	} else {
	}
	after := directTestMetrics(t, coordBase)
	if after.Coordinator.SpawnCount != before.Coordinator.SpawnCount {
		t.Fatalf("the coordinator started %d processes for the blocks; the worker should have started them", after.Coordinator.SpawnCount-before.Coordinator.SpawnCount)
	} else if after.RegistrySize < before.RegistrySize+2 {
		t.Fatalf("registry grew from %d to %d; the two blocks did not register", before.RegistrySize, after.RegistrySize)
	} else {
	}
}

func directTestMetrics(t *testing.T, base string) MetricsResponse {
	t.Helper()
	resp, err := http.Get(base + "/metrics")
	if err != nil {
		t.Fatal(err)
	} else {
	}
	defer resp.Body.Close()
	var metrics MetricsResponse
	if err := json.NewDecoder(resp.Body).Decode(&metrics); err != nil {
		t.Fatal(err)
	} else {
	}
	return metrics
}
