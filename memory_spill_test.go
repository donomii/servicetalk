//go:build !windows

package main

import (
	"bytes"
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

// A task that needs more memory than one worker can give spills over to the
// other.  The small worker may hold 250 MB, the large one 2000 MB; the task
// is six objects of 100 MB each.  Spread evenly, the small worker would get
// three of them and 300 MB.
func TestIntegrationMemorySpillsToWorkersWithRoom(t *testing.T) {
	if testing.Short() {
		t.Skip("skipping integration test in -short mode")
	} else {
	}
	isolateUserCache(t)
	classes := t.TempDir()
	hog := "class MemoryHog [\n    | data |\n    fill: mb [ data := 'x' repeat: mb * 1048576. ^ data size ]\n    worker [ ^ 'SMT_WORKER_ID' getenv ]\n]\n"
	if err := os.WriteFile(filepath.Join(classes, "MemoryHog.st"), []byte(hog), 0o644); err != nil {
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
	env := append(os.Environ(), brokerURLVar+"="+brokerSrv.ClientURL(), "SMT_PATH="+classes, spawnMinFreeVar+"=100")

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

	// The reserve is 0 so that only the limits decide, whatever this
	// machine has free.
	stopSmall := startMemoryTestWorker(t, bin, env, coordBase, 250)
	defer stopSmall()
	stopLarge := startMemoryTestWorker(t, bin, env, coordBase, 2000)
	defer stopLarge()
	waitForWorkerCount(t, coordBase+"/metrics", 2)
	small, large := memoryTestWorkers(t, coordBase)

	placed := map[string]int{}
	for i := 0; i < 6; i++ {
		var spawned SpawnResponse
		memoryTestPost(t, coordBase+"/spawn", SpawnRequest{ClassName: "MemoryHog", PulseTimeoutSecs: 300}, &spawned)
		if spawned.Error != "" {
			t.Fatalf("spawn %d: %s", i+1, spawned.Error)
		} else {
		}
		held := memoryTestCall(t, coordBase, spawned.ObjectID, "fill:", NumVal(100))
		worker := memoryTestCall(t, coordBase, spawned.ObjectID, "worker")
		if held.Num != 100*1048576 {
			t.Fatalf("object %d holds %v bytes, want 100 MB", i+1, held)
		} else {
			placed[worker.Str]++
		}
	}
	if placed[small]+placed[large] != 6 {
		t.Fatalf("placements %v: objects landed on workers other than the two started", placed)
	} else if placed[small]*100 > 250 {
		t.Fatalf("the 250 MB worker got %d objects of 100 MB; placement ignored its memory", placed[small])
	} else if placed[small] == 0 {
		t.Fatalf("the 250 MB worker got no objects; it had room for at least one")
	} else {
	}
	t.Logf("small worker: %d objects, large worker: %d objects", placed[small], placed[large])
}

func startMemoryTestWorker(t *testing.T, bin string, env []string, coordBase string, limitMB int) func() {
	t.Helper()
	cmd := exec.Command(bin, "worker", "--coordinator", coordBase, "--no-listen", "--verbose=false", "--memory-limit", strconv.Itoa(limitMB), "--memory-reserve", "0")
	cmd.Env = env
	cmd.Stdout = os.Stderr
	cmd.Stderr = os.Stderr
	if err := cmd.Start(); err != nil {
		t.Fatalf("start worker: %v", err)
	} else {
	}
	done := make(chan error, 1)
	go func() { done <- cmd.Wait() }()
	// SIGTERM, so the worker stops its objects before it exits.
	return func() {
		_ = cmd.Process.Signal(syscall.SIGTERM)
		select {
		case <-done:
		case <-time.After(15 * time.Second):
			cmd.Process.Kill()
		}
	}
}

// memoryTestWorkers waits for both workers' memory reports and returns the
// IDs of the one with the smaller limit and the one with the larger.
func memoryTestWorkers(t *testing.T, coordBase string) (small, large string) {
	t.Helper()
	deadline := time.Now().Add(10 * time.Second)
	for time.Now().Before(deadline) {
		var workers []WorkerEntry
		memoryTestGet(t, coordBase+"/workers", &workers)
		if len(workers) == 2 && workers[0].Memory != nil && workers[1].Memory != nil {
			if workers[0].Memory.LimitMB < workers[1].Memory.LimitMB {
				return workers[0].ID, workers[1].ID
			} else {
				return workers[1].ID, workers[0].ID
			}
		} else {
			time.Sleep(100 * time.Millisecond)
		}
	}
	t.Fatalf("the workers sent no memory reports within 10s")
	return "", ""
}

func memoryTestGet(t *testing.T, url string, into any) {
	t.Helper()
	resp, err := http.Get(url)
	if err != nil {
		t.Fatal(err)
	} else {
	}
	defer resp.Body.Close()
	if err := json.NewDecoder(resp.Body).Decode(into); err != nil {
		t.Fatalf("decode %s: %v", url, err)
	} else {
	}
}

func memoryTestPost(t *testing.T, url string, body, into any) {
	t.Helper()
	data, _ := json.Marshal(body)
	resp, err := http.Post(url, "application/json", bytes.NewReader(data))
	if err != nil {
		t.Fatal(err)
	} else {
	}
	defer resp.Body.Close()
	if err := json.NewDecoder(resp.Body).Decode(into); err != nil {
		t.Fatalf("decode %s: %v", url, err)
	} else {
	}
}

func memoryTestCall(t *testing.T, coordBase, objectID, method string, args ...Value) Value {
	t.Helper()
	var reply struct {
		Result Value  `json:"result"`
		Error  string `json:"error"`
	}
	memoryTestPost(t, coordBase+"/object/"+objectID+"/call", map[string]any{"method": method, "args": args}, &reply)
	if reply.Error != "" {
		t.Fatalf("%s on %s: %s", method, objectID, reply.Error)
	} else {
	}
	return reply.Result
}
