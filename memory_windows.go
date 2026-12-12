//go:build windows

package main

import (
	"fmt"
	"unsafe"

	"golang.org/x/sys/windows"
)

var (
	memoryKernel32              = windows.NewLazySystemDLL("kernel32.dll")
	procGlobalMemoryStatusEx    = memoryKernel32.NewProc("GlobalMemoryStatusEx")
	procK32GetProcessMemoryInfo = memoryKernel32.NewProc("K32GetProcessMemoryInfo")
)

// memoryStatusEx is MEMORYSTATUSEX.
type memoryStatusEx struct {
	Length               uint32
	MemoryLoad           uint32
	TotalPhys            uint64
	AvailPhys            uint64
	TotalPageFile        uint64
	AvailPageFile        uint64
	TotalVirtual         uint64
	AvailVirtual         uint64
	AvailExtendedVirtual uint64
}

// processMemoryCounters is PROCESS_MEMORY_COUNTERS.
type processMemoryCounters struct {
	CB                         uint32
	PageFaultCount             uint32
	PeakWorkingSetSize         uintptr
	WorkingSetSize             uintptr
	QuotaPeakPagedPoolUsage    uintptr
	QuotaPagedPoolUsage        uintptr
	QuotaPeakNonPagedPoolUsage uintptr
	QuotaNonPagedPoolUsage     uintptr
	PagefileUsage              uintptr
	PeakPagefileUsage          uintptr
}

// osMemoryBytes reports available and total physical memory from
// GlobalMemoryStatusEx.
func osMemoryBytes() (available, total uint64, err error) {
	status := memoryStatusEx{Length: uint32(unsafe.Sizeof(memoryStatusEx{}))}
	ok, _, callErr := procGlobalMemoryStatusEx.Call(uintptr(unsafe.Pointer(&status)))
	if ok == 0 {
		return 0, 0, fmt.Errorf("GlobalMemoryStatusEx: %w", callErr)
	} else {
		return status.AvailPhys, status.TotalPhys, nil
	}
}

// residentBytes sums the working sets of the given processes.  A process
// that has exited counts as zero.
func residentBytes(pids []int) (uint64, error) {
	var sum uint64
	for _, pid := range pids {
		handle, err := windows.OpenProcess(windows.PROCESS_QUERY_LIMITED_INFORMATION, false, uint32(pid))
		if err != nil {
			continue
		} else {
		}
		counters := processMemoryCounters{CB: uint32(unsafe.Sizeof(processMemoryCounters{}))}
		ok, _, _ := procK32GetProcessMemoryInfo.Call(uintptr(handle), uintptr(unsafe.Pointer(&counters)), uintptr(counters.CB))
		windows.CloseHandle(handle)
		if ok != 0 {
			sum += uint64(counters.WorkingSetSize)
		} else {
		}
	}
	return sum, nil
}
