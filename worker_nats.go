package main

import (
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"os"
	"os/signal"
	"path/filepath"
	"strings"
	"sync"
	"syscall"
	"time"

	"github.com/nats-io/nats.go"
)

// Spawning over NATS.  A worker subscribes to its own spawn subject on the
// broker it already dials, so the coordinator reaches it without any
// listening port on the worker's host: a worker behind NAT, in a cloud VPC or
// at the far end of an SSH link needs only outbound connections.  The request
// names the source bundle by digest; a worker without that digest in its
// cache fetches the bundle once from the coordinator's /source-bundle.

// errSpawnTooLargeForNATS marks a spawn request that does not fit in one NATS
// message (a large snapshot or block definition).
var errSpawnTooLargeForNATS = errors.New("spawn request exceeds the NATS message limit")

// Address names where the coordinator sends this worker's spawns, for logs.
func (w WorkerEntry) Address() string {
	if w.SpawnSubject != "" {
		return "NATS " + w.SpawnSubject
	} else {
		return w.URL()
	}
}

func workerSpawnSubject(workerID string) string {
	return "smt." + natsClusterName() + ".worker." + natsSubjectToken(workerID) + ".spawn"
}

// offeredBundles holds the bundles most recently sent to workers by digest,
// so a worker that lacks one can fetch it.
var offeredBundles = struct {
	mu       sync.Mutex
	byDigest map[string]*SourceBundle
	order    []string
}{byDigest: map[string]*SourceBundle{}}

const offeredBundleLimit = 16

func offerSourceBundle(bundle *SourceBundle) {
	offeredBundles.mu.Lock()
	defer offeredBundles.mu.Unlock()
	if _, ok := offeredBundles.byDigest[bundle.Digest]; ok {
		return
	} else {
		offeredBundles.byDigest[bundle.Digest] = bundle
		offeredBundles.order = append(offeredBundles.order, bundle.Digest)
	}
	if len(offeredBundles.order) > offeredBundleLimit {
		delete(offeredBundles.byDigest, offeredBundles.order[0])
		offeredBundles.order = offeredBundles.order[1:]
	} else {
	}
}

func offeredSourceBundle(digest string) *SourceBundle {
	offeredBundles.mu.Lock()
	defer offeredBundles.mu.Unlock()
	return offeredBundles.byDigest[digest]
}

// handleSourceBundle serves GET /source-bundle?digest=<digest>: a bundle
// recently sent to a worker, or the coordinator's current class-path bundle.
func (c *Coordinator) handleSourceBundle(rw http.ResponseWriter, r *http.Request) {
	digest := r.URL.Query().Get("digest")
	bundle := offeredSourceBundle(digest)
	if bundle == nil {
		current, err := classBundleFromClassPath()
		if err == nil && current != nil && current.Digest == digest {
			bundle = current
		} else {
		}
	} else {
	}
	if bundle == nil {
		http.Error(rw, fmt.Sprintf("source bundle %q is not offered by this coordinator: it serves its current class-path bundle and the %d bundles it most recently sent to workers", digest, offeredBundleLimit), http.StatusNotFound)
		return
	} else {
	}
	rw.Header().Set("Content-Type", "application/json")
	if err := json.NewEncoder(rw).Encode(bundle); err != nil {
		logInfo("[coordinator] send source bundle %s: %v\n", digest, err)
	} else {
	}
}

// spawnOverNATS sends a spawn request to the worker's spawn subject.  No
// responders (the worker is gone, or its link to the broker is down) and a
// timeout both mean the worker cannot be reached.
func (c *Coordinator) spawnOverNATS(worker *WorkerEntry, req SpawnRequest) (SpawnResponse, error) {
	if req.SourceBundle != nil {
		offerSourceBundle(req.SourceBundle)
		req.SourceBundle = &SourceBundle{Digest: req.SourceBundle.Digest}
	} else {
	}
	body, err := json.Marshal(req)
	if err != nil {
		return SpawnResponse{}, fmt.Errorf("encode %s spawn for worker %s: %w", req.ClassName, worker.ID, err)
	} else if len(body) > natsMaxCallBytes() {
		return SpawnResponse{}, fmt.Errorf("spawn %s for worker %s encoded to %d bytes, maximum is %d (raise %s and the NATS server max_payload together): %w", req.ClassName, worker.ID, len(body), natsMaxCallBytes(), natsMaxCallBytesVar, errSpawnTooLargeForNATS)
	} else {
	}
	if err := initNATSTransport(); err != nil {
		return SpawnResponse{}, fmt.Errorf("spawn %s on worker %s over NATS: %w: %w", req.ClassName, worker.ID, errWorkerUnreachable, err)
	} else {
	}
	msg, err := requestWithAck(worker.SpawnSubject, body, workerAckTimeout(), spawnTimeout()+5*time.Second)
	if errors.Is(err, errWorkerUnreachable) {
		return SpawnResponse{}, fmt.Errorf("spawn %s on worker %s over NATS subject %s: %w", req.ClassName, worker.ID, worker.SpawnSubject, err)
	} else if err != nil {
		return SpawnResponse{}, fmt.Errorf("spawn %s on worker %s over NATS subject %s: %w", req.ClassName, worker.ID, worker.SpawnSubject, err)
	} else {
	}
	var sr SpawnResponse
	if err := json.Unmarshal(msg.Data, &sr); err != nil {
		return SpawnResponse{}, fmt.Errorf("worker %s spawn response over NATS decode error: %w", worker.ID, err)
	} else if sr.Error != "" {
		return SpawnResponse{}, fmt.Errorf("worker %s spawn error: %s", worker.ID, sr.Error)
	} else {
		return sr, nil
	}
}

const workerAckTimeoutVar = "SMT_WORKER_ACK_TIMEOUT_MS"

// spawnAckHeader marks the worker's immediate "request received" reply.
const spawnAckHeader = "Smt-Spawn"

// workerAckTimeout bounds the wait for a worker to acknowledge a spawn request.
func workerAckTimeout() time.Duration {
	return envDuration(workerAckTimeoutVar, 5*time.Second, time.Millisecond)
}

// requestWithAck publishes body and waits up to ackTimeout for a first reply
// and, if that reply is an acknowledgement, up to resultTimeout for the result.
// A worker answers at once with an acknowledgement, so silence means the
// worker is gone even when the broker still routes the subject: across a
// leaf-node link the broker kept a dead worker's interest and gave no "no
// responders". A reply without the acknowledgement header is the result
// (a worker from before acknowledgements).
func requestWithAck(subject string, body []byte, ackTimeout, resultTimeout time.Duration) (*nats.Msg, error) {
	inbox := nats.NewInbox()
	sub, err := natsConn.SubscribeSync(inbox)
	if err != nil {
		return nil, fmt.Errorf("subscribe reply inbox: %w", err)
	} else {
		defer sub.Unsubscribe()
	}
	if err := natsConn.PublishRequest(subject, inbox, body); err != nil {
		return nil, fmt.Errorf("publish: %w", err)
	} else {
	}
	first, err := sub.NextMsg(ackTimeout)
	if errors.Is(err, nats.ErrTimeout) {
		return nil, fmt.Errorf("%w: no acknowledgement within %s", errWorkerUnreachable, ackTimeout)
	} else if err != nil {
		return nil, fmt.Errorf("%w: waiting for acknowledgement: %w", errWorkerUnreachable, err)
	} else if first.Header.Get("Status") == "503" {
		return nil, fmt.Errorf("%w: %w", errWorkerUnreachable, nats.ErrNoResponders)
	} else if first.Header.Get(spawnAckHeader) != "accepted" {
		return first, nil
	} else {
	}
	result, err := sub.NextMsg(resultTimeout)
	if errors.Is(err, nats.ErrTimeout) {
		return nil, fmt.Errorf("%w: acknowledged but sent no result within %s", errWorkerUnreachable, resultTimeout)
	} else if err != nil {
		return nil, fmt.Errorf("%w: waiting for result: %w", errWorkerUnreachable, err)
	} else {
		return result, nil
	}
}

// serveSpawnsOverNATS subscribes the worker to its spawn subject.  The
// subscription survives broker reconnects, so a worker whose link drops is
// reachable again as soon as the link returns.
func (w *Worker) serveSpawnsOverNATS() error {
	if err := initNATSTransport(); err != nil {
		return err
	} else {
	}
	subject := workerSpawnSubject(w.id)
	if _, err := natsConn.Subscribe(subject, func(msg *nats.Msg) { go w.answerNATSSpawn(msg) }); err != nil {
		return fmt.Errorf("subscribe worker spawn subject %s: %w", subject, err)
	} else if err := natsConn.Flush(); err != nil {
		return fmt.Errorf("confirm worker spawn subscription %s with the broker: %w", subject, err)
	} else {
		w.spawnSubject = subject
		return nil
	}
}

func (w *Worker) answerNATSSpawn(msg *nats.Msg) {
	ack := &nats.Msg{Subject: msg.Reply, Header: nats.Header{spawnAckHeader: []string{"accepted"}}}
	if err := msg.RespondMsg(ack); err != nil {
		logInfo("[worker %s] acknowledge NATS spawn request: %v\n", w.id, err)
	} else {
	}
	var req SpawnRequest
	var resp SpawnResponse
	if err := json.Unmarshal(msg.Data, &req); err != nil {
		resp.Error = "bad worker spawn request over NATS: " + err.Error()
	} else if bundle, err := w.completeSourceBundle(req.SourceBundle); err != nil {
		resp.Error = err.Error()
	} else {
		req.SourceBundle = bundle
		spawned, err := w.spawnLocal(req)
		if err != nil {
			resp.Error = err.Error()
		} else {
			resp = spawned
		}
	}
	body, _ := json.Marshal(resp)
	if err := msg.Respond(body); err != nil {
		logInfo("[worker %s] reply to NATS spawn of %s: %v\n", w.id, req.ClassName, err)
	} else {
	}
}

// completeSourceBundle turns a digest-only bundle into a full one, from the
// local bundle cache or, on a miss, from the coordinator.
func (w *Worker) completeSourceBundle(bundle *SourceBundle) (*SourceBundle, error) {
	if bundle == nil || len(bundle.Files) > 0 {
		return bundle, nil
	} else if decoded, err := hex.DecodeString(bundle.Digest); err != nil || len(decoded) == 0 {
		return nil, fmt.Errorf("spawn request names source bundle %q, which is not a hex digest", bundle.Digest)
	} else {
	}
	root, err := sourceBundleCacheRoot()
	if err == nil {
		if cached, cacheErr := inheritedSourceBundle(filepath.Join(root, bundle.Digest)); cacheErr == nil {
			return cached, nil
		} else {
		}
	} else {
	}
	return fetchSourceBundle(w.coordinatorURL, bundle.Digest)
}

func fetchSourceBundle(coordinatorURL, digest string) (*SourceBundle, error) {
	address := coordinatorURL + "/source-bundle?digest=" + url.QueryEscape(digest)
	resp, err := rpcClient.Get(address)
	if err != nil {
		return nil, fmt.Errorf("fetch source bundle %s from coordinator %s: %w", digest, coordinatorURL, err)
	} else {
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		detail, _ := io.ReadAll(io.LimitReader(resp.Body, 4096))
		return nil, fmt.Errorf("fetch source bundle %s from coordinator %s: %s: %s", digest, coordinatorURL, resp.Status, strings.TrimSpace(string(detail)))
	} else {
	}
	// The JSON has base64 source bytes plus paths; bound it before checking the usual bundle limits.
	limit := 2*int64(sourceBundleMaxBytes()) + 8192*int64(sourceBundleMaxFiles())
	var fetched SourceBundle
	if err := json.NewDecoder(io.LimitReader(resp.Body, limit)).Decode(&fetched); err != nil {
		return nil, fmt.Errorf("decode source bundle %s from coordinator %s: %w", digest, coordinatorURL, err)
	} else if err := validateSourceBundleSize(fetched.Files); err != nil {
		return nil, fmt.Errorf("source bundle %s from coordinator %s: %w", digest, coordinatorURL, err)
	} else if got := digestSourceBundle(fetched.Files); got != digest {
		return nil, fmt.Errorf("source bundle from coordinator %s has digest %s, requested %s", coordinatorURL, got, digest)
	} else {
		fetched.Digest = digest
		return &fetched, nil
	}
}

// stopOnSignal treats an interrupt or SIGTERM as a deliberate stop: the
// worker's objects are shut down, as with POST /shutdown.  A hangup or a
// crash leaves them running; the coordinator's pulses decide their life.
func (w *Worker) stopOnSignal() {
	signals := make(chan os.Signal, 1)
	signal.Notify(signals, os.Interrupt, syscall.SIGTERM)
	received := <-signals
	logInfo("[worker %s] %v received; shutting down its local objects\n", w.id, received)
	w.shutdownLocalChildren(5 * time.Second)
	os.Exit(0)
}
