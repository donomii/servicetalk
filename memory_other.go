//go:build !linux && !darwin && !windows

package main

import (
	"errors"
	"runtime"
)

var errNoMemoryReadings = errors.New("this worker cannot read memory on " + runtime.GOOS)

func osMemoryBytes() (available, total uint64, err error) {
	return 0, 0, errNoMemoryReadings
}

func residentBytes(pids []int) (uint64, error) {
	return 0, errNoMemoryReadings
}
