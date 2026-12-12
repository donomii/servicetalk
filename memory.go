package main

import (
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"sort"
	"sync/atomic"
	"time"

	"smt/broker"
)

// Memory-aware placement.
//
// Each worker works out how much memory it can still give new objects: the
// memory its OS reports as available, less a reserve it leaves for the rest
// of the machine, and, when the worker has a memory limit, no more than that
// limit less what its objects already hold.  It sends this figure with every
// heartbeat and, over the broker, whenever it moves by 64 MB or more.  The
// coordinator places a new object on a worker that is above its minimum free
// memory, and tries the others only after those.  The worker checks again
// when the spawn arrives and refuses it when it is below the minimum; the
// coordinator then tries the next worker.  When every worker refuses, the
// spawn fails rather than landing on the coordinator's machine.
//
// So work spills over: once a machine's objects have used what it can give,
// new objects go to the machines that still have memory.  Objects already
// placed stay where they are; an object that grows after it starts is
// counted from then on.

const (
	workerMemoryLimitVar   = "SMT_WORKER_MEMORY_LIMIT_MB"
	workerMemoryReserveVar = "SMT_WORKER_MEMORY_RESERVE_MB"
	spawnMinFreeVar        = "SMT_SPAWN_MIN_FREE_MB"
	defaultSpawnMinFreeMB  = 256
	minimumMemoryReserveMB = 512
	memoryReportChangeMB   = 64
	memorySampleInterval   = 500 * time.Millisecond
)

// errWorkerFull marks a spawn the worker refused because it is below its
// minimum free memory.  The coordinator tries another worker.
var errWorkerFull = errors.New("below the worker's minimum free memory")

// MemoryReport is a worker's account of its memory, in MiB.
type MemoryReport struct {
	FreeMB      int64 `json:"freeMB"`            // what new objects may still use
	AvailableMB int64 `json:"availableMB"`       // available memory the OS reports
	TotalMB     int64 `json:"totalMB"`           // the machine's physical memory
	ObjectsMB   int64 `json:"objectsMB"`         // resident memory of this worker's objects
	Objects     int   `json:"objects"`           // objects this worker is running
	LimitMB     int64 `json:"limitMB,omitempty"` // most this worker's objects may hold together; 0 for no limit
	ReserveMB   int64 `json:"reserveMB"`         // available memory the worker leaves to the machine
	MinFreeMB   int64 `json:"minFreeMB"`         // the worker refuses spawns while FreeMB is below this
}

// full reports whether the worker refuses new objects.  A worker that sends
// no report is never full.
func (m *MemoryReport) full() bool {
	return m != nil && m.FreeMB < m.MinFreeMB
}

// workerMemory holds a worker's memory settings.
type workerMemory struct {
	limitMB   int64 // 0 for no limit
	reserveMB int64 // below 0: a tenth of the machine's memory, at least 512 MB
	minFreeMB int64
	warned    atomic.Bool
}

func newWorkerMemory(limitMB, reserveMB int64) *workerMemory {
	return &workerMemory{limitMB: limitMB, reserveMB: reserveMB, minFreeMB: int64(positiveEnvInt(spawnMinFreeVar, defaultSpawnMinFreeMB))}
}

func bytesToMB(n uint64) int64 {
	return int64(n / (1024 * 1024))
}

// memoryReport measures the worker's memory now.  It is nil when the worker
// has no memory settings or cannot read the OS's figures.
func (w *Worker) memoryReport() *MemoryReport {
	if w.memory == nil {
		return nil
	} else {
	}
	available, total, err := osMemoryBytes()
	if err != nil {
		if !w.memory.warned.Swap(true) {
			logInfo("[worker %s] cannot read memory, so placement ignores it on this worker: %v\n", w.id, err)
		} else {
		}
		return nil
	} else {
	}
	pids := w.childPIDs()
	objects, err := residentBytes(pids)
	if err != nil {
		objects = 0
	} else {
	}
	reserve := w.memory.reserveMB
	if reserve < 0 {
		reserve = max(minimumMemoryReserveMB, bytesToMB(total)/10)
	} else {
	}
	report := &MemoryReport{
		AvailableMB: bytesToMB(available),
		TotalMB:     bytesToMB(total),
		ObjectsMB:   bytesToMB(objects),
		Objects:     len(pids),
		LimitMB:     w.memory.limitMB,
		ReserveMB:   reserve,
		MinFreeMB:   w.memory.minFreeMB,
	}
	report.FreeMB = report.AvailableMB - reserve
	if w.memory.limitMB > 0 && w.memory.limitMB-report.ObjectsMB < report.FreeMB {
		report.FreeMB = w.memory.limitMB - report.ObjectsMB
	} else {
	}
	if report.FreeMB < 0 {
		report.FreeMB = 0
	} else {
	}
	return report
}

func (w *Worker) childPIDs() []int {
	w.childrenMu.Lock()
	defer w.childrenMu.Unlock()
	pids := make([]int, 0, len(w.children))
	for _, child := range w.children {
		if child.pid > 0 {
			pids = append(pids, child.pid)
		} else {
		}
	}
	return pids
}

// admitSpawn measures memory before a spawn and refuses it when the worker
// is below its minimum free memory.
func (w *Worker) admitSpawn(className string) (*MemoryReport, error) {
	report := w.memoryReport()
	if report.full() {
		return report, fmt.Errorf("worker %s cannot start %s: %d MB free for objects, minimum %d MB (%d MB available, %d MB reserved, objects hold %d MB, limit %d MB): %w",
			w.id, className, report.FreeMB, report.MinFreeMB, report.AvailableMB, report.ReserveMB, report.ObjectsMB, report.LimitMB, errWorkerFull)
	} else {
		return report, nil
	}
}

func workerMemorySubject() string {
	return "smt." + brokerClusterName() + ".coordinator.worker-memory"
}

type workerMemoryUpdate struct {
	WorkerID string        `json:"workerId"`
	Memory   *MemoryReport `json:"memory"`
}

// memoryLoop measures memory twice a second and tells the coordinator over
// the broker when free memory has moved by 64 MB or more, or the worker has
// become full or stopped being full.  Heartbeats carry the figure as well.
func (w *Worker) memoryLoop() {
	var sent *MemoryReport
	ticker := time.NewTicker(memorySampleInterval)
	defer ticker.Stop()
	for range ticker.C {
		report := w.memoryReport()
		if report == nil || brokerConn == nil {
			continue
		} else if sent != nil && sent.full() == report.full() && abs64(sent.FreeMB-report.FreeMB) < memoryReportChangeMB {
			continue
		} else {
		}
		body, _ := json.Marshal(workerMemoryUpdate{WorkerID: w.id, Memory: report})
		if err := brokerConn.Publish(workerMemorySubject(), body); err == nil {
			sent = report
		} else {
		}
	}
}

func abs64(n int64) int64 {
	if n < 0 {
		return -n
	} else {
		return n
	}
}

// setWorkerMemory records a worker's latest memory report.
func (c *Coordinator) setWorkerMemory(workerID string, report *MemoryReport) {
	if report == nil {
		return
	} else {
	}
	c.workerMu.Lock()
	defer c.workerMu.Unlock()
	if entry, ok := c.workers[workerID]; ok {
		entry.Memory = report
	} else {
	}
}

// serveWorkerMemoryOverBroker takes workers' memory reports from the broker.
func (c *Coordinator) serveWorkerMemoryOverBroker() error {
	if err := initBrokerTransport(); err != nil {
		return err
	} else {
	}
	subject := workerMemorySubject()
	if _, err := brokerConn.Subscribe(subject, func(msg *broker.Msg) {
		var update workerMemoryUpdate
		if err := json.Unmarshal(msg.Data, &update); err == nil {
			c.setWorkerMemory(update.WorkerID, update.Memory)
		} else {
		}
	}); err != nil {
		return fmt.Errorf("subscribe %s: %w", subject, err)
	} else {
		return brokerConn.Flush(10 * time.Second)
	}
}

// placementBefore orders workers for a new object: workers with room before
// full ones, then the fewest spawns in flight, then the fewest spawns
// assigned, then by ID.
func placementBefore(a, b *WorkerEntry) bool {
	if a.Memory.full() != b.Memory.full() {
		return !a.Memory.full()
	} else if a.InFlightSpawns != b.InFlightSpawns {
		return a.InFlightSpawns < b.InFlightSpawns
	} else if a.AssignedSpawns != b.AssignedSpawns {
		return a.AssignedSpawns < b.AssignedSpawns
	} else {
		return a.ID < b.ID
	}
}

// handleWorkers serves GET /workers: the registered workers with their
// latest memory reports.
func (c *Coordinator) handleWorkers(rw http.ResponseWriter, r *http.Request) {
	c.workerMu.RLock()
	workers := make([]WorkerEntry, 0, len(c.workers))
	for _, entry := range c.workers {
		workers = append(workers, *entry)
	}
	c.workerMu.RUnlock()
	sort.Slice(workers, func(i, j int) bool { return workers[i].ID < workers[j].ID })
	rw.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(rw).Encode(workers)
}
