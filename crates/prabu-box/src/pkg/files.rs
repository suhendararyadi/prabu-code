//! Unpacking `.deb` archives into the prefix, and taking a package's files out again.

use anyhow::{anyhow, bail, Context, Result};
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Component, Path, PathBuf};

use super::default_profile;
use crate::prefix::{rewrite_bytes_in_place, rewrite_symlink_target, TERMUX_PKG};

/// Commands the app itself puts into `bin`. Termux ships some under the same name.
const APP_FILES: &[&str] = &[
    "bin/pkg",
    "bin/prabu",
    "bin/prabu-box",
    "bin/prabu-ctl",
    "bin/prabu-open-url",
    "bin/xdg-open",
];

/// What a package put into the prefix, as paths relative to it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FileList {
    pub files: Vec<String>,
    /// Settings files. They may hold the user's changes, so they outlive the package.
    #[serde(default)]
    pub config: Vec<String>,
}

/// Unpacks a `.deb` into `prefix`, moving Termux paths to `target_pkg` on the way.
/// `scratch` is a file name for the decompressed archive, which can be very large.
pub fn unpack_deb(
    deb: &Path,
    scratch: &Path,
    prefix: &Path,
    target_pkg: &[u8; 10],
) -> Result<FileList> {
    let result = unpack(deb, scratch, prefix, target_pkg);
    let _ = fs::remove_file(scratch);
    result
}

fn unpack(deb: &Path, scratch: &Path, prefix: &Path, target_pkg: &[u8; 10]) -> Result<FileList> {
    let mut archive = ar::Archive::new(BufReader::new(File::open(deb)?));
    let mut config = Vec::new();
    while let Some(entry) = archive.next_entry() {
        let mut entry = entry.context("read the package archive")?;
        let name = String::from_utf8_lossy(entry.header().identifier()).trim().to_string();
        if name.starts_with("control.tar") {
            let mut control = Vec::new();
            decompress(&name, &mut entry, &mut control)?;
            config = config_files(&control)?;
        } else if name.starts_with("data.tar") {
            let mut out = BufWriter::new(File::create(scratch)?);
            decompress(&name, &mut entry, &mut out)?;
            out.flush()?;
            drop(out);
            let tar = tar::Archive::new(BufReader::new(File::open(scratch)?));
            return unpack_tar(tar, prefix, target_pkg, config);
        }
    }
    bail!("the package has no data.tar")
}

fn decompress(name: &str, input: &mut impl Read, output: &mut impl Write) -> Result<()> {
    match name.rsplit('.').next().unwrap_or_default() {
        "xz" => lzma_rs::xz_decompress(&mut BufReader::new(input), output)
            .map_err(|e| anyhow!("decompress {name}: {e}"))?,
        "gz" => {
            std::io::copy(&mut GzDecoder::new(input), output)?;
        }
        "zst" => {
            let mut decoder = ruzstd::StreamingDecoder::new(input)
                .map_err(|e| anyhow!("decompress {name}: {e}"))?;
            std::io::copy(&mut decoder, output)?;
        }
        "tar" => {
            std::io::copy(input, output)?;
        }
        _ => bail!("unsupported archive format: {name}"),
    }
    Ok(())
}

fn config_files(control_tar: &[u8]) -> Result<Vec<String>> {
    for entry in tar::Archive::new(control_tar).entries()? {
        let mut entry = entry?;
        if entry.path()?.ends_with("conffiles") {
            let mut text = String::new();
            entry.read_to_string(&mut text)?;
            return Ok(text.lines().filter_map(|line| path_in_prefix(line.trim())).collect());
        }
    }
    Ok(Vec::new())
}

fn unpack_tar(
    mut tar: tar::Archive<impl Read>,
    prefix: &Path,
    target_pkg: &[u8; 10],
    config: Vec<String>,
) -> Result<FileList> {
    let mut list = FileList::default();
    for entry in tar.entries()? {
        let mut entry = entry.context("read the package contents")?;
        let Some(rel) = path_in_prefix(&entry.path()?.to_string_lossy()) else {
            continue;
        };
        if rel.is_empty() || APP_FILES.contains(&rel.as_str()) {
            continue;
        }
        let dest = join_checked(prefix, &rel)?;
        let kind = entry.header().entry_type();
        if kind.is_dir() {
            fs::create_dir_all(&dest).with_context(|| format!("create {rel}"))?;
            continue;
        }
        if config.contains(&rel) {
            let keep = keep_config(&dest, target_pkg);
            list.config.push(rel.clone());
            if keep {
                continue;
            }
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }

        if kind.is_symlink() {
            let target = entry.link_name()?.context("symlink without a target")?;
            let (target, _) = rewrite_symlink_target(&target.to_string_lossy(), target_pkg);
            // A real folder stays a folder, the way dpkg treats it.
            if dest.is_dir() && !dest.is_symlink() {
                continue;
            }
            replace(&dest, |tmp| Ok(std::os::unix::fs::symlink(&target, tmp)?))
        } else if kind.is_hard_link() {
            let source = entry.link_name()?.context("hard link without a target")?;
            let source = path_in_prefix(&source.to_string_lossy())
                .with_context(|| format!("{rel} links outside the prefix"))?;
            let source = join_checked(prefix, &source)?;
            // Android doesn't let apps create hard links.
            replace(&dest, |tmp| fs::copy(&source, tmp).map(|_| ()).map_err(Into::into))
        } else if kind.is_file() {
            let mut content = Vec::new();
            entry.read_to_end(&mut content)?;
            if target_pkg != TERMUX_PKG {
                rewrite_bytes_in_place(&mut content, target_pkg);
            }
            let mode = entry.header().mode().unwrap_or(0o644) & 0o7777;
            replace(&dest, |tmp| write_with_mode(tmp, &content, mode))
        } else {
            continue;
        }
        .with_context(|| format!("write {rel}"))?;
        if !list.config.contains(&rel) {
            list.files.push(rel);
        }
    }
    Ok(list)
}

fn write_with_mode(path: &Path, content: &[u8], mode: u32) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::write(path, content)?;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
    Ok(())
}

/// Writes next to `dest` and moves the result into place, so a program that is running
/// keeps its old file and an interrupted install never leaves half of one.
fn replace(dest: &Path, write: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    let name = dest.file_name().context("missing file name")?.to_string_lossy();
    let tmp = dest.with_file_name(format!(".{name}.prabu-new"));
    let _ = fs::remove_file(&tmp);
    write(&tmp)
        .and_then(|()| Ok(fs::rename(&tmp, dest)?))
        .inspect_err(|_| {
            let _ = fs::remove_file(&tmp);
        })
}

fn keep_config(dest: &Path, target_pkg: &[u8; 10]) -> bool {
    match fs::read(dest) {
        // Ours is only a stand-in until bash brings the full one.
        Ok(content) => content != default_profile(target_pkg).as_bytes(),
        Err(_) => dest.is_symlink(),
    }
}

/// `./data/data/com.termux/files/usr/bin/git` -> `bin/git`
fn path_in_prefix(raw: &str) -> Option<String> {
    let path = raw.trim_start_matches("./").trim_start_matches('/');
    let rest = path.strip_prefix("data/data/com.termux/files/usr")?;
    if !rest.is_empty() && !rest.starts_with('/') {
        return None;
    }
    Some(rest.trim_matches('/').to_string())
}

fn join_checked(root: &Path, rel: &str) -> Result<PathBuf> {
    let path = Path::new(rel);
    if path.components().any(|c| !matches!(c, Component::Normal(_))) {
        bail!("unsafe path in the package: {rel}");
    }
    Ok(root.join(path))
}

/// Deletes `files` except those in `keep`, along with the folders this leaves empty.
pub fn remove_files(prefix: &Path, files: &[String], keep: &HashSet<&str>) {
    let mut folders = BTreeSet::new();
    for rel in files.iter().filter(|f| !keep.contains(f.as_str())) {
        let Ok(path) = join_checked(prefix, rel) else {
            continue;
        };
        let _ = fs::remove_file(&path);
        let parents = Path::new(rel).ancestors().skip(1);
        folders.extend(parents.filter(|p| p.components().count() > 1).map(Path::to_path_buf));
    }
    // Deeper folders sort after the ones that contain them.
    for folder in folders.iter().rev() {
        let folder = prefix.join(folder);
        remove_python_cache(&folder);
        let _ = fs::remove_dir(&folder);
    }
}

/// Python leaves its compiled files behind in folders that are otherwise empty by now.
fn remove_python_cache(folder: &Path) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    let names: Vec<_> = entries.flatten().map(|e| e.file_name()).collect();
    if names.len() == 1 && names[0] == "__pycache__" {
        let _ = fs::remove_dir_all(folder.join("__pycache__"));
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use flate2::{write::GzEncoder, Compression};

    const USR: &str = "data/data/com.termux/files/usr";

    fn gzip(data: &[u8]) -> Vec<u8> {
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(data).unwrap();
        enc.finish().unwrap()
    }

    /// Builds a `.deb` from paths inside the prefix and their contents. Contents that
    /// start with `->` become symlinks.
    pub fn build_deb(files: &[(&str, &str)], config: &[&str]) -> Vec<u8> {
        let mut control = tar::Builder::new(Vec::new());
        let conffiles: String = config.iter().map(|c| format!("/{USR}/{c}\n")).collect();
        let mut header = tar::Header::new_gnu();
        header.set_size(conffiles.len() as u64);
        header.set_mode(0o644);
        control.append_data(&mut header, "./conffiles", conffiles.as_bytes()).unwrap();

        let mut data = tar::Builder::new(Vec::new());
        for (path, content) in files {
            let path = format!("./{USR}/{path}");
            let mut header = tar::Header::new_gnu();
            if let Some(target) = content.strip_prefix("->") {
                header.set_entry_type(tar::EntryType::Symlink);
                header.set_size(0);
                data.append_link(&mut header, path, target).unwrap();
            } else {
                header.set_size(content.len() as u64);
                header.set_mode(0o755);
                data.append_data(&mut header, path, content.as_bytes()).unwrap();
            }
        }

        let mut deb = ar::Builder::new(Vec::new());
        for (name, tar) in [
            ("control.tar.gz", control.into_inner().unwrap()),
            ("data.tar.gz", data.into_inner().unwrap()),
        ] {
            let body = gzip(&tar);
            let header = ar::Header::new(name.into(), body.len() as u64);
            deb.append(&header, body.as_slice()).unwrap();
        }
        deb.into_inner().unwrap()
    }

    fn install(prefix: &Path, files: &[(&str, &str)], config: &[&str]) -> Result<FileList> {
        let deb = prefix.join("test.deb");
        fs::write(&deb, build_deb(files, config)).unwrap();
        unpack_deb(&deb, &prefix.join("test.tar"), prefix, b"com.prb.cc")
    }

    #[test]
    fn unpacks_and_moves_paths_to_the_app() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let prefix = dir.path();
        let script = "#!/data/data/com.termux/files/usr/bin/sh\necho ok\n";
        let link = "->/data/data/com.termux/files/usr/bin/demo";
        let list = install(prefix, &[("bin/demo", script), ("bin/alias", link)], &[]).unwrap();

        assert_eq!(list.files, ["bin/demo", "bin/alias"]);
        let text = fs::read_to_string(prefix.join("bin/demo")).unwrap();
        assert!(text.starts_with("#!/data/data/com.prb.cc/files/usr/bin/sh"));
        let mode = fs::metadata(prefix.join("bin/demo")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
        assert_eq!(
            fs::read_link(prefix.join("bin/alias")).unwrap(),
            Path::new("/data/data/com.prb.cc/files/usr/bin/demo")
        );
        assert!(!prefix.join("test.tar").exists());
    }

    #[test]
    fn leaves_the_apps_own_commands_alone() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("bin")).unwrap();
        fs::write(dir.path().join("bin/pkg"), "ours").unwrap();
        let list = install(dir.path(), &[("bin/pkg", "theirs"), ("bin/login", "x")], &[]).unwrap();
        assert_eq!(list.files, ["bin/login"]);
        assert_eq!(fs::read_to_string(dir.path().join("bin/pkg")).unwrap(), "ours");
    }

    #[test]
    fn keeps_changed_settings_but_replaces_our_stand_in_profile() {
        let dir = tempfile::tempdir().unwrap();
        let prefix = dir.path();
        let files = [("etc/profile", "full"), ("etc/tool.conf", "default")];
        fs::create_dir(prefix.join("etc")).unwrap();
        fs::write(prefix.join("etc/profile"), default_profile(b"com.prb.cc")).unwrap();
        let config = ["etc/profile", "etc/tool.conf"];

        let list = install(prefix, &files, &config).unwrap();
        assert_eq!(list.config, config);
        assert!(list.files.is_empty());
        assert_eq!(fs::read_to_string(prefix.join("etc/profile")).unwrap(), "full");

        fs::write(prefix.join("etc/tool.conf"), "mine").unwrap();
        install(prefix, &files, &config).unwrap();
        assert_eq!(fs::read_to_string(prefix.join("etc/tool.conf")).unwrap(), "mine");
    }

    #[test]
    fn refuses_paths_that_leave_the_prefix() {
        assert!(join_checked(Path::new("/p"), "../etc/passwd").is_err());
        assert!(join_checked(Path::new("/p"), "a/../../b").is_err());
        assert_eq!(path_in_prefix("./data/data/com.termux/files/usrlocal/x"), None);
        assert_eq!(path_in_prefix("/data/data/com.termux/files/home/x"), None);
    }

    #[test]
    fn removal_cleans_up_folders_but_spares_shared_files() {
        let dir = tempfile::tempdir().unwrap();
        let prefix = dir.path();
        for file in ["lib/tool/a/x.py", "lib/tool/a/__pycache__/x.pyc", "lib/shared", "bin/tool"] {
            let path = prefix.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }
        let files: Vec<String> =
            ["lib/tool/a/x.py", "lib/shared", "bin/tool"].map(String::from).into();
        remove_files(prefix, &files, &HashSet::from(["lib/shared"]));

        assert!(!prefix.join("lib/tool").exists());
        assert!(prefix.join("lib/shared").exists());
        assert!(prefix.join("bin").exists() && !prefix.join("bin/tool").exists());
    }
}
