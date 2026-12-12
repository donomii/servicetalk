package main

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"time"

	"smt/broker"
)

// Spawns that stay on the worker's machine.
//
// A block is placed on its owner's worker.  Sent through the coordinator, a
// block spawn on a remote worker crossed the link four times (object to
// coordinator, coordinator to worker and back, coordinator to object), and
// the worker then learned that the new process had registered by polling the
// coordinator over HTTP.  Here an object on a worker sends the block spawn
// straight to its own worker's spawn subject; the new process registers with
// the coordinator over the broker connection it already holds and then tells
// its worker it is ready, also over the broker.  What is left on the link is
// one register round trip.  The coordinator path remains the fallback when
// the worker cannot be reached.

const registerOverBrokerTimeout = 10 * time.Second

func coordinatorRegisterSubject() string {
	return "smt." + brokerClusterName() + ".coordinator.register"
}

func workerReadySubject(workerID string) string {
	return "smt." + brokerClusterName() + ".worker." + brokerSubjectToken(workerID) + ".ready"
}

// serveRegistrationsOverBroker lets objects register over the broker.  A
// reply with no data means registered; otherwise the data is the error.
func (c *Coordinator) serveRegistrationsOverBroker() error {
	if err := initBrokerTransport(); err != nil {
		return err
	} else {
	}
	subject := coordinatorRegisterSubject()
	if _, err := brokerConn.Subscribe(subject, func(msg *broker.Msg) { go c.answerBrokerRegister(msg) }); err != nil {
		return fmt.Errorf("subscribe %s: %w", subject, err)
	} else {
		return brokerConn.Flush(10 * time.Second)
	}
}

func (c *Coordinator) answerBrokerRegister(msg *broker.Msg) {
	var req RegisterRequest
	if err := json.Unmarshal(msg.Data, &req); err != nil {
		_ = msg.Respond([]byte("bad register request: " + err.Error()))
	} else if req.ObjectID == "" {
		_ = msg.Respond([]byte("register request names no object"))
	} else {
		c.register(req)
		_ = msg.Respond(nil)
	}
}

// registerOverBroker registers through the coordinator's register subject.
func registerOverBroker(req RegisterRequest) error {
	conn := brokerConn
	if conn == nil {
		return errors.New("no broker connection")
	} else {
	}
	body, err := json.Marshal(req)
	if err != nil {
		return err
	} else {
	}
	msg, err := conn.Request(coordinatorRegisterSubject(), body, registerOverBrokerTimeout)
	if err != nil {
		return err
	} else if err := broker.StatusError(msg); err != nil {
		return err
	} else if len(msg.Data) > 0 {
		return fmt.Errorf("coordinator refused registration: %s", msg.Data)
	} else {
		return nil
	}
}

// signalWorkerReady tells the worker that started this process that it has
// registered, so the worker can answer the spawn without asking the
// coordinator.
func signalWorkerReady(id string) {
	workerID := spawningWorkerID()
	conn := brokerConn
	if workerID == "" || conn == nil {
		return
	} else if err := conn.Publish(workerReadySubject(workerID), []byte(id)); err != nil {
		logInfo("[%s] tell worker %s it is ready: %v\n", id, workerID, err)
	} else {
	}
}

// serveReadySignals receives the ready signals of this worker's new processes.
func (w *Worker) serveReadySignals() error {
	subject := workerReadySubject(w.id)
	_, err := brokerConn.Subscribe(subject, func(msg *broker.Msg) {
		if ch, ok := w.ready.Load(string(msg.Data)); ok {
			select {
			case ch.(chan struct{}) <- struct{}{}:
			default:
			}
		} else {
		}
	})
	if err != nil {
		return fmt.Errorf("subscribe %s: %w", subject, err)
	} else {
		return nil
	}
}

// spawnBlock asks this process's own worker for the block and falls back to
// the coordinator.
func spawnBlock(coordinatorURL string, req SpawnRequest) (SpawnResponse, error) {
	if resp, err, handled := spawnOnOwnWorker(req); handled {
		return resp, err
	} else {
	}
	body, _ := json.Marshal(req)
	resp, err := rpcClient.Post(coordinatorURL+"/spawn", "application/json", bytes.NewReader(body))
	if err != nil {
		return SpawnResponse{}, err
	} else {
	}
	defer resp.Body.Close()
	var spawned SpawnResponse
	if err := json.NewDecoder(resp.Body).Decode(&spawned); err != nil {
		return SpawnResponse{}, fmt.Errorf("spawn response decode error: %w", err)
	} else if spawned.Error != "" {
		return SpawnResponse{}, errors.New(spawned.Error)
	} else {
		return spawned, nil
	}
}

// spawnOnOwnWorker sends req to the worker that started this process.
// handled is false when that is not possible or the worker cannot be reached;
// the caller then goes through the coordinator.
func spawnOnOwnWorker(req SpawnRequest) (resp SpawnResponse, err error, handled bool) {
	workerID := spawningWorkerID()
	if workerID == "" || brokerConn == nil || req.SourceBundle == nil || req.SourceBundle.Digest == "" {
		return SpawnResponse{}, nil, false
	} else {
	}
	if req.PulseTimeoutSecs == 0 {
		req.PulseTimeoutSecs = envInt("SMT_PULSE_TIMEOUT_SECS", 60)
	} else {
	}
	// The worker staged this bundle for the parent, so it has it cached.
	req.SourceBundle = &SourceBundle{Digest: req.SourceBundle.Digest}
	body, err := json.Marshal(req)
	if err != nil || len(body) > brokerMaxCallBytes() {
		return SpawnResponse{}, nil, false
	} else {
	}
	msg, err := requestWithAck(workerSpawnSubject(workerID), body, workerAckTimeout(), spawnTimeout()+5*time.Second)
	if errors.Is(err, errWorkerUnreachable) {
		logInfo("[spawn] own worker %s cannot take the %s spawn; asking the coordinator: %v\n", workerID, req.ClassName, err)
		return SpawnResponse{}, nil, false
	} else if err != nil {
		return SpawnResponse{}, err, true
	} else {
	}
	var spawned SpawnResponse
	if err := json.Unmarshal(msg.Data, &spawned); err != nil {
		return SpawnResponse{}, fmt.Errorf("worker %s spawn response decode error: %w", workerID, err), true
	} else if spawned.NoMemory {
		logInfo("[spawn] own worker %s has no room for the %s; asking the coordinator to place it: %s\n", workerID, req.ClassName, spawned.Error)
		return SpawnResponse{}, nil, false
	} else if spawned.Error != "" {
		return SpawnResponse{}, fmt.Errorf("worker %s spawn error: %s", workerID, spawned.Error), true
	} else {
		return spawned, nil, true
	}
}
