//! The shell that terminals and agents run commands in.

use anyhow::Result;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

const EXEC_FIX: &str = "lib/libtermux-exec-ld-preload.so";

/// Android has no `/usr/bin/env`, so `npm run`, `./script.py` and the like fail with
/// "not found". Termux's exec library redirects such paths, and this small launcher loads
/// it for the shell and everything started from there. Agents take it as `$SHELL`; the
/// name has to stay `bash`, because they go by it.
fn launcher_path(prefix: &Path) -> PathBuf {
    prefix.join("libexec/prabu/bash")
}

/// The launcher, if bash and the exec library are installed.
pub fn agent_shell(prefix: &Path) -> Option<PathBuf> {
    let launcher = launcher_path(prefix);
    let ready = launcher.exists()
        && prefix.join("bin/bash").exists()
        && prefix.join(EXEC_FIX).exists();
    ready.then_some(launcher)
}

pub(crate) fn write_agent_shell(prefix: &Path, target_pkg: &[u8; 10]) -> Result<()> {
    let launcher = launcher_path(prefix);
    if !prefix.join("bin/bash").exists() || !prefix.join(EXEC_FIX).exists() {
        let _ = fs::remove_file(launcher);
        return Ok(());
    }
    let usr = if prefix.starts_with("/data") {
        let pkg = std::str::from_utf8(target_pkg).unwrap_or("com.prb.cc");
        format!("/data/data/{pkg}/files/usr")
    } else {
        prefix.to_string_lossy().into_owned()
    };
    let script = format!(
        "#!{usr}/bin/sh\n\
         LD_PRELOAD={usr}/{EXEC_FIX} exec {usr}/bin/bash \"$@\"\n"
    );
    if fs::read_to_string(&launcher).is_ok_and(|current| current == script) {
        return Ok(());
    }
    if let Some(folder) = launcher.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(&launcher, script)?;
    fs::set_permissions(&launcher, fs::Permissions::from_mode(0o755))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_launcher_follows_what_is_installed() {
        let dir = tempfile::tempdir().unwrap();
        let prefix = dir.path();
        write_agent_shell(prefix, b"com.prb.cc").unwrap();
        assert_eq!(agent_shell(prefix), None);

        for file in ["bin/bash", EXEC_FIX] {
            fs::create_dir_all(prefix.join(file).parent().unwrap()).unwrap();
            fs::write(prefix.join(file), "").unwrap();
        }
        write_agent_shell(prefix, b"com.prb.cc").unwrap();
        let shell = agent_shell(prefix).unwrap();
        assert!(shell.ends_with("bash"));
        let script = fs::read_to_string(&shell).unwrap();
        assert!(script.contains("LD_PRELOAD=") && script.ends_with("/bin/bash \"$@\"\n"));

        fs::remove_file(prefix.join(EXEC_FIX)).unwrap();
        assert_eq!(agent_shell(prefix), None);
        write_agent_shell(prefix, b"com.prb.cc").unwrap();
        assert!(!shell.exists());
    }
}
