package broker

import (
	"bufio"
	"fmt"
	"net"
	"sync"
	"time"
)

// wire writes frames to one connection from a queue, so a sender never waits
// on the network.  Frames queued while the writer is busy go out together in
// one flush.
type wire struct {
	nc     net.Conn
	limit  int
	mu        sync.Mutex
	queue     [][]byte
	queued    int
	closed    bool
	finishing bool
	err    error
	wake   chan struct{}
	done   chan struct{}
}

func newWire(nc net.Conn, limit int) *wire {
	w := &wire{nc: nc, limit: limit, wake: make(chan struct{}, 1), done: make(chan struct{})}
	go w.run()
	return w
}

// send queues b.  It returns false when the wire is closed, and closes the
// wire when the queue would pass its byte limit (a reader that stopped reading).
func (w *wire) send(b []byte) bool {
	w.mu.Lock()
	if w.closed || w.finishing {
		w.mu.Unlock()
		return false
	} else if w.queued+len(b) > w.limit {
		w.mu.Unlock()
		w.close(fmt.Errorf("broker: more than %d bytes queued for a connection that is not reading", w.limit))
		return false
	} else {
		w.queue = append(w.queue, b)
		w.queued += len(b)
		w.mu.Unlock()
	}
	select {
	case w.wake <- struct{}{}:
	default:
	}
	return true
}

func (w *wire) run() {
	bw := bufio.NewWriterSize(w.nc, 64<<10)
	for {
		select {
		case <-w.wake:
		case <-w.done:
			return
		}
		w.mu.Lock()
		batch := w.queue
		w.queue = nil
		w.queued = 0
		w.mu.Unlock()
		for _, b := range batch {
			if _, err := bw.Write(b); err != nil {
				w.close(err)
				return
			} else {
			}
		}
		if err := bw.Flush(); err != nil {
			w.close(err)
			return
		} else {
		}
		w.mu.Lock()
		finished := w.finishing && len(w.queue) == 0
		w.mu.Unlock()
		if finished {
			w.close(nil)
			return
		} else {
		}
	}
}

// finish sends what is queued, then closes; it closes anyway after wait.
func (w *wire) finish(wait time.Duration) {
	w.mu.Lock()
	w.finishing = true
	w.mu.Unlock()
	select {
	case w.wake <- struct{}{}:
	default:
	}
	select {
	case <-w.done:
	case <-time.After(wait):
		w.close(fmt.Errorf("broker: queued frames not sent within %s", wait))
	}
}

// close shuts the connection once and records the first reason.
func (w *wire) close(err error) {
	w.mu.Lock()
	if w.closed {
		w.mu.Unlock()
		return
	} else {
		w.closed = true
		w.err = err
		w.queue = nil
		w.mu.Unlock()
	}
	close(w.done)
	w.nc.Close()
}

func (w *wire) closeErr() error {
	w.mu.Lock()
	defer w.mu.Unlock()
	return w.err
}
