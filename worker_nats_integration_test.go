//go:build !windows

package main

import (
	"fmt"
	"os"
	"os/exec"
	"strconv"
	"syscall"
	"testing"
	"time"
)

// A worker started with --no-listen opens no port: it registers by
// heartbeat, takes spawns on its broker subject, and on SIGTERM stops its objects.
func TestIntegrationWorkerWithoutListener(t *testing.T) {
	if testing.Short() {
		t.Skip("skipping integration test in -short mode")
	} else {
	}
	isolateUserCache(t)
	bin, err := os.Executable()
	if err != nil {
		t.Fatalf("os.Executable: %v", err)
	} else {
	}
	brokerSrv := startBrokerTestServerOnPort(t, -1)
	defer brokerSrv.Shutdown()

	coordPort := freePort(t)
	coordCmd := exec.Command(bin, "coordinator", "--port", strconv.Itoa(coordPort), "--main", "", "--verbose=false")
	coordCmd.Env = append(os.Environ(), brokerURLVar+"="+brokerSrv.ClientURL())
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
	workerCmd.Env = append(os.Environ(), brokerURLVar+"="+brokerSrv.ClientURL())
	workerCmd.Stdout = os.Stderr
	workerCmd.Stderr = os.Stderr
	if err := workerCmd.Start(); err != nil {
		t.Fatalf("start worker: %v", err)
	} else {
	}
	workerDone := make(chan error, 1)
	go func() { workerDone <- workerCmd.Wait() }()
	defer func() {
		workerCmd.Process.Kill()
	}()
	waitForWorkerCount(t, coordBase+"/metrics", 1)

	created := testInteraction(t, coordBase, InteractionRequest{Kind: "eval", Code: "c := Counter new. c increment. c"})
	if created.Error != "" {
		t.Fatalf("spawn on a worker without a listener: %s", created.Error)
	} else {
	}
	inspection := cloneTestInspect(t, coordBase, created.Result.ObjID)
	if inspection.Runtime.WorkerID == "" || inspection.InstanceVars["count"].Num != 1 {
		t.Fatalf("object was not placed on the worker or lost its state: %+v", inspection)
	} else {
	}

	if err := workerCmd.Process.Signal(syscall.SIGTERM); err != nil {
		t.Fatalf("signal worker: %v", err)
	} else {
	}
	select {
	case <-workerDone:
	case <-time.After(15 * time.Second):
		t.Fatal("worker did not exit within 15s of SIGTERM")
	}
	deadline := time.Now().Add(10 * time.Second)
	for time.Now().Before(deadline) {
		if after := testInteraction(t, coordBase, InteractionRequest{Kind: "eval", Code: "c value"}); after.Error != "" {
			return
		} else {
			time.Sleep(200 * time.Millisecond)
		}
	}
	t.Fatal("the worker's object still answered 10s after the worker was stopped with SIGTERM")
}
