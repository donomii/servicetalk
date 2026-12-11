//go:build windows

package main

import "smt/broker"

// toggleTraceOnSignal does nothing on Windows, which has no SIGUSR1; use --trace.
func toggleTraceOnSignal(*broker.Server) {}
