//go:build linux

package main

import (
	"fmt"
	"os"
	"strconv"
	"strings"
)

// osMemoryBytes reads MemAvailable and MemTotal from /proc/meminfo.
func osMemoryBytes() (available, total uint64, err error) {
	data, err := os.ReadFile("/proc/meminfo")
	if err != nil {
		return 0, 0, err
	} else {
	}
	found := 0
	for _, line := range strings.Split(string(data), "\n") {
		fields := strings.Fields(line)
		if len(fields) < 2 || (fields[0] != "MemAvailable:" && fields[0] != "MemTotal:") {
			continue
		} else {
		}
		kb, err := strconv.ParseUint(fields[1], 10, 64)
		if err != nil {
			return 0, 0, fmt.Errorf("/proc/meminfo %s: %w", fields[0], err)
		} else if fields[0] == "MemAvailable:" {
			available = kb * 1024
			found++
		} else {
			total = kb * 1024
			found++
		}
	}
	if found < 2 {
		return 0, 0, fmt.Errorf("/proc/meminfo has no MemAvailable or no MemTotal line")
	} else {
		return available, total, nil
	}
}

// residentBytes sums the resident memory of the given processes from
// /proc/<pid>/statm.  A process that has exited counts as zero.
func residentBytes(pids []int) (uint64, error) {
	page := uint64(os.Getpagesize())
	var sum uint64
	for _, pid := range pids {
		data, err := os.ReadFile(fmt.Sprintf("/proc/%d/statm", pid))
		if err != nil {
			continue
		} else {
		}
		fields := strings.Fields(string(data))
		if len(fields) < 2 {
			continue
		} else if pages, err := strconv.ParseUint(fields[1], 10, 64); err == nil {
			sum += pages * page
		} else {
		}
	}
	return sum, nil
}
