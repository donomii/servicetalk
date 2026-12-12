//go:build !windows

package main

import (
	"os"
	"os/signal"
	"syscall"

	"smt/broker"
)

// toggleTraceOnSignal turns the broker's message trace on or off at each SIGUSR1.
func toggleTraceOnSignal(server *broker.Server) {
	signals := make(chan os.Signal, 1)
	signal.Notify(signals, syscall.SIGUSR1)
	go func() {
		for range signals {
			server.SetTrace(!server.Tracing())
		}
	}()
}
