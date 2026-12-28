//! Snapshots of a project folder around each agent turn, so that a turn can be undone.
//!
//! They live in a Git repository of their own, outside the project. The project's own
//! repository, with its staged changes and history, is never touched and doesn't have to exist.

use anyhow::{bail, Context, Result};
use chrono::{Days, NaiveDate, Utc};
use std::collections::HashSet;
use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use crate::models::FileChange;

/// Larger files, such as videos and databases, are left out.
const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;
/// More than this in one go means the folder holds far more than a project.
const MAX_NEW_FILES: usize = 20_000;
const MAX_NEW_BYTES: u64 = 200 * 1024 * 1024;
/// Listing a project takes well under a second. A home folder can take minutes.
const LIST_LIMIT: Duration = Duration::from_secs(10);
const GIT_LIMIT: Duration = Duration::from_secs(120);
const KEEP_DAYS: u64 = 30;
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const MAX_DIFF_BYTES: usize = 200_000;

/// Skipped even when the project has no `.gitignore`: generated folders, and the board that
/// all sessions of a project share.
const SKIPPED: &str = "\
/.prabu/
node_modules/
.venv/
venv/
__pycache__/
target/debug/
target/release/
.gradle/
.next/
.DS_Store
";

#[derive(Debug)]
pub struct TooLarge {
    /// Whether this was just found out, rather than remembered from earlier today.
    pub new: bool,
}

impl fmt::Display for TooLarge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("This folder is too large to keep copies of, so changes can't be undone here.")
    }
}

impl std::error::Error for TooLarge {}

pub struct Checkpoints {
    git_dir: PathBuf,
    work_tree: PathBuf,
}

impl Checkpoints {
    pub fn open(git_dir: &Path, work_tree: &Path) -> Result<Self> {
        let this = Self { git_dir: git_dir.to_path_buf(), work_tree: work_tree.to_path_buf() };
        if !work_tree.is_dir() {
            bail!("{} does not exist", work_tree.display());
        }
        if !git_dir.join("HEAD").exists() {
            fs::create_dir_all(git_dir)?;
            this.git(&["init", "-q"], b"")?;
            this.git(&["config", "core.compression", "1"], b"")?;
            this.git(&["config", "core.quotePath", "false"], b"")?;
            // Files have to come back byte for byte, whatever the project's attributes say.
            fs::create_dir_all(git_dir.join("info"))?;
            fs::write(git_dir.join("info/attributes"), "* -text -filter -ident -working-tree-encoding\n")?;
        }
        let own_rules = fs::read_to_string(work_tree.join(".git/info/exclude")).unwrap_or_default();
        fs::write(git_dir.join("info/exclude"), format!("{SKIPPED}{own_rules}"))?;
        // Left behind when the app was closed in the middle of a snapshot.
        let _ = fs::remove_file(git_dir.join("index.lock"));
        Ok(this)
    }

    /// Records the folder as it is now and returns the id of the snapshot.
    pub fn snapshot(&self) -> Result<String> {
        let too_large = self.git_dir.join("too-large");
        if modified_within(&too_large, DAY) {
            return Err(TooLarge { new: false }.into());
        }
        let result = self.record();
        if result.as_ref().is_err_and(|e| e.is::<TooLarge>()) {
            fs::write(&too_large, "")?;
        }
        result
    }

    fn record(&self) -> Result<String> {
        let args = ["ls-files", "-z", "-o", "-m", "-d", "--exclude-standard"];
        let listed = successful(args[0], self.run(&args, b"", LIST_LIMIT)?)?;
        let (mut present, mut gone) = (Vec::new(), Vec::new());
        let (mut files, mut bytes) = (0, 0);
        // A trailing slash marks a folder with a repository of its own.
        for path in split_nul(&listed).filter(|p| !p.ends_with(b"/")) {
            let list = match fs::symlink_metadata(self.in_work_tree(path)) {
                Ok(meta) if meta.len() > MAX_FILE_BYTES => continue,
                Ok(meta) if !meta.is_dir() => {
                    files += 1;
                    bytes += meta.len();
                    &mut present
                }
                // Deleted, or a folder took its place.
                _ => &mut gone,
            };
            list.extend_from_slice(path);
            list.push(0);
        }
        if files > MAX_NEW_FILES || bytes > MAX_NEW_BYTES {
            return Err(TooLarge { new: true }.into());
        }
        if !gone.is_empty() {
            self.git(&["update-index", "-z", "--force-remove", "--stdin"], &gone)?;
        }
        if !present.is_empty() {
            // `--remove` is for files that disappear while this runs.
            let args = ["update-index", "-z", "--add", "--remove", "--replace", "--stdin"];
            self.git(&args, &present)?;
        }
        let tree = String::from_utf8(self.git(&["write-tree"], b"")?)?.trim().to_string();
        self.keep(&tree)?;
        Ok(tree)
    }

    /// Protects a snapshot from clean-up, counting from today.
    fn keep(&self, tree: &str) -> Result<()> {
        let name = format!("refs/checkpoints/{}/{tree}", Utc::now().format("%Y%m%d"));
        self.git(&["update-ref", &name, tree], b"")?;
        Ok(())
    }

    /// What differs in `to` compared with `from`.
    pub fn changes(&self, from: &str, to: &str) -> Result<Vec<FileChange>> {
        let args = ["diff-tree", "-r", "-z", "--raw", "--numstat", "--no-renames", from, to];
        let out = self.git(&args, b"")?;
        let mut files: Vec<FileChange> = Vec::new();
        let mut counted = 0;
        let mut fields = split_nul(&out);
        while let Some(field) = fields.next() {
            if field.starts_with(b":") {
                let status = match field.last() {
                    Some(b'A') => "added",
                    Some(b'D') => "deleted",
                    _ => "modified",
                };
                let path = fields.next().context("incomplete diff output")?;
                files.push(FileChange {
                    path: String::from_utf8_lossy(path).into_owned(),
                    status: status.into(),
                    added: 0,
                    removed: 0,
                });
                continue;
            }
            // Line counts follow in a second list, in the same order. Binary files have dashes.
            let line = String::from_utf8_lossy(field);
            let mut parts = line.split('\t').map(|n| n.parse().unwrap_or(0));
            let file = files.get_mut(counted).context("unexpected diff output")?;
            file.added = parts.next().unwrap_or(0);
            file.removed = parts.next().unwrap_or(0);
            counted += 1;
        }
        Ok(files)
    }

    /// The change to one file as a unified diff.
    pub fn diff(&self, from: &str, to: &str, path: &str) -> Result<String> {
        let args =
            ["--literal-pathspecs", "diff-tree", "-r", "-p", "--no-renames", from, to, "--", path];
        let mut out = self.git(&args, b"")?;
        if out.len() > MAX_DIFF_BYTES {
            out.truncate(MAX_DIFF_BYTES);
            out.extend_from_slice("\n… the rest is not shown".as_bytes());
        }
        Ok(String::from_utf8_lossy(&out).into_owned())
    }

    /// What going back to `target` would change in the folder.
    pub fn plan_restore(&self, target: &str) -> Result<Vec<FileChange>> {
        let now = self.snapshot()?;
        self.check_kept(target)?;
        let mut files = self.changes(&now, target)?;
        let ignored = self.ignored_deletions(&files)?;
        files.retain(|f| !ignored.contains(&f.path) && !self.would_be_lost(f));
        Ok(files)
    }

    /// Puts the folder back to how it was in `target`. Returns a snapshot from just before, so
    /// that this can be undone as well, and the files it changed.
    pub fn restore(&self, target: &str) -> Result<(String, Vec<FileChange>)> {
        let before = self.snapshot()?;
        self.check_kept(target)?;
        let mut files = self.changes(&before, target)?;
        // `-m` and `-u` keep what the index knows about unchanged files. Without it, every
        // later snapshot would have to read all of them.
        self.git(&["read-tree", "-m", "-i", target], b"")?;
        // The old ignore rules come first. What they cover was never part of a snapshot, so it
        // is missing from the target without having been missing in the folder.
        self.write(files.iter().filter(|f| is_ignore_file(f)))?;
        let ignored = self.ignored_deletions(&files)?;
        files.retain(|f| !ignored.contains(&f.path));
        // Deleting before writing matters on shared storage, where `A` and `a` are one file.
        for file in files.iter().filter(|f| f.status == "deleted") {
            self.delete(&file.path)?;
        }
        files.retain(|f| is_ignore_file(f) || !self.would_be_lost(f));
        self.write(files.iter().filter(|f| !is_ignore_file(f)))?;
        self.keep(target)?;
        Ok((before, files))
    }

    /// Drops snapshots that are older than a month. Does nothing when it already ran today.
    pub fn clean_up(&self) -> Result<()> {
        let stamp = self.git_dir.join("cleaned-up");
        if modified_within(&stamp, DAY) {
            return Ok(());
        }
        let oldest = Utc::now().date_naive() - Days::new(KEEP_DAYS);
        let names = self.git(&["for-each-ref", "--format=%(refname)", "refs/checkpoints"], b"")?;
        let expired: String = String::from_utf8_lossy(&names)
            .lines()
            .filter(|name| ref_day(name).is_none_or(|day| day < oldest))
            .map(|name| format!("delete {name}\n"))
            .collect();
        self.git(&["update-ref", "--stdin"], expired.as_bytes())?;
        self.git(&["gc", "-q", "--prune=now"], b"")?;
        // Files that were only touched would be read again for every snapshot. Fails when some
        // have really changed, which the next snapshot takes care of.
        self.run(&["update-index", "-q", "--refresh"], b"", GIT_LIMIT)?;
        fs::write(stamp, "")?;
        Ok(())
    }

    fn check_kept(&self, tree: &str) -> Result<()> {
        if tree.len() < 40 || !tree.bytes().all(|b| b.is_ascii_hexdigit()) {
            bail!("invalid checkpoint");
        }
        if self.git(&["cat-file", "-e", &format!("{tree}^{{tree}}")], b"").is_err() {
            bail!("The copy from that time is no longer kept. They are deleted after {KEEP_DAYS} days.");
        }
        Ok(())
    }

    /// Of the files to delete, those the project ignores.
    fn ignored_deletions(&self, files: &[FileChange]) -> Result<HashSet<String>> {
        let paths: Vec<u8> = files
            .iter()
            .filter(|f| f.status == "deleted")
            .flat_map(|f| f.path.bytes().chain([0]))
            .collect();
        if paths.is_empty() {
            return Ok(HashSet::new());
        }
        // Exit code 1 only says that none is ignored.
        let args = ["check-ignore", "--no-index", "-z", "--stdin"];
        let out = self.run(&args, &paths, GIT_LIMIT)?;
        if !matches!(out.status.code(), Some(0 | 1)) {
            bail!("git check-ignore: {}", String::from_utf8_lossy(&out.stderr).trim());
        }
        Ok(split_nul(&out.stdout).map(|p| String::from_utf8_lossy(p).into_owned()).collect())
    }

    /// Whether writing this file would replace something that the snapshot from just before
    /// doesn't have: a file that is too large by now, or a folder with ignored files.
    fn would_be_lost(&self, file: &FileChange) -> bool {
        fs::symlink_metadata(self.in_work_tree(file.path.as_bytes())).is_ok_and(|now| {
            file.status == "added" || file.status == "modified" && now.len() > MAX_FILE_BYTES
        })
    }

    /// Writes files as they are in the index, except for deleted ones.
    fn write<'a>(&self, files: impl Iterator<Item = &'a FileChange>) -> Result<()> {
        let paths: Vec<u8> = files
            .filter(|f| f.status != "deleted")
            .flat_map(|f| f.path.bytes().chain([0]))
            .collect();
        if !paths.is_empty() {
            self.git(&["checkout-index", "-u", "-f", "-z", "--stdin"], &paths)?;
        }
        Ok(())
    }

    fn delete(&self, path: &str) -> Result<()> {
        let full = self.in_work_tree(path.as_bytes());
        match fs::remove_file(&full) {
            Ok(()) => {}
            // Already gone, or a folder is back in its place.
            Err(_) if full.symlink_metadata().map_or(true, |m| m.is_dir()) => {}
            Err(e) => return Err(e).with_context(|| format!("delete {path}")),
        }
        for folder in full.ancestors().skip(1).take_while(|f| *f != self.work_tree) {
            if fs::remove_dir(folder).is_err() {
                break;
            }
        }
        Ok(())
    }

    fn in_work_tree(&self, path: &[u8]) -> PathBuf {
        self.work_tree.join(OsStr::from_bytes(path))
    }

    fn git(&self, args: &[&str], input: &[u8]) -> Result<Vec<u8>> {
        successful(args[0], self.run(args, input, GIT_LIMIT)?)
    }

    fn run(&self, args: &[&str], input: &[u8], limit: Duration) -> Result<Output> {
        let mut child = Command::new("git")
            .args(args)
            .current_dir(&self.work_tree)
            .env("GIT_DIR", &self.git_dir)
            .env("GIT_WORK_TREE", &self.work_tree)
            .env_remove("GIT_INDEX_FILE")
            // The user's settings, such as line ending conversion, don't belong here.
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("run git")?;
        let mut stdin = child.stdin.take().context("git without stdin")?;
        let mut stdout = child.stdout.take().context("git without stdout")?;
        let mut stderr = child.stderr.take().context("git without stderr")?;
        let (done, output) = mpsc::channel();
        std::thread::scope(|scope| {
            // Threads of their own, since git may answer before it has read everything.
            scope.spawn(move || stdin.write_all(input));
            let errors = scope.spawn(move || read_all(&mut stderr));
            scope.spawn(move || done.send(read_all(&mut stdout)));
            let Ok(stdout) = output.recv_timeout(limit) else {
                child.kill()?;
                child.wait()?;
                return Err(TooLarge { new: true }.into());
            };
            let status = child.wait()?;
            Ok(Output { status, stdout, stderr: errors.join().unwrap_or_default() })
        })
    }
}

fn is_ignore_file(file: &FileChange) -> bool {
    file.path.rsplit('/').next() == Some(".gitignore")
}

fn read_all(from: &mut impl Read) -> Vec<u8> {
    let mut bytes = Vec::new();
    let _ = from.read_to_end(&mut bytes);
    bytes
}

fn successful(command: &str, out: Output) -> Result<Vec<u8>> {
    if !out.status.success() {
        bail!("git {command}: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(out.stdout)
}

fn split_nul(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    bytes.split(|b| *b == 0).filter(|part| !part.is_empty())
}

fn modified_within(path: &Path, age: Duration) -> bool {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .is_ok_and(|at| at.elapsed().unwrap_or_default() < age)
}

/// The day in `refs/checkpoints/20261228/<tree>`.
fn ref_day(name: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(name.split('/').nth(2)?, "%Y%m%d").ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder {
        _tmp: tempfile::TempDir,
        path: PathBuf,
        checkpoints: Checkpoints,
    }

    impl Folder {
        fn new(files: &[(&str, &str)]) -> Self {
            let tmp = tempfile::tempdir().unwrap();
            let path = tmp.path().join("project");
            fs::create_dir(&path).unwrap();
            let checkpoints = Checkpoints::open(&tmp.path().join("store.git"), &path).unwrap();
            let this = Self { _tmp: tmp, path, checkpoints };
            for (name, content) in files {
                this.write(name, content);
            }
            this
        }

        fn write(&self, name: &str, content: &str) {
            let path = self.path.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        }

        fn read(&self, name: &str) -> Option<String> {
            fs::read_to_string(self.path.join(name)).ok()
        }

        fn delete(&self, name: &str) {
            fs::remove_file(self.path.join(name)).unwrap();
        }
    }

    fn summary(files: &[FileChange]) -> Vec<(&str, &str, u32, u32)> {
        files.iter().map(|f| (f.path.as_str(), f.status.as_str(), f.added, f.removed)).collect()
    }

    #[test]
    fn a_turn_can_be_undone_and_redone() {
        let dir = Folder::new(&[("a.txt", "one\ntwo\n"), ("sub/b.txt", "b\n"), ("c d.txt", "c")]);
        let start = dir.checkpoints.snapshot().unwrap();
        assert_eq!(dir.checkpoints.snapshot().unwrap(), start);

        dir.write("a.txt", "one\n2\nthree\n");
        dir.delete("sub/b.txt");
        dir.write("new/deep/é.txt", "new\n");
        let end = dir.checkpoints.snapshot().unwrap();
        let files = dir.checkpoints.changes(&start, &end).unwrap();
        assert_eq!(
            summary(&files),
            [
                ("a.txt", "modified", 2, 1),
                ("new/deep/é.txt", "added", 1, 0),
                ("sub/b.txt", "deleted", 0, 1)
            ]
        );
        assert!(dir.checkpoints.diff(&start, &end, "a.txt").unwrap().contains("\n-two\n+2\n"));

        assert_eq!(dir.checkpoints.plan_restore(&start).unwrap().len(), 3);
        let (before, files) = dir.checkpoints.restore(&start).unwrap();
        assert_eq!((&before, files.len()), (&end, 3));
        let known = dir.checkpoints.git(&["ls-files", "--debug"], b"").unwrap();
        assert!(!String::from_utf8(known).unwrap().contains("mtime: 0:0"));
        assert_eq!(dir.checkpoints.snapshot().unwrap(), start);
        assert_eq!(dir.read("a.txt").as_deref(), Some("one\ntwo\n"));
        assert_eq!(dir.read("sub/b.txt").as_deref(), Some("b\n"));
        assert!(!dir.path.join("new").exists());
        assert!(dir.checkpoints.plan_restore(&start).unwrap().is_empty());

        dir.checkpoints.restore(&before).unwrap();
        assert_eq!(dir.read("a.txt").as_deref(), Some("one\n2\nthree\n"));
        assert_eq!(dir.read("new/deep/é.txt").as_deref(), Some("new\n"));
        assert_eq!(dir.read("sub/b.txt"), None);
    }

    #[test]
    fn ignored_files_stay_even_if_the_agent_edits_the_ignore_rules() {
        let dir = Folder::new(&[(".gitignore", ".env\n"), (".env", "SECRET=1"), ("a", "1")]);
        dir.write("node_modules/x/index.js", "x");
        let start = dir.checkpoints.snapshot().unwrap();
        dir.write(".gitignore", "");
        dir.write("a", "2");
        dir.write("node_modules/x/index.js", "y");
        let end = dir.checkpoints.snapshot().unwrap();
        let changed = dir.checkpoints.changes(&start, &end).unwrap();
        assert_eq!(changed.len(), 3, "{changed:?}");

        let (_, files) = dir.checkpoints.restore(&start).unwrap();
        assert_eq!(files.len(), 2, "{files:?}");
        assert_eq!(dir.read(".env").as_deref(), Some("SECRET=1"));
        assert_eq!(dir.read("a").as_deref(), Some("1"));
        assert_eq!(dir.read("node_modules/x/index.js").as_deref(), Some("y"));
    }

    #[test]
    fn line_endings_and_modes_come_back_exactly() {
        use std::os::unix::fs::PermissionsExt;
        let dir = Folder::new(&[(".gitattributes", "* text=auto\n"), ("dos.txt", "a\r\nb\r\n")]);
        dir.write("run.sh", "#!/bin/sh\n");
        let run = dir.path.join("run.sh");
        fs::set_permissions(&run, fs::Permissions::from_mode(0o755)).unwrap();
        let start = dir.checkpoints.snapshot().unwrap();
        dir.write("dos.txt", "changed\n");
        dir.delete("run.sh");
        dir.checkpoints.restore(&start).unwrap();
        assert_eq!(dir.read("dos.txt").as_deref(), Some("a\r\nb\r\n"));
        assert_eq!(fs::metadata(&run).unwrap().permissions().mode() & 0o100, 0o100);
    }

    #[test]
    fn a_file_and_a_folder_can_trade_places() {
        let dir = Folder::new(&[("x", "file"), ("y/inner", "inner")]);
        let start = dir.checkpoints.snapshot().unwrap();
        dir.delete("x");
        dir.write("x/inner", "now a folder");
        dir.delete("y/inner");
        fs::remove_dir(dir.path.join("y")).unwrap();
        dir.write("y", "now a file");
        let (end, _) = dir.checkpoints.restore(&start).unwrap();
        assert_eq!(dir.read("x").as_deref(), Some("file"));
        assert_eq!(dir.read("y/inner").as_deref(), Some("inner"));
        dir.checkpoints.restore(&end).unwrap();
        assert_eq!(dir.read("x/inner").as_deref(), Some("now a folder"));
        assert_eq!(dir.read("y").as_deref(), Some("now a file"));
    }

    #[test]
    fn what_no_snapshot_has_is_never_replaced() {
        let dir = Folder::new(&[(".gitignore", "*.key\n"), ("data.db", "small"), ("x", "file")]);
        let start = dir.checkpoints.snapshot().unwrap();
        let db = fs::File::create(dir.path.join("data.db")).unwrap();
        db.set_len(100).unwrap();
        dir.checkpoints.snapshot().unwrap();
        db.set_len(MAX_FILE_BYTES + 1).unwrap();
        dir.delete("x");
        dir.write("x/a.key", "secret");
        dir.write("x/b", "b");
        assert_eq!(summary(&dir.checkpoints.plan_restore(&start).unwrap()).len(), 1);
        let (_, files) = dir.checkpoints.restore(&start).unwrap();
        assert_eq!(summary(&files), [("x/b", "deleted", 0, 1)]);
        assert_eq!(db.metadata().unwrap().len(), MAX_FILE_BYTES + 1);
        assert_eq!(fs::metadata(dir.path.join("data.db")).unwrap().len(), MAX_FILE_BYTES + 1);
        assert_eq!(dir.read("x/a.key").as_deref(), Some("secret"));
    }

    /// Matters on shared storage, where both names stand for the same file.
    #[test]
    fn a_change_of_case_in_a_name_is_undone() {
        let dir = Folder::new(&[("Button.tsx", "1")]);
        let start = dir.checkpoints.snapshot().unwrap();
        fs::rename(dir.path.join("Button.tsx"), dir.path.join("button.tsx")).unwrap();
        dir.checkpoints.restore(&start).unwrap();
        let names: Vec<_> =
            fs::read_dir(&dir.path).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, ["Button.tsx"]);
        assert_eq!(dir.read("Button.tsx").as_deref(), Some("1"));
    }

    #[test]
    fn the_projects_own_repository_is_left_alone() {
        let dir = Folder::new(&[("a", "1"), ("b", "1")]);
        crate::git::init_repo(&dir.path).unwrap();
        let git = |args: &[&str]| {
            let out = Command::new("git").args(args).current_dir(&dir.path).output().unwrap();
            String::from_utf8(out.stdout).unwrap()
        };
        git(&["add", "a"]);
        fs::write(dir.path.join(".git/info/exclude"), "private\n").unwrap();
        dir.write("private", "keep");
        let status = git(&["status", "--porcelain"]);
        let store = dir._tmp.path().join("store.git");
        let checkpoints = Checkpoints::open(&store, &dir.path).unwrap();
        let start = checkpoints.snapshot().unwrap();
        dir.write("a", "2");
        dir.write("private", "changed");
        checkpoints.restore(&start).unwrap();
        assert_eq!(git(&["status", "--porcelain"]), status);
        assert_eq!(dir.read("private").as_deref(), Some("changed"));
        assert_eq!(git(&["for-each-ref"]), "");
    }

    #[test]
    fn a_huge_folder_is_left_alone_for_a_day() {
        let dir = Folder::new(&[]);
        for i in 0..=MAX_NEW_FILES {
            fs::write(dir.path.join(format!("{i}")), "").unwrap();
        }
        for new in [true, false] {
            let err = dir.checkpoints.snapshot().unwrap_err();
            assert_eq!(err.downcast_ref::<TooLarge>().unwrap().new, new);
        }
        let args = ["cat-file", "--batch-check"];
        let slow = dir.checkpoints.run(&args, &[b'x'; 1 << 20], Duration::ZERO);
        assert!(slow.unwrap_err().is::<TooLarge>());
    }

    #[test]
    fn clean_up_keeps_recent_snapshots_and_drops_old_ones() {
        let dir = Folder::new(&[("a", "1")]);
        let old = dir.checkpoints.snapshot().unwrap();
        let today = format!("refs/checkpoints/{}/{old}", Utc::now().format("%Y%m%d"));
        dir.checkpoints.git(&["update-ref", "refs/checkpoints/20200101/x", &old], b"").unwrap();
        dir.checkpoints.git(&["update-ref", "-d", &today], b"").unwrap();
        dir.write("a", "2");
        let recent = dir.checkpoints.snapshot().unwrap();
        dir.checkpoints.clean_up().unwrap();
        assert!(dir.checkpoints.check_kept(&recent).is_ok());
        let err = dir.checkpoints.restore(&old).unwrap_err().to_string();
        assert!(err.contains("no longer kept"), "{err}");
        assert_eq!(dir.read("a").as_deref(), Some("2"));
        assert!(dir.checkpoints.restore("--help").is_err());
    }
}
