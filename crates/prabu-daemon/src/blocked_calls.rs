//! Android ends an app's program when it uses a system call that Android does not allow, even
//! where the program would manage without. This runs a program so that such a call fails with
//! "not supported" instead, as on an older kernel. It allows nothing that Android does not.

use std::ffi::OsString;
use std::os::unix::process::CommandExt;
use std::process::Command;

use anyhow::{bail, Context, Result};

/// The daemon's own first argument to run the rest of the command line this way.
pub const ARGUMENT: &str = "run-with-blocked-calls";

/// The start of a shell command that runs the rest of it this way.
pub fn runner() -> String {
    match std::env::current_exe() {
        // The program of a unit test is not the daemon.
        Ok(daemon) if !cfg!(test) => format!("\"{}\" {ARGUMENT}", daemon.display()),
        _ => String::new(),
    }
}

/// Takes over the process and ends it together with the program.
pub fn run(command: &[OsString]) -> Result<()> {
    let Some((program, args)) = command.split_first() else {
        bail!("no program given");
    };
    let mut command = Command::new(program);
    command.args(args);
    #[cfg(target_arch = "aarch64")]
    let error = match supervisor::run(command) {
        Ok(code) => std::process::exit(code),
        Err(e) => e,
    };
    #[cfg(not(target_arch = "aarch64"))]
    let error = command.exec();
    Err(error).with_context(|| format!("cannot run {}", program.to_string_lossy()))
}

#[cfg(target_arch = "aarch64")]
mod supervisor {
    use super::*;
    use std::io::{Error, Result};
    use std::mem::{size_of, zeroed};
    use std::ptr::null_mut;
    use std::sync::atomic::{AtomicI32, Ordering};

    use libc::{c_int, c_void, pid_t};

    /// Registers x0 to x30, the stack pointer, the program counter and the state.
    type Registers = [u64; 34];
    const NT_PRSTATUS: usize = 1;
    /// Why the kernel sent SIGSYS: the filter of system calls refused one.
    const SYS_SECCOMP: c_int = 1;

    static PROGRAM: AtomicI32 = AtomicI32::new(0);

    extern "C" fn pass_on(signal: c_int) {
        unsafe { libc::kill(PROGRAM.load(Ordering::Relaxed), signal) };
    }

    fn ptrace(request: c_int, pid: pid_t, address: usize, data: *mut c_void) -> Result<()> {
        let result = unsafe { libc::ptrace(request as _, pid, address as *mut c_void, data) };
        if result == -1 { Err(Error::last_os_error()) } else { Ok(()) }
    }

    /// Returns the exit code of the program, as a shell would give it.
    pub fn run(mut command: Command) -> Result<i32> {
        unsafe {
            command.pre_exec(|| ptrace(libc::PTRACE_TRACEME, 0, 0, null_mut()));
        }
        let program = command.spawn()?.id() as pid_t;
        PROGRAM.store(program, Ordering::Relaxed);
        unsafe {
            // Keys such as Ctrl+C reach the program as well, and it decides.
            for signal in [libc::SIGINT, libc::SIGQUIT, libc::SIGTSTP] {
                libc::signal(signal, libc::SIG_IGN);
            }
            for signal in [libc::SIGTERM, libc::SIGHUP] {
                libc::signal(signal, pass_on as extern "C" fn(c_int) as libc::sighandler_t);
            }
        }
        // It waits at its first instruction. What it starts later is left alone, except threads.
        let mut status = 0;
        unsafe { libc::waitpid(program, &mut status, 0) };
        let options = libc::PTRACE_O_TRACECLONE | libc::PTRACE_O_TRACEEXEC | libc::PTRACE_O_EXITKILL;
        ptrace(libc::PTRACE_SETOPTIONS, program, 0, options as usize as *mut c_void)?;
        ptrace(libc::PTRACE_CONT, program, 0, null_mut())?;

        loop {
            let thread = unsafe { libc::waitpid(-1, &mut status, libc::__WALL) };
            if thread == -1 {
                let error = Error::last_os_error();
                if error.raw_os_error() == Some(libc::EINTR) {
                    continue;
                }
                return Err(error);
            }
            if !libc::WIFSTOPPED(status) {
                if thread != program {
                    continue;
                }
                return Ok(if libc::WIFSIGNALED(status) {
                    128 + libc::WTERMSIG(status)
                } else {
                    libc::WEXITSTATUS(status)
                });
            }
            let signal = match libc::WSTOPSIG(status) {
                libc::SIGSYS if refuse_call(thread).unwrap_or(false) => 0,
                // Of tracing itself, or a request to pause, after which nothing would resume it.
                libc::SIGTRAP | libc::SIGSTOP | libc::SIGTSTP | libc::SIGTTIN | libc::SIGTTOU => 0,
                other => other,
            };
            // Fails when the thread was ended meanwhile, which the next round reports.
            let _ = ptrace(libc::PTRACE_CONT, thread, 0, signal as usize as *mut c_void);
        }
    }

    /// Makes the call that was just stopped return "not supported". False if the signal has
    /// another reason.
    fn refuse_call(thread: pid_t) -> Result<bool> {
        let mut info: libc::siginfo_t = unsafe { zeroed() };
        ptrace(libc::PTRACE_GETSIGINFO, thread, 0, (&raw mut info).cast())?;
        if info.si_code != SYS_SECCOMP {
            return Ok(false);
        }
        let mut registers: Registers = [0; 34];
        let mut area = libc::iovec {
            iov_base: registers.as_mut_ptr().cast(),
            iov_len: size_of::<Registers>(),
        };
        ptrace(libc::PTRACE_GETREGSET, thread, NT_PRSTATUS, (&raw mut area).cast())?;
        // Where the return value goes.
        unsafe { *area.iov_base.cast::<i64>() = -i64::from(libc::ENOSYS) };
        ptrace(libc::PTRACE_SETREGSET, thread, NT_PRSTATUS, (&raw mut area).cast())?;
        Ok(true)
    }
}
