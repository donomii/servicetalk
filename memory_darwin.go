//go:build darwin

package main

import (
	"encoding/binary"
	"fmt"
	"os"
	"os/exec"
	"strconv"
	"strings"

	"golang.org/x/sys/unix"
)

// darwinAvailablePages are the page counts macOS can hand to a new
// allocation without compressing or swapping anything: free pages, pages
// read ahead speculatively, purgeable pages and file-backed pages it can
// drop.  This is close to Linux's MemAvailable.
var darwinAvailablePages = []string{"vm.page_free_count", "vm.page_speculative_count", "vm.page_purgeable_count", "vm.page_pageable_external_count"}

func sysctlUint(name string) (uint64, error) {
	raw, err := unix.SysctlRaw(name)
	if err != nil {
		return 0, fmt.Errorf("sysctl %s: %w", name, err)
	} else if len(raw) == 4 {
		return uint64(binary.LittleEndian.Uint32(raw)), nil
	} else if len(raw) == 8 {
		return binary.LittleEndian.Uint64(raw), nil
	} else {
		return 0, fmt.Errorf("sysctl %s returned %d bytes, expected 4 or 8", name, len(raw))
	}
}

func osMemoryBytes() (available, total uint64, err error) {
	total, err = sysctlUint("hw.memsize")
	if err != nil {
		return 0, 0, err
	} else {
	}
	var pages uint64
	for _, name := range darwinAvailablePages {
		count, err := sysctlUint(name)
		if err != nil {
			return 0, 0, err
		} else {
			pages += count
		}
	}
	return pages * uint64(os.Getpagesize()), total, nil
}

// residentBytes sums the resident memory of the given processes as ps
// reports it.  A process that has exited counts as zero.
func residentBytes(pids []int) (uint64, error) {
	if len(pids) == 0 {
		return 0, nil
	} else {
	}
	list := make([]string, len(pids))
	for i, pid := range pids {
		list[i] = strconv.Itoa(pid)
	}
	// ps exits with status 1 when some of the processes have gone; the
	// lines it printed for the others still count.
	out, err := exec.Command("ps", "-o", "rss=", "-p", strings.Join(list, ",")).Output()
	if err != nil && len(out) == 0 {
		if _, exited := err.(*exec.ExitError); exited {
			return 0, nil
		} else {
			return 0, fmt.Errorf("ps: %w", err)
		}
	} else {
	}
	var sum uint64
	for _, field := range strings.Fields(string(out)) {
		if kb, err := strconv.ParseUint(field, 10, 64); err == nil {
			sum += kb * 1024
		} else {
		}
	}
	return sum, nil
}
