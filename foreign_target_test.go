package main

import (
	"os"
	"path/filepath"
	"runtime"
	"testing"
	"time"
)

// hostBinaryCopy copies the running test binary, a real executable for this
// host, to dir/name and backdates the C source beside it.
func hostBinaryCopy(t *testing.T, dir, name string) string {
	self, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	} else {
	}
	data, err := os.ReadFile(self)
	if err != nil {
		t.Fatal(err)
	} else {
	}
	path := filepath.Join(dir, name)
	source := filepath.Join(dir, "thing.c")
	old := time.Now().Add(-time.Hour)
	if err := os.WriteFile(path, data, 0755); err != nil {
		t.Fatal(err)
	} else if err := os.WriteFile(source, []byte("int x;\n"), 0644); err != nil {
		t.Fatal(err)
	} else if err := os.Chtimes(source, old, old); err != nil {
		t.Fatal(err)
	} else {
	}
	return path
}

func TestForeignBinaryMatchesHostTarget(t *testing.T) {
	t.Setenv("SMT_FOREIGN_TARGET_GOOS", "")
	t.Setenv("SMT_FOREIGN_TARGET_GOARCH", "")
	t.Setenv("GOOS", "")
	t.Setenv("GOARCH", "")
	path := hostBinaryCopy(t, t.TempDir(), "Thing")
	if !foreignBinaryMatchesTarget(path) {
		t.Fatalf("host binary %s did not match host target %s/%s", path, runtime.GOOS, runtime.GOARCH)
	} else if !upToDate(&ForeignClassInfo{Dir: filepath.Dir(path), BinaryPath: path, Lang: "c"}) {
		t.Fatal("a host binary newer than its sources was not up to date")
	} else {
	}
}

func TestForeignBinaryForAnotherOSIsStale(t *testing.T) {
	other := "linux"
	if runtime.GOOS == "linux" {
		other = "darwin"
	} else {
	}
	path := hostBinaryCopy(t, t.TempDir(), "Thing")
	t.Setenv("SMT_FOREIGN_TARGET_GOOS", other)
	if foreignBinaryMatchesTarget(path) {
		t.Fatalf("%s binary matched target %s", runtime.GOOS, other)
	} else if upToDate(&ForeignClassInfo{Dir: filepath.Dir(path), BinaryPath: path, Lang: "c"}) {
		t.Fatalf("a %s binary was up to date for target %s; it would fail with exec format error", runtime.GOOS, other)
	} else {
	}
}

func TestForeignBinaryForAnotherArchIsStale(t *testing.T) {
	other := "amd64"
	if runtime.GOARCH == "amd64" {
		other = "arm64"
	} else {
	}
	path := hostBinaryCopy(t, t.TempDir(), "Thing")
	t.Setenv("SMT_FOREIGN_TARGET_GOOS", runtime.GOOS)
	t.Setenv("SMT_FOREIGN_TARGET_GOARCH", other)
	if foreignBinaryMatchesTarget(path) {
		t.Fatalf("%s binary matched target arch %s", runtime.GOARCH, other)
	} else {
	}
}

func TestForeignNonExecutableIsStale(t *testing.T) {
	path := filepath.Join(t.TempDir(), "Thing")
	if err := os.WriteFile(path, []byte("#!/bin/sh\necho not a compiled class\n"), 0755); err != nil {
		t.Fatal(err)
	} else if foreignBinaryMatchesTarget(path) {
		t.Fatal("a shell script was accepted as a compiled foreign class")
	} else {
	}
}
