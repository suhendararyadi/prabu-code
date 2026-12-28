//! The app's processes, read from `/proc`. Android hides those of other apps, and does not let
//! apps read `/proc/net` or the uptime.

use std::collections::HashSet;
use std::fs;
use std::net::TcpListener;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Process {
    pub pid: i32,
    pub parent: i32,
    /// The terminal session it belongs to, or 0 when Android does not say.
    pub session: i32,
    /// Clock ticks between the start of the device and of this process. A pid is used again
    /// after a while, but not together with this.
    pub started: u64,
    pub command: Vec<String>,
}

/// Every running process of this user.
pub fn list() -> Vec<Process> {
    let user = unsafe { libc::geteuid() };
    fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.metadata().is_ok_and(|meta| meta.uid() == user))
        .filter_map(|entry| read(entry.file_name().to_str()?.parse().ok()?))
        .collect()
}

/// `None` once it has ended, even if its parent has not noticed yet.
fn read(pid: i32) -> Option<Process> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The name in parentheses may contain anything, also spaces and parentheses.
    let (name, rest) = stat.split_once('(')?.1.rsplit_once(')')?;
    let fields: Vec<&str> = rest.split_whitespace().collect();
    if matches!(*fields.first()?, "Z" | "X") {
        return None;
    }
    let mut command: Vec<String> = fs::read(format!("/proc/{pid}/cmdline"))
        .unwrap_or_default()
        .split(|byte| *byte == 0)
        .map(|word| String::from_utf8_lossy(word).into_owned())
        .collect();
    while command.last().is_some_and(String::is_empty) {
        command.pop();
    }
    if command.is_empty() {
        command.push(name.to_string());
    }
    Some(Process {
        pid,
        parent: fields.get(1)?.parse().ok()?,
        session: fields.get(3)?.parse().ok()?,
        started: fields.get(19)?.parse().ok()?,
        command,
    })
}

/// The process and everything it started, as far as that has not cut itself loose.
pub fn tree(all: &[Process], pid: i32) -> Vec<Process> {
    let mut found: Vec<Process> = all.iter().filter(|p| p.pid == pid).cloned().collect();
    let mut seen = HashSet::from([pid]);
    let mut next = 0;
    while next < found.len() {
        let parent = found[next].pid;
        found.extend(all.iter().filter(|p| p.parent == parent && seen.insert(p.pid)).cloned());
        next += 1;
    }
    found
}

/// Asks the processes to end, and after `grace` makes those end that have not. Blocks until then.
pub fn stop(processes: &[Process], grace: Duration) {
    signal(processes, libc::SIGTERM);
    let deadline = Instant::now() + grace;
    while processes.iter().any(is_running) {
        if Instant::now() >= deadline {
            let all = list();
            let left = processes.iter().filter(|p| is_running(p));
            signal(&left.flat_map(|p| tree(&all, p.pid)).collect::<Vec<_>>(), libc::SIGKILL);
            return;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

fn signal(processes: &[Process], signal: libc::c_int) {
    for process in processes.iter().filter(|p| p.pid > 1 && is_running(p)) {
        unsafe { libc::kill(process.pid, signal) };
    }
}

fn is_running(process: &Process) -> bool {
    read(process.pid).is_some_and(|now| now.started == process.started)
}

impl Process {
    /// Bytes of memory, with shared memory divided among those who use it.
    pub fn memory(&self) -> u64 {
        let rollup = fs::read_to_string(format!("/proc/{}/smaps_rollup", self.pid));
        let kilobytes = rollup.ok().and_then(|text| {
            let line = text.lines().find_map(|line| line.strip_prefix("Pss:"))?;
            line.split_whitespace().next()?.parse::<u64>().ok()
        });
        kilobytes.unwrap_or(0) * 1024
    }

    pub fn age(&self) -> Duration {
        let mut now = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        let ticks = unsafe {
            libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut now);
            libc::sysconf(libc::_SC_CLK_TCK).max(1) as u64
        };
        Duration::from_secs((now.tv_sec as u64).saturating_sub(self.started / ticks))
    }

    pub fn folder(&self) -> Option<PathBuf> {
        fs::read_link(format!("/proc/{}/cwd", self.pid)).ok()
    }

    /// A variable from the environment it was started with.
    pub fn variable(&self, name: &str) -> Option<String> {
        let environment = fs::read(format!("/proc/{}/environ", self.pid)).ok()?;
        environment.split(|byte| *byte == 0).find_map(|entry| {
            let value = std::str::from_utf8(entry).ok()?.strip_prefix(name)?.strip_prefix('=')?;
            Some(value.to_string())
        })
    }

    pub fn open_files(&self) -> Vec<PathBuf> {
        let entries = fs::read_dir(format!("/proc/{}/fd", self.pid)).into_iter().flatten().flatten();
        entries.filter_map(|entry| fs::read_link(entry.path()).ok()).collect()
    }

    /// The TCP ports it accepts connections on.
    pub fn ports(&self) -> Vec<u16> {
        if !may_copy_sockets() {
            return Vec::new();
        }
        let sockets: Vec<RawFd> = fs::read_dir(format!("/proc/{}/fd", self.pid))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| {
                fs::read_link(entry.path())
                    .is_ok_and(|target| target.as_os_str().as_encoded_bytes().starts_with(b"socket:"))
            })
            .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
            .collect();
        if sockets.is_empty() {
            return Vec::new();
        }
        let Some(process) = owned(unsafe { libc::syscall(libc::SYS_pidfd_open, self.pid, 0) })
        else {
            return Vec::new();
        };
        let mut ports: Vec<u16> = sockets
            .into_iter()
            .filter_map(|socket| {
                let process = process.as_raw_fd();
                owned(unsafe { libc::syscall(libc::SYS_pidfd_getfd, process, socket, 0) })
            })
            .filter(accepts_connections)
            .filter_map(|socket| Some(TcpListener::from(socket).local_addr().ok()?.port()))
            .collect();
        ports.sort_unstable();
        ports.dedup();
        ports
    }
}

fn owned(result: libc::c_long) -> Option<OwnedFd> {
    (result >= 0).then(|| unsafe { OwnedFd::from_raw_fd(result as RawFd) })
}

fn accepts_connections(socket: &OwnedFd) -> bool {
    let mut value: libc::c_int = 0;
    let mut size = std::mem::size_of_val(&value) as libc::socklen_t;
    let result = unsafe {
        let value = std::ptr::addr_of_mut!(value).cast();
        libc::getsockopt(socket.as_raw_fd(), libc::SOL_SOCKET, libc::SO_ACCEPTCONN, value, &mut size)
    };
    result == 0 && value != 0
}

/// Android ends a process that uses a system call it does not allow to apps. These two are
/// allowed since Android 12.
#[cfg(target_os = "android")]
fn may_copy_sockets() -> bool {
    use std::sync::OnceLock;
    static ALLOWED: OnceLock<bool> = OnceLock::new();
    *ALLOWED.get_or_init(|| {
        let mut value = [0 as libc::c_char; 92];
        let name = c"ro.build.version.sdk";
        let version = unsafe {
            libc::__system_property_get(name.as_ptr(), value.as_mut_ptr());
            std::ffi::CStr::from_ptr(value.as_ptr())
        };
        version.to_str().ok().and_then(|v| v.parse::<u32>().ok()).is_some_and(|sdk| sdk >= 31)
    })
}

#[cfg(not(target_os = "android"))]
fn may_copy_sockets() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    fn wait_for<T>(mut check: impl FnMut() -> Option<T>) -> T {
        for _ in 0..200 {
            if let Some(found) = check() {
                return found;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("took too long");
    }

    #[test]
    fn describes_itself() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let _client = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let me = read(std::process::id() as i32).unwrap();
        assert!(list().contains(&me));
        assert!(me.ports().contains(&listener.local_addr().unwrap().port()));
        assert!(me.memory() > 100_000);
        assert!(me.age() < Duration::from_secs(3600));
        assert_eq!(me.folder(), std::env::current_dir().ok());
        assert_eq!(me.variable("PATH"), std::env::var("PATH").ok());
        assert_eq!(me.variable("PAT"), None);
    }

    #[test]
    fn stops_a_process_with_everything_it_started() {
        // The inner shell does not react to being asked.
        let script = "sh -c 'trap \"\" TERM; while :; do sleep 1; done' & sleep 60 & wait";
        let mut child =
            Command::new("sh").args(["-c", script]).stdout(Stdio::null()).spawn().unwrap();
        let pid = child.id() as i32;
        let family = wait_for(|| Some(tree(&list(), pid)).filter(|family| family.len() >= 4));
        assert_eq!(family[0].pid, pid);
        std::thread::sleep(Duration::from_millis(100));

        let begun = Instant::now();
        stop(&family, Duration::from_millis(300));
        assert!(begun.elapsed() >= Duration::from_millis(300));
        child.wait().unwrap();
        wait_for(|| (!family.iter().any(is_running)).then_some(()));

        // Another process with the same pid would be left alone.
        let me = read(std::process::id() as i32).unwrap();
        stop(&[Process { started: me.started + 1, ..me }], Duration::ZERO);
    }
}
