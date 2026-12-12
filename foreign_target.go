package main

import (
	"debug/elf"
	"debug/macho"
	"debug/pe"
)

// foreignBinaryMatchesTarget reports whether the compiled foreign-class binary
// at path was built for foreignTargetOS/foreignTargetArch.  A class directory
// shared between a Mac and a Linux host (rsync, a shared mount, a committed
// binary) otherwise keeps a binary for the wrong OS: its mtime is newer than
// the sources, so the mtime check alone calls it up to date and exec fails
// with "exec format error".  An unreadable or unrecognised file does not match.
// An architecture this function has no name for is accepted, so exotic hosts
// with prebuilt binaries and no compiler keep working.
func foreignBinaryMatchesTarget(path string) bool {
	goos, goarch, ok := foreignBinaryPlatform(path)
	if !ok {
		return false
	} else if goos != foreignTargetOS() {
		return false
	} else if goarch == "" {
		return true
	} else {
		return goarch == foreignTargetArch()
	}
}

// foreignBinaryPlatform reads the executable header of path and names its OS
// family and architecture in GOOS/GOARCH terms.  goarch is "" when the
// architecture has no mapping here.  ok is false when path is not an ELF,
// Mach-O or PE executable.
func foreignBinaryPlatform(path string) (goos string, goarch string, ok bool) {
	if f, err := elf.Open(path); err == nil {
		defer f.Close()
		return elfGOOS(f.OSABI), elfArches[f.Machine], true
	} else if f, err := macho.Open(path); err == nil {
		defer f.Close()
		return "darwin", machoArches[f.Cpu], true
	} else if f, err := macho.OpenFat(path); err == nil {
		defer f.Close()
		return "darwin", fatArch(f), true
	} else if f, err := pe.Open(path); err == nil {
		defer f.Close()
		return "windows", peArches[f.Machine], true
	} else {
		return "", "", false
	}
}

// elfGOOS maps an ELF OS ABI to GOOS.  Linux toolchains write ELFOSABI_NONE
// (System V) far more often than ELFOSABI_LINUX, so both mean linux.
func elfGOOS(abi elf.OSABI) string {
	if abi == elf.ELFOSABI_FREEBSD {
		return "freebsd"
	} else if abi == elf.ELFOSABI_NETBSD {
		return "netbsd"
	} else if abi == elf.ELFOSABI_OPENBSD {
		return "openbsd"
	} else {
		return "linux"
	}
}

// fatArch returns the target arch when a universal Mach-O binary contains it,
// otherwise the first arch it holds, which then fails the arch comparison.
func fatArch(f *macho.FatFile) string {
	first := ""
	for _, arch := range f.Arches {
		name := machoArches[arch.Cpu]
		if name == foreignTargetArch() {
			return name
		} else if first == "" {
			first = name
		} else {
		}
	}
	return first
}

var elfArches = map[elf.Machine]string{
	elf.EM_AARCH64: "arm64",
	elf.EM_X86_64:  "amd64",
	elf.EM_386:     "386",
	elf.EM_ARM:     "arm",
	elf.EM_RISCV:   "riscv64",
	elf.EM_PPC64:   "ppc64le",
	elf.EM_S390:    "s390x",
}

var machoArches = map[macho.Cpu]string{
	macho.CpuArm64: "arm64",
	macho.CpuAmd64: "amd64",
}

var peArches = map[uint16]string{
	pe.IMAGE_FILE_MACHINE_ARM64: "arm64",
	pe.IMAGE_FILE_MACHINE_AMD64: "amd64",
	pe.IMAGE_FILE_MACHINE_I386:  "386",
}
