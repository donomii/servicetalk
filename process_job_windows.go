//go:build windows

package main

import (
 "os"
 "os/exec"
 "syscall"
)

// configureJobGroup starts the child in its own process group, so a console Ctrl+C or Ctrl+Break aimed at the parent does not reach it (the Windows match for Setpgid).
func configureJobGroup(command *exec.Cmd) { command.SysProcAttr=&syscall.SysProcAttr{CreationFlags:syscall.CREATE_NEW_PROCESS_GROUP} }
func signalJobGroup(command *exec.Cmd,signal os.Signal) error {
 if command.Process==nil { return os.ErrProcessDone } else { return command.Process.Signal(signal) }
}

func configureTerminalIO(terminal *os.File) error { return os.ErrInvalid }
func resizeTerminal(terminal *os.File,columns,rows uint16) error { return os.ErrInvalid }
