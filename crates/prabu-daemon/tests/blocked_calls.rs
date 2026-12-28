use std::process::{Command, Output};

const DAEMON: &str = env!("CARGO_BIN_EXE_prabu-daemon");

fn run(script: &str) -> Output {
    Command::new(DAEMON)
        .args(["run-with-blocked-calls", "python3", "-c", script])
        .output()
        .unwrap()
}

#[test]
fn a_program_goes_on_after_a_blocked_call() {
    // openat2, which Android ends an app for, here also from a thread.
    let output = run("import ctypes, threading\n\
         call = lambda: ctypes.CDLL(None).syscall(437, 0, 0, 0, 0)\n\
         thread = threading.Thread(target=call); thread.start(); thread.join(); call()\n\
         print('still here')");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "still here\n", "{output:?}");
    assert!(output.status.success());
}

#[test]
fn exit_codes_and_signals_are_passed_on() {
    assert_eq!(run("raise SystemExit(7)").status.code(), Some(7));

    let killed = run("import os, signal; os.kill(os.getpid(), signal.SIGTERM)").status;
    let expected = if cfg!(target_arch = "aarch64") { Some(128 + 15) } else { None };
    assert_eq!(killed.code(), expected);

    let missing = Command::new(DAEMON).args(["run-with-blocked-calls", "/none"]).output().unwrap();
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("cannot run /none"), "{missing:?}");
}
