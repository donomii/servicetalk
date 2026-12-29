//! Original Linux x86-64 kernel adapter using core::arch, with no FFI library.
//! ABI references (no implementation copied):
//! https://man7.org/linux/man-pages/man2/sigaction.2.html
//! https://man7.org/linux/man-pages/man2/sigreturn.2.html
//! https://man7.org/linux/man-pages/man2/syscall.2.html
//! Linux UAPI arch/x86/include/uapi/asm/signal.h and syscall_64.tbl.

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod native {
    use core::arch::{asm, global_asm};
    use std::io;
    use std::sync::atomic::{AtomicBool, Ordering};

    static STOP: AtomicBool = AtomicBool::new(false);
    static INSTALLED: AtomicBool = AtomicBool::new(false);

    // This label is entered only by the kernel on return from our signal
    // handler. No Rust prologue may modify the kernel-created signal frame.
    global_asm!(
        ".text",
        ".global smalltalk_rs_signal_return",
        ".hidden smalltalk_rs_signal_return",
        ".type smalltalk_rs_signal_return,@function",
        "smalltalk_rs_signal_return:",
        "mov rax, 15",
        "syscall",
        "ud2",
        ".size smalltalk_rs_signal_return, .-smalltalk_rs_signal_return",
    );
    extern "C" {
        fn smalltalk_rs_signal_return();
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Action {
        handler: usize,
        flags: usize,
        restorer: usize,
        mask: u64,
    }
    const _: () = assert!(core::mem::size_of::<Action>() == 32);

    extern "C" fn request_stop(_: i32) {
        // AtomicBool is lock-free on this target. No allocation, locks, I/O,
        // unwinding, runtime access or Smalltalk execution in signal context.
        STOP.store(true, Ordering::Relaxed);
    }

    unsafe fn syscall4(number: usize, a: usize, b: usize, c: usize, d: usize) -> isize {
        let result: isize;
        // SAFETY: callers supply the documented kernel ABI and valid pointers.
        // syscall clobbers rcx/r11, preserves rsp and may access pointed memory.
        unsafe {
            asm!("syscall", inlateout("rax") number as isize => result,
            in("rdi") a, in("rsi") b, in("rdx") c, in("r10") d,
            lateout("rcx") _, lateout("r11") _, options(nostack));
        }
        result
    }
    fn result(code: isize) -> io::Result<()> {
        if code < 0 {
            Err(io::Error::from_raw_os_error((-code) as i32))
        } else {
            Ok(())
        }
    }
    fn action(signal: usize, new: &Action, old: Option<&mut Action>) -> io::Result<()> {
        let old = old.map_or(0, |old| old as *mut Action as usize);
        // SAFETY: Action is the 32-byte x86-64 kernel layout, with the kernel's
        // eight-byte signal mask. Both pointers remain live through syscall.
        result(unsafe { syscall4(13, signal, new as *const Action as usize, old, 8) })
    }

    pub struct Signals {
        previous: [Action; 3],
    }
    impl Signals {
        pub fn install() -> io::Result<Self> {
            if INSTALLED.swap(true, Ordering::SeqCst) {
                return Err(io::Error::other(
                    "Cluster signal handlers already installed",
                ));
            }
            STOP.store(false, Ordering::Relaxed);
            let new = Action {
                handler: request_stop as *const () as usize,
                flags: 0x04000000 | 0x10000000, // SA_RESTORER | SA_RESTART
                restorer: smalltalk_rs_signal_return as *const () as usize,
                mask: 0,
            };
            let mut previous = [Action::default(); 3];
            // SIGCHLD must not be inherited as SIG_IGN/SA_NOCLDWAIT: keep
            // exited leaders unreaped until our Child handle observes them,
            // so a numeric process-group ID cannot be reused before signaling.
            for (index, signal) in [2, 15, 17].into_iter().enumerate() {
                let next = if signal == 17 { Action::default() } else { new };
                if let Err(error) = action(signal, &next, Some(&mut previous[index])) {
                    for restored in (0..index).rev() {
                        let _ = action([2, 15, 17][restored], &previous[restored], None);
                    }
                    INSTALLED.store(false, Ordering::SeqCst);
                    return Err(error);
                }
            }
            Ok(Self { previous })
        }
        pub fn stopping(&self) -> bool {
            STOP.load(Ordering::Relaxed)
        }
    }
    impl Drop for Signals {
        fn drop(&mut self) {
            let _ = action(17, &self.previous[2], None);
            let _ = action(15, &self.previous[1], None);
            let _ = action(2, &self.previous[0], None);
            INSTALLED.store(false, Ordering::SeqCst);
        }
    }

    // Called only for our unreaped child group leader. Reaping is deliberately
    // postponed until after signals, preventing PID/group reuse while signaling.
    pub fn signal_group(pid: u32, signal: usize) -> io::Result<()> {
        if pid <= 1 || pid > i32::MAX as u32 {
            return Err(io::Error::other("Invalid child group"));
        }
        // SAFETY: kill uses integer arguments only. Negative PID selects exactly
        // the child process group; signal is an internal SIGTERM/SIGKILL constant.
        let code = unsafe { syscall4(62, (-(pid as isize)) as usize, signal, 0, 0) };
        if code == -3 {
            Ok(())
        } else {
            result(code)
        } // ESRCH: already exited.
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(crate) use native::{signal_group, Signals};

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub(crate) struct Signals;
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
impl Signals {
    pub fn install() -> std::io::Result<Self> {
        Err(std::io::Error::other(
            "Native cluster supervision requires Linux x86-64",
        ))
    }
    pub fn stopping(&self) -> bool {
        false
    }
}
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub(crate) fn signal_group(_: u32, _: usize) -> std::io::Result<()> {
    Err(std::io::Error::other("Unsupported target"))
}
