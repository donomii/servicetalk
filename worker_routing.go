package main

import (
	"errors"
	"os"
)

// errWorkerUnreachable marks a spawn that never got an answer from the chosen
// worker: the connection failed or was reset.  Such a worker is evicted and the
// spawn is tried on another one.  A worker that answers with an error is not
// retried; that error goes back to the caller.
var errWorkerUnreachable = errors.New("worker unreachable")

// spawningWorkerID is the ID of the worker that started this process, or ""
// for a process the coordinator started itself.
func spawningWorkerID() string {
	return os.Getenv("SMT_WORKER_ID")
}

// reserveWorkerFor reserves the preferred worker when it is registered and not
// yet tried, otherwise the least loaded untried worker.  Returns nil when every
// registered worker has been tried.
func (c *Coordinator) reserveWorkerFor(prefer string, tried map[string]bool) *WorkerEntry {
	c.workerMu.Lock()
	defer c.workerMu.Unlock()
	var best *WorkerEntry
	for _, worker := range c.workers {
		if tried[worker.ID] {
			continue
		} else if prefer != "" && worker.ID == prefer {
			best = worker
			break
		} else if best == nil ||
			worker.InFlightSpawns < best.InFlightSpawns ||
			(worker.InFlightSpawns == best.InFlightSpawns && worker.AssignedSpawns < best.AssignedSpawns) ||
			(worker.InFlightSpawns == best.InFlightSpawns && worker.AssignedSpawns == best.AssignedSpawns && worker.ID < best.ID) {
			best = worker
		} else {
		}
	}
	if best == nil {
		return nil
	} else {
		best.InFlightSpawns++
		best.AssignedSpawns++
		copied := *best
		return &copied
	}
}

// registryEntry returns the registry entry for id as a one-element slice, or
// an empty slice when id is not registered.
func (c *Coordinator) registryEntry(id string) []ObjectEntry {
	c.mu.RLock()
	defer c.mu.RUnlock()
	if entry, ok := c.registry[id]; ok {
		return []ObjectEntry{*entry}
	} else {
		return []ObjectEntry{}
	}
}

// evictWorker drops a worker from routing at once.  Its next heartbeat adds it
// back, so a worker that was only briefly cut off rejoins by itself.
func (c *Coordinator) evictWorker(workerID string) bool {
	c.workerMu.Lock()
	defer c.workerMu.Unlock()
	if _, ok := c.workers[workerID]; ok {
		delete(c.workers, workerID)
		return true
	} else {
		return false
	}
}
