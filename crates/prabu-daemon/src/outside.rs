//! What agents change outside their project folder, where Undo does not reach.

use prabu_core::{git, CanonicalEvent, CanonicalEventKind, OutsideFolder, Session};
use regex::Regex;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, SystemTime};

use crate::handoff::written_files;
use crate::orchestrator::append_and_emit;
use crate::state::AppState;

const MAX_LISTED_FILES: usize = 50;
const MAX_REPOS: usize = 8;
const MAX_EVENTS: usize = 5000;

/// A path in a shell command, as far as it does not depend on the current directory.
static PATH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?:^|[\s"'=:(<>;|&,])((?:~|\$HOME|\$\{HOME\}|\$PREFIX|\$\{PREFIX\}|\.\.)?/[^\s"'`;|&<>(),:]*)"#,
    )
    .unwrap()
});

/// Adds the files to the chat that changed elsewhere since the event `start_seq`.
pub async fn record(state: &AppState, session: &Session, start_seq: i64) {
    let events = state.db.list_events_since(session.id.clone(), start_seq - 1, MAX_EVENTS).await;
    let worktree = state.db.get_worktree(session.worktree_id.clone()).await;
    let (Ok(events), Ok(Some(worktree))) = (events, worktree) else {
        return;
    };
    let places = Places {
        project: worktree.path.into(),
        prefix: state.prefix_dir.clone(),
        data: state.data_dir.clone(),
    };
    let folders = tokio::task::spawn_blocking(move || changed(&events, &places)).await;
    let Some(folders) = folders.ok().filter(|folders| !folders.is_empty()) else {
        return;
    };
    let event = CanonicalEventKind::ChangedOutside { folders };
    if let Err(e) = append_and_emit(state, &session.id, event).await {
        tracing::warn!("could not record files changed outside the project: {e:#}");
    }
}

struct Places {
    project: PathBuf,
    prefix: PathBuf,
    data: PathBuf,
}

impl Places {
    fn home(&self) -> PathBuf {
        self.prefix.join("home")
    }

    fn expand(&self, path: &str) -> PathBuf {
        for (names, folder) in [
            (["~/", "$HOME/", "${HOME}/"].as_slice(), self.home()),
            (["$PREFIX/", "${PREFIX}/"].as_slice(), self.prefix.clone()),
        ] {
            if let Some(rest) = names.iter().find_map(|name| path.strip_prefix(name)) {
                return folder.join(rest);
            }
        }
        self.project.join(path)
    }

    /// The project itself, and what the app, the engines and the system keep for themselves.
    fn is_ignored(&self, path: &Path) -> bool {
        if ["/proc", "/sys", "/dev"].iter().any(|dir| path.starts_with(dir)) {
            return true;
        }
        let home = identity(&self.home());
        let own = [&self.project, &self.data, &self.prefix.join("tmp")].map(|dir| identity(dir));
        path.ancestors().any(|dir| {
            let hidden = dir.file_name().is_some_and(|name| name.as_encoded_bytes()[0] == b'.');
            let id = identity(dir);
            id.is_some() && own.contains(&id)
                || hidden && dir.is_dir() && dir.parent().and_then(identity) == home
        })
    }
}

/// Android shows app folders under more than one path, so paths alone cannot be compared.
pub fn identity(path: &Path) -> Option<(u64, u64)> {
    path.metadata().ok().map(|meta| (meta.dev(), meta.ino()))
}

pub fn same_folder(a: &Path, b: &Path) -> bool {
    a == b || identity(a).is_some_and(|id| identity(b) == Some(id))
}

/// Repositories are searched as a whole, because a command rarely names each file it changes.
/// Anywhere else only files that were named count.
fn changed(events: &[CanonicalEvent], places: &Places) -> Vec<OutsideFolder> {
    let Some(since) = events.first().map(|event| event.created_at.into()) else {
        return Vec::new();
    };
    let mut repos = Vec::new();
    let mut seen = HashSet::new();
    let mut named: BTreeMap<PathBuf, Vec<String>> = BTreeMap::new();
    for path in named_paths(events, places) {
        let Some(existing) = path.ancestors().find(|p| p.exists()) else { continue };
        let Ok(real) = existing.canonicalize() else { continue };
        if places.is_ignored(&real) {
            continue;
        }
        if let Some(repo) = real.ancestors().find(|dir| dir.join(".git").exists()) {
            if repos.len() < MAX_REPOS && seen.insert(identity(repo)) {
                repos.push(repo.to_path_buf());
            }
        } else if existing == path && changed_since(&real, since) && seen.insert(identity(&real)) {
            if let (Some(folder), Some(name)) = (real.parent(), real.file_name()) {
                let files = named.entry(folder.to_path_buf()).or_default();
                files.push(name.to_string_lossy().into_owned());
            }
        }
    }

    let in_repos = repos.into_iter().map(|repo| {
        let mut files = git::list_files(&repo).unwrap_or_default();
        files.retain(|file| {
            let path = repo.join(file);
            !file.starts_with(".prabu/") && changed_since(&path, since) && !places.is_ignored(&path)
        });
        (repo, true, files)
    });
    let elsewhere = named.into_iter().map(|(folder, files)| (folder, false, files));
    in_repos
        .chain(elsewhere)
        .filter(|(_, _, files)| !files.is_empty())
        .map(|(folder, is_repo, mut files)| {
            let file_count = files.len();
            files.truncate(MAX_LISTED_FILES);
            OutsideFolder { path: folder.to_string_lossy().into(), is_repo, files, file_count }
        })
        .collect()
}

fn named_paths(events: &[CanonicalEvent], places: &Places) -> Vec<PathBuf> {
    let mut paths = written_files(events, &places.project.to_string_lossy());
    for event in events {
        let CanonicalEventKind::ToolCall { args, .. } = &event.payload else { continue };
        for command in ["command", "cmd", "CommandLine"].iter().filter_map(|key| args.get(key)) {
            let words = match command {
                Value::Array(words) => words.iter().filter_map(Value::as_str).collect(),
                other => Vec::from_iter(other.as_str()),
            };
            for text in words {
                paths.extend(PATH.captures_iter(text).map(|found| found[1].to_string()));
            }
        }
    }
    let mut seen = HashSet::new();
    paths.retain(|path| seen.insert(path.clone()));
    paths.iter().map(|path| places.expand(path)).collect()
}

/// Goes by the time of the last change to the file's entry, which also covers files that were
/// moved here or unpacked with an old date.
fn changed_since(path: &Path, since: SystemTime) -> bool {
    path.symlink_metadata().is_ok_and(|meta| {
        let changed = Duration::new(meta.ctime().max(0) as u64, meta.ctime_nsec() as u32);
        meta.is_file() && SystemTime::UNIX_EPOCH + changed >= since
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use serde_json::json;
    use std::fs;

    fn call(args: Value) -> CanonicalEvent {
        let payload =
            CanonicalEventKind::ToolCall { call_id: "c".into(), tool_name: "t".into(), args };
        let id = String::from("e");
        CanonicalEvent { id, session_id: "s".into(), seq: 1, payload, created_at: Utc::now() }
    }

    #[test]
    fn finds_what_changed_outside_the_project() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let places = Places {
            project: root.join("home/app"),
            prefix: root.clone(),
            data: root.join("data"),
        };
        let write = |path: &str| {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "x").unwrap();
        };
        for path in ["app/a.txt", "other/old.txt", "other/sub/new.txt", "notes/old.txt", "idle/a"] {
            write(&format!("home/{path}"));
        }
        fs::write(root.join("home/other/.gitignore"), "*.log\n").unwrap();
        for repo in ["home/app", "home/other", "home/idle"] {
            git::init_repo(&root.join(repo)).unwrap();
        }
        std::thread::sleep(Duration::from_millis(50));

        let mut events = vec![
            call(json!({ "command": "cd ~/other/sub; echo x > new.txt; cat ~/notes/old.txt" })),
            call(json!({ "command": ["sh", "-c", "cp a $HOME/notes/new.txt && cat ../idle/a"] })),
            call(json!({ "CommandLine": "echo > \"${PREFIX}/tmp/t\"; curl https://x.org/y" })),
            call(json!({ "file_path": root.join("home/b.txt"), "content": "x" })),
            call(json!({ "file_path": root.join("home/read.txt") })),
            call(json!({ "command": "echo x > ~/.engine/state; echo x >$PREFIX/data/db" })),
        ];
        assert!(changed(&events, &places).is_empty());
        for path in [
            "home/app/a.txt",
            "home/other/sub/new.txt",
            "home/other/debug.log",
            "home/other/.prabu/board.md",
            "home/notes/new.txt",
            "home/notes/unnamed.txt",
            "home/b.txt",
            "home/read.txt",
            "home/.engine/state",
            "tmp/t",
            "data/db",
        ] {
            write(path);
        }
        fs::rename(root.join("home/notes/old.txt"), root.join("home/other/moved.txt")).unwrap();

        let folder = |path: &str, is_repo: bool, files: &[&str]| OutsideFolder {
            path: root.join(path).to_string_lossy().into(),
            is_repo,
            files: files.iter().map(|file| file.to_string()).collect(),
            file_count: files.len(),
        };
        let expected = [
            folder("home/other", true, &["moved.txt", "sub/new.txt"]),
            folder("home", false, &["b.txt"]),
            folder("home/notes", false, &["new.txt"]),
        ];
        assert_eq!(changed(&events, &places), expected);

        events[0].created_at = Utc::now() + Duration::from_secs(1);
        assert!(changed(&events, &places).is_empty());
    }
}
