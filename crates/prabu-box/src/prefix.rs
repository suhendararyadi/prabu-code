use anyhow::{anyhow, Result};
use std::path::Path;
use walkdir::WalkDir;

/// Standard Termux Android package ID (exactly 10 bytes).
pub const TERMUX_PKG: &[u8; 10] = b"com.termux";

/// Default Prabu Code Android package ID (exactly 10 bytes for zero-shift ELF rewriting).
pub const DEFAULT_PRABU_PKG: &[u8; 10] = b"com.prb.cc";

/// Maximum file size eligible for in-memory prefix rewriting (256 MiB).
const MAX_REWRITE_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Debug, Default, Clone)]
pub struct FixStats {
    pub files_scanned: usize,
    pub files_patched: usize,
    pub symlinks_patched: usize,
    pub replacements: usize,
}

/// Parses and validates an exact 10-byte ASCII Android package ID.
pub fn parse_target_pkg(pkg: &str) -> Result<[u8; 10]> {
    let bytes = pkg.as_bytes();
    if bytes.len() != TERMUX_PKG.len() {
        return Err(anyhow!(
            "target package ID `{pkg}` must be exactly 10 bytes (got {}) to match `com.termux`",
            bytes.len()
        ));
    }
    if !bytes.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'.' || *b == b'_') {
        return Err(anyhow!("target package ID `{pkg}` contains invalid characters"));
    }
    let mut out = [0u8; 10];
    out.copy_from_slice(bytes);
    Ok(out)
}

/// Replaces every 10-byte occurrence of `com.termux` in `buf` with `target_pkg` in place.
/// Because both slices have identical length (10 bytes), ELF headers, section offsets,
/// relative jumps, and string tables remain structurally valid.
pub fn rewrite_bytes_in_place(buf: &mut [u8], target_pkg: &[u8; 10]) -> usize {
    if target_pkg == TERMUX_PKG || buf.len() < TERMUX_PKG.len() {
        return 0;
    }
    let mut count = 0usize;
    let mut i = 0usize;
    let end = buf.len() - TERMUX_PKG.len();
    while i <= end {
        if &buf[i..i + TERMUX_PKG.len()] == TERMUX_PKG {
            buf[i..i + TERMUX_PKG.len()].copy_from_slice(target_pkg);
            count += 1;
            i += TERMUX_PKG.len();
        } else {
            i += 1;
        }
    }
    count
}

/// Rewrites `com.termux` inside a UTF-8 symlink target string.
pub fn rewrite_symlink_target(target: &str, target_pkg: &[u8; 10]) -> (String, usize) {
    let pkg_str = std::str::from_utf8(target_pkg).unwrap_or("com.prb.cc");
    let count = target.matches("com.termux").count();
    if count == 0 {
        return (target.to_string(), 0);
    }
    (target.replace("com.termux", pkg_str), count)
}

/// Walks an extracted directory tree and patches both symlinks and file contents in place.
pub fn fix_tree_paths(root: &Path, target_pkg: &[u8; 10]) -> Result<FixStats> {
    let mut stats = FixStats::default();
    if target_pkg == TERMUX_PKG || !root.exists() {
        return Ok(stats);
    }

    for entry in WalkDir::new(root).follow_links(false) {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        let path = entry.path();
        let ft = entry.file_type();

        if ft.is_symlink() {
            if let Ok(target) = std::fs::read_link(path) {
                let target_str = target.to_string_lossy();
                let (patched, count) = rewrite_symlink_target(&target_str, target_pkg);
                if count > 0 {
                    #[cfg(unix)]
                    {
                        let _ = std::fs::remove_file(path);
                        let _ = std::os::unix::fs::symlink(&patched, path);
                    }
                    stats.symlinks_patched += 1;
                    stats.replacements += count;
                }
            }
            continue;
        }

        if !ft.is_file() {
            continue;
        }
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.len() > MAX_REWRITE_BYTES || meta.len() < TERMUX_PKG.len() as u64 {
            continue;
        }

        stats.files_scanned += 1;
        if let Ok(mut data) = std::fs::read(path) {
            let count = rewrite_bytes_in_place(&mut data, target_pkg);
            if count > 0 {
                let perms = meta.permissions();
                // Ensure writable briefly if read-only package file needs patching.
                #[cfg(unix)]
                let was_readonly = {
                    use std::os::unix::fs::PermissionsExt;
                    let mode = perms.mode();
                    if mode & 0o200 == 0 {
                        let mut wp = perms.clone();
                        wp.set_mode(mode | 0o200);
                        let _ = std::fs::set_permissions(path, wp);
                        true
                    } else {
                        false
                    }
                };
                std::fs::write(path, &data)?;
                #[cfg(unix)]
                if was_readonly {
                    let _ = std::fs::set_permissions(path, perms);
                }
                stats.files_patched += 1;
                stats.replacements += count;
            }
        }
    }

    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_exact_10_byte_prefix_without_shifting_offsets() {
        let mut buf = b"#!/data/data/com.termux/files/usr/bin/sh\0\x7fELF/data/data/com.termux/files/usr/lib".to_vec();
        let orig_len = buf.len();
        let count = rewrite_bytes_in_place(&mut buf, b"com.prb.cc");
        assert_eq!(count, 2);
        assert_eq!(buf.len(), orig_len);
        assert_eq!(
            &buf,
            b"#!/data/data/com.prb.cc/files/usr/bin/sh\0\x7fELF/data/data/com.prb.cc/files/usr/lib"
        );
    }

    #[test]
    fn rejects_non_10_byte_pkg_id() {
        assert!(parse_target_pkg("com.prb.cc").is_ok());
        assert!(parse_target_pkg("com.prb.dv").is_ok());
        assert!(parse_target_pkg("com.example.too.long").is_err());
        assert!(parse_target_pkg("com.a").is_err());
    }

    #[test]
    fn patches_directory_files_and_symlinks() {
        let tmp = tempfile::tempdir().unwrap();
        let script = tmp.path().join("hello.sh");
        std::fs::write(&script, "#!/data/data/com.termux/files/usr/bin/bash\necho hi\n").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(
            "/data/data/com.termux/files/usr/bin/bash",
            tmp.path().join("sh-link"),
        )
        .unwrap();

        let stats = fix_tree_paths(tmp.path(), b"com.prb.dv").unwrap();
        assert_eq!(stats.files_patched, 1);
        let text = std::fs::read_to_string(&script).unwrap();
        assert!(text.contains("/data/data/com.prb.dv/files/usr/bin/bash"));
        #[cfg(unix)]
        {
            assert_eq!(stats.symlinks_patched, 1);
            let target = std::fs::read_link(tmp.path().join("sh-link")).unwrap();
            assert_eq!(
                target.to_string_lossy(),
                "/data/data/com.prb.dv/files/usr/bin/bash"
            );
        }
    }
}
