package main

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"net"
	"net/http"
	"net/url"
	"os"
	"os/exec"
	"strconv"
	"sync"
	"time"
)

// Worker is a cluster node that accepts spawn requests from the coordinator
// and runs object processes locally on its machine.
type Worker struct {
	id             string
	host           string
	port           int
	coordinatorURL string
	spawnSubject   string // broker subject this worker takes spawns on; empty when the broker was unavailable at start
	childrenMu     sync.Mutex
	children       map[string]*localChild
	ready          sync.Map // object id -> chan struct{}, for spawns waiting on the new process's ready signal
	memory         *workerMemory // memory settings; nil skips memory checks
}

func (w *Worker) newHTTPHandler(token string) http.Handler {
	mux := http.NewServeMux()
	mux.HandleFunc("/spawn", w.handleSpawn)
	mux.HandleFunc("/shutdown", w.handleShutdown)
	mux.HandleFunc("/ping", func(rw http.ResponseWriter, r *http.Request) {
		rw.WriteHeader(http.StatusOK)
	})
	return wrapHTTPHandler(mux, token)
}

// runWorker starts a worker.  It takes spawns on its broker spawn subject and,
// when listen is set, also over HTTP.  With listen unset the worker opens no
// port at all and needs the broker.
func runWorker(coordinatorURL, host, bind string, port int, listen bool, memory *workerMemory) {
	w := &Worker{
		id:             newUUID(),
		coordinatorURL: coordinatorURL,
		children:       make(map[string]*localChild),
		memory:         memory,
	}
	if err := w.serveSpawnsOverBroker(); err != nil && listen {
		logInfo("[worker %s] spawn requests over HTTP only; the broker spawn subject is unavailable: %v\n", w.id, err)
	} else if err != nil {
		fatalf("worker: --no-listen takes spawn requests only over the broker, and the broker is unavailable: %v", err)
	} else {
	}
	if listen {
		w.listenHTTP(host, bind, port)
	} else {
		if host == "" {
			host = localHostname()
		} else {
		}
		w.host = host
		logInfo("[worker %s] no listener; spawn requests on broker subject %s, object transport %s\n", w.id, w.spawnSubject, brokerURLForLog())
	}

	go w.stopOnSignal()
	w.sendHeartbeat() // immediate, so the coordinator can route to us without waiting a tick
	go w.heartbeatLoop()
	if report := w.memoryReport(); report != nil {
		logInfo("[worker %s] memory: %d MB free for objects (%d MB available of %d MB, %d MB reserved, limit %d MB), refuses spawns below %d MB free\n", w.id, report.FreeMB, report.AvailableMB, report.TotalMB, report.ReserveMB, report.LimitMB, report.MinFreeMB)
		go w.memoryLoop()
	} else {
	}

	select {} // block forever
}

// listenHTTP serves /spawn, /shutdown and /ping and sets the advertised host and port.
func (w *Worker) listenHTTP(host, bind string, port int) {
	bindHost, address := resolveListenAddr(bind, port)
	listener, err := net.Listen("tcp", address)
	if err != nil {
		fatalf("worker: listen on %s: %v", address, err)
	}
	port = listener.Addr().(*net.TCPAddr).Port

	if host == "" {
		if isLoopbackHost(bindHost) {
			host = listener.Addr().(*net.TCPAddr).IP.String()
		} else {
			host = localHostname()
		}
	}

	token := authToken()
	warnIfUnauthenticatedNonLoopback("worker", bindHost, token)

	w.host = host
	w.port = port

	server := &http.Server{
		Addr:              listener.Addr().String(),
		Handler:           w.newHTTPHandler(token),
		ReadHeaderTimeout: serverReadHeaderTimeout,
		IdleTimeout:       serverIdleTimeout,
	}

	go func() {
		if err := server.Serve(listener); err != nil && err != http.ErrServerClosed {
			fmt.Fprintf(os.Stderr, "[worker %s] server error: %v\n", w.id, err)
			os.Exit(1)
		}
	}()
	time.Sleep(100 * time.Millisecond)

	logInfo("[worker %s] listening on %s (advertised %s:%d), spawn subject %q, object transport %s\n", w.id, listener.Addr().String(), host, port, w.spawnSubject, brokerURLForLog())
}

func (w *Worker) handleShutdown(rw http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodPost {
		rw.Header().Set("Allow", http.MethodPost)
		http.Error(rw, "method not allowed", http.StatusMethodNotAllowed)
		return
	}
	rw.Header().Set("Content-Type", "text/plain; charset=utf-8")
	fmt.Fprintln(rw, "worker: shutting down")
	if f, ok := rw.(http.Flusher); ok {
		f.Flush()
	}
	go func() {
		time.Sleep(100 * time.Millisecond)
		w.shutdownLocalChildren(5 * time.Second)
		time.Sleep(50 * time.Millisecond)
		os.Exit(0)
	}()
}

// sendHeartbeat posts a self-describing beat (id + host/port).  The
// coordinator upserts from it, so this is also registration: the first beat
// registers us, later beats keep us live, and any beat after a coordinator
// restart re-creates our entry.
func (w *Worker) sendHeartbeat() {
	req := WorkerHeartbeatRequest{WorkerID: w.id, Host: w.host, Port: w.port, SpawnSubject: w.spawnSubject, Memory: w.memoryReport()}
	body, _ := json.Marshal(req)
	resp, err := rpcClient.Post(w.coordinatorURL+"/worker-heartbeat", "application/json", bytes.NewReader(body))
	if err != nil {
		fmt.Fprintf(os.Stderr, "[worker %s] heartbeat failed: %v\n", w.id, err)
		return
	}
	resp.Body.Close()
}

func (w *Worker) heartbeatLoop() {
	ticker := time.NewTicker(5 * time.Second)
	defer ticker.Stop()
	for range ticker.C {
		w.sendHeartbeat()
	}
}

// handleSpawn accepts a SpawnRequest from the coordinator, runs exec.Command
// locally, and waits for the object to register with the coordinator.
func (w *Worker) handleSpawn(rw http.ResponseWriter, r *http.Request) {
	r.Body = http.MaxBytesReader(rw, r.Body, internalHTTPMaxRequestBytes())
	var req SpawnRequest
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		http.Error(rw, "bad worker spawn request: "+err.Error(), http.StatusBadRequest)
		return
	}

	resp, err := w.spawnLocal(req)
	if err != nil {
		resp.Error = err.Error()
	} else {
	}
	json.NewEncoder(rw).Encode(resp)
}

// spawnLocal starts the object unless the worker is below its minimum free
// memory.  The reply carries the memory measured before the spawn, and
// NoMemory when the worker refused.
func (w *Worker) spawnLocal(req SpawnRequest) (SpawnResponse, error) {
	memory, err := w.admitSpawn(req.ClassName)
	if err != nil {
		return SpawnResponse{NoMemory: true, Memory: memory}, err
	} else {
	}
	resp, err := w.startLocal(req)
	resp.Memory = memory
	return resp, err
}

func (w *Worker) startLocal(req SpawnRequest) (SpawnResponse, error) {
	id := newUUID()

	bin, err := os.Executable()
	if err != nil {
		return SpawnResponse{}, fmt.Errorf("cannot locate binary: %w", err)
	}

	spawnClass := userToBuiltinClass(req.ClassName)

	pulseTimeoutSecs := req.PulseTimeoutSecs
	if pulseTimeoutSecs == 0 {
		pulseTimeoutSecs = 60
	}

	args := []string{
		"object",
		"--class", spawnClass,
		"--id", id,
		"--coordinator", w.coordinatorURL,
		"--pulse-timeout", strconv.Itoa(pulseTimeoutSecs),
	}
	paths, err := spawnSourceArguments(req.SourceBundle)
	if err != nil { return SpawnResponse{}, err } else { args = append(args, paths...) }
	if req.AutoInit {
		args = append(args, "--init")
	}

	// Write inline BlockDef to a local temp file for the child process
	if req.BlockDef != nil {
		data, err := json.Marshal(req.BlockDef)
		if err != nil {
			return SpawnResponse{}, fmt.Errorf("marshal block def: %w", err)
		}
		tmp, err := os.CreateTemp("", "smt-block-"+id+"-*.json")
		if err != nil {
			return SpawnResponse{}, fmt.Errorf("create block def: %w", err)
		}
		defFile := tmp.Name()
		if _, err := tmp.Write(data); err != nil {
			tmp.Close()
			return SpawnResponse{}, fmt.Errorf("write block def: %w", err)
		}
		if err := tmp.Close(); err != nil {
			return SpawnResponse{}, fmt.Errorf("close block def: %w", err)
		}
		args = append(args, "--def", defFile)
	}

	cmd := exec.Command(bin, args...)
	if req.Snapshot != nil {
		file, err := snapshotArgumentFile(req.Snapshot)
		if err != nil { return SpawnResponse{}, err } else {}
		defer os.Remove(file)
		cmd.Args = append(cmd.Args, "--snapshot", file)
	} else {}
	ready := make(chan struct{}, 1)
	w.ready.Store(id, ready)
	defer w.ready.Delete(id)
	cmd.Env = append(spawnSourceEnvironment(req.SourceBundle, paths), "SMT_WORKER_ID="+w.id)
	// Own process group: a hangup or Ctrl-C aimed at the worker's terminal,
	// screen or ssh session must not take its objects with it.  Objects live
	// while the coordinator pulses them; /shutdown still stops them on purpose.
	configureJobGroup(cmd)
	cmd.Stdout = os.Stdout
	cmd.Stderr = os.Stderr
	if err := cmd.Start(); err != nil {
		return SpawnResponse{}, fmt.Errorf("failed to start %s: %w", req.ClassName, err)
	}
	child := &localChild{id: id, pid: cmd.Process.Pid, done: make(chan error, 1)}
	w.childrenMu.Lock()
	w.children[id] = child
	w.childrenMu.Unlock()
	go func() {
		err := cmd.Wait()
		w.childrenMu.Lock()
		if w.children[id] == child {
			delete(w.children, id)
		}
		w.childrenMu.Unlock()
		child.done <- err
	}()

	if err := w.waitForRegistration(id, ready, child.done, spawnTimeout()); err != nil {
		return SpawnResponse{}, err
	}

	return SpawnResponse{ObjectID: id, Subject: brokerSubjectForObject(id)}, nil
}

func (w *Worker) shutdownLocalChildren(timeout time.Duration) {
	w.childrenMu.Lock()
	children := make([]*localChild, 0, len(w.children))
	for _, child := range w.children {
		children = append(children, child)
	}
	w.children = make(map[string]*localChild)
	w.childrenMu.Unlock()
	for _, child := range children {
		_, _ = sendBrokerCall(brokerSubjectForObject(child.id), "__shutdown", nil, 2*time.Second)
	}
	deadline := time.Now().Add(timeout)
	for _, child := range children {
		remaining := time.Until(deadline)
		if remaining <= 0 {
			return
		}
		select {
		case <-child.done:
		case <-time.After(remaining):
			return
		}
	}
}

// waitForRegistration waits until the new process says it has registered, or
// the coordinator's registry shows it, or the process exits.  The registry
// poll is the fallback for a process whose ready signal cannot arrive (no
// broker); with the broker it runs once a second instead of every 100 ms.
func (w *Worker) waitForRegistration(objectID string, ready <-chan struct{}, exited <-chan error, timeout time.Duration) error {
	interval := 100 * time.Millisecond
	if w.spawnSubject != "" {
		interval = time.Second
	} else {
	}
	poll := time.NewTicker(interval)
	defer poll.Stop()
	deadline := time.NewTimer(timeout)
	defer deadline.Stop()
	for {
		select {
		case <-ready:
			return nil
		case err := <-exited:
			if err == nil {
				err = errors.New("exit status 0")
			} else {
			}
			return fmt.Errorf("object %s exited before it registered with the coordinator: %v", objectID, err)
		case <-poll.C:
			if w.registered(objectID) {
				return nil
			} else {
			}
		case <-deadline.C:
			return fmt.Errorf("timeout waiting %s for %s to register with coordinator", timeout, objectID)
		}
	}
}

func (w *Worker) registered(objectID string) bool {
	resp, err := rpcClient.Get(w.coordinatorURL + "/registry?id=" + url.QueryEscape(objectID))
	if err != nil {
		return false
	} else {
	}
	defer resp.Body.Close()
	var hb HeartbeatResponse
	if err := json.NewDecoder(resp.Body).Decode(&hb); err != nil {
		return false
	} else {
	}
	for _, entry := range hb.Registry {
		if entry.ID == objectID {
			return true
		} else {
		}
	}
	return false
}
