//! Undo for what agents change: a checkpoint of the project folder around every turn.

use anyhow::{anyhow, bail, Result};
use prabu_core::checkpoint::{Checkpoints, TooLarge};
use prabu_core::{CanonicalEvent, CanonicalEventKind, FileChange, Session, SessionStatus, Worktree};
use std::path::Path;

use crate::orchestrator::append_and_emit;
use crate::outside;
use crate::state::AppState;

/// More would only make the chat slow. The count is always complete.
const MAX_LISTED_FILES: usize = 200;
const MAX_NAMED_FILES: usize = 20;

/// Remembers the folder as it is now, just before the agent starts.
pub async fn before_turn(state: &AppState, session: &Session) {
    let tree = match in_session_folder(state, session, |c| c.snapshot()).await {
        Ok(tree) => tree,
        Err(e) => {
            report(state, session, e).await;
            String::new()
        }
    };
    let last = state.db.list_events(session.id.clone(), 1).await.unwrap_or_default();
    let start = format!("{tree} {}", last.first().map_or(0, |event| event.seq));
    let _ = state.db.set_setting(start_key(session), start).await;
}

/// Adds the files that changed since the turn started to the chat. Also finishes a turn that
/// was cut off when the app closed.
pub async fn after_turn(state: &AppState, session: &Session) {
    let start = state.db.get_setting(start_key(session)).await.ok().flatten().unwrap_or_default();
    let _ = state.db.set_setting(start_key(session), String::new()).await;
    let (before, start_seq) = start.split_once(' ').unwrap_or((&start, ""));
    if !before.is_empty() {
        compare(state, session, before.to_string()).await;
    }
    if let Ok(start_seq) = start_seq.parse() {
        outside::record(state, session, start_seq).await;
    }
}

async fn compare(state: &AppState, session: &Session, before: String) {
    let from = before.clone();
    let compared = in_session_folder(state, session, move |c| {
        let after = c.snapshot()?;
        let files = c.changes(&from, &after)?;
        Ok((after, files))
    });
    match compared.await {
        Ok((after, files)) => record(state, session, before, after, files, false).await,
        Err(e) => report(state, session, e).await,
    }
}

/// The files that going back to before `event_id` would change.
pub async fn plan(state: &AppState, session_id: &str, event_id: &str) -> Result<Vec<FileChange>> {
    let (session, before, _) = find(state, session_id, event_id).await?;
    in_session_folder(state, &session, move |c| c.plan_restore(&before)).await
}

/// Puts the folder back to how it was before `event_id`.
pub async fn restore(state: &AppState, session_id: &str, event_id: &str) -> Result<usize> {
    let (session, target, _) = find(state, session_id, event_id).await?;
    let worktree = worktree_of(state, &session).await?;
    let lock = state.folder_lock(&worktree.id).lock_owned().await;
    // An agent that starts from here on waits for the lock before it touches any file.
    let sessions = state.db.list_sessions(Some(session.project_id.clone())).await?;
    if sessions.iter().any(|s| {
        s.worktree_id == worktree.id
            && (state.runs.is_active(&s.id)
                || matches!(s.status, SessionStatus::Working | SessionStatus::Blocked))
    }) {
        bail!("An agent is still working in this folder. Stop it or let it finish first.");
    }
    let after = target.clone();
    let (before, files) = run(state, &worktree, move |c| c.restore(&target)).await?;
    drop(lock);
    let count = files.len();
    record(state, &session, before, after, files, true).await;
    Ok(count)
}

/// What happened to one file in `event_id`, as a unified diff.
pub async fn diff(
    state: &AppState,
    session_id: &str,
    event_id: &str,
    path: String,
) -> Result<String> {
    let (session, before, after) = find(state, session_id, event_id).await?;
    in_session_folder(state, &session, move |c| c.diff(&before, &after, &path)).await
}

/// Tells the agent which files the user put back since it last answered. It would otherwise go
/// on as if its own changes were still there.
pub fn note_for_agent(events: &[CanonicalEvent]) -> Option<String> {
    let mut names: Vec<&str> = Vec::new();
    let mut count = 0;
    for event in events.iter().rev() {
        match &event.payload {
            CanonicalEventKind::FilesChanged { restored: true, files, file_count, .. } => {
                count += file_count;
                names.extend(files.iter().map(|f| f.path.as_str()));
            }
            // A message that was stopped early may never have reached the agent.
            CanonicalEventKind::AssistantMessage { .. }
            | CanonicalEventKind::Thinking { .. }
            | CanonicalEventKind::ToolCall { .. } => break,
            _ => {}
        }
    }
    if names.is_empty() {
        return None;
    }
    names.sort_unstable();
    names.dedup();
    let more = if names.len() > MAX_NAMED_FILES || count > names.len() { " and more" } else { "" };
    names.truncate(MAX_NAMED_FILES);
    Some(format!(
        "[Note from Prabu Code: since your last answer, the user put files back to an earlier \
         version: {}{more}. Read them again before you rely on or edit them.]",
        names.join(", ")
    ))
}

/// Drops old checkpoints, and all of them for folders that are no longer part of a project.
pub async fn clean_up(state: &AppState) {
    let Ok(entries) = std::fs::read_dir(state.data_dir.join("checkpoints")) else {
        return;
    };
    for entry in entries.flatten() {
        let id = entry.file_name().to_string_lossy().into_owned();
        let Ok(worktree) = state.db.get_worktree(id.clone()).await else {
            continue;
        };
        let _lock = state.folder_lock(&id).lock_owned().await;
        let result = match worktree {
            Some(worktree) if !Path::new(&worktree.path).is_dir() => Ok(()),
            Some(worktree) => run(state, &worktree, |c| c.clean_up()).await,
            None => std::fs::remove_dir_all(entry.path()).map_err(Into::into),
        };
        if let Err(e) = result {
            tracing::warn!("could not clean up checkpoints of {id}: {e:#}");
        }
    }
}

fn start_key(session: &Session) -> String {
    format!("turn_start:{}", session.id)
}

async fn find(
    state: &AppState,
    session_id: &str,
    event_id: &str,
) -> Result<(Session, String, String)> {
    let session = state.db.get_session(session_id.to_string()).await?;
    let event = state.db.get_event(session_id.to_string(), event_id.to_string()).await?;
    match (session, event.map(|e| e.payload)) {
        (Some(session), Some(CanonicalEventKind::FilesChanged { before, after, .. })) => {
            Ok((session, before, after))
        }
        _ => bail!("checkpoint not found"),
    }
}

async fn worktree_of(state: &AppState, session: &Session) -> Result<Worktree> {
    let worktree = state.db.get_worktree(session.worktree_id.clone()).await?;
    worktree.ok_or_else(|| anyhow!("worktree {} not found", session.worktree_id))
}

async fn in_session_folder<T: Send + 'static>(
    state: &AppState,
    session: &Session,
    work: impl FnOnce(&Checkpoints) -> Result<T> + Send + 'static,
) -> Result<T> {
    let worktree = worktree_of(state, session).await?;
    let _lock = state.folder_lock(&worktree.id).lock_owned().await;
    run(state, &worktree, work).await
}

/// Callers hold the folder's lock.
async fn run<T: Send + 'static>(
    state: &AppState,
    worktree: &Worktree,
    work: impl FnOnce(&Checkpoints) -> Result<T> + Send + 'static,
) -> Result<T> {
    let store = state.data_dir.join("checkpoints").join(&worktree.id);
    let folder = worktree.path.clone();
    tokio::task::spawn_blocking(move || work(&Checkpoints::open(&store, Path::new(&folder))?))
        .await?
}

async fn record(
    state: &AppState,
    session: &Session,
    before: String,
    after: String,
    mut files: Vec<FileChange>,
    restored: bool,
) {
    if files.is_empty() {
        return;
    }
    let file_count = files.len();
    files.truncate(MAX_LISTED_FILES);
    let payload = CanonicalEventKind::FilesChanged { before, after, files, file_count, restored };
    if let Err(e) = append_and_emit(state, &session.id, payload).await {
        tracing::warn!("could not record changed files: {e:#}");
    }
}

/// A turn goes on without a checkpoint. The user hears about it once when the folder is too
/// large; a missing Git is offered in Settings and in the Changes tab.
async fn report(state: &AppState, session: &Session, error: anyhow::Error) {
    tracing::info!("no checkpoint for session {}: {error:#}", session.id);
    if error.downcast_ref::<TooLarge>().is_some_and(|e| e.new) {
        let notice =
            CanonicalEventKind::SystemNotice { level: "info".into(), text: error.to_string() };
        let _ = append_and_emit(state, &session.id, notice).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{build_router, orchestrator, AuthState};
    use chrono::Utc;
    use prabu_core::{AgentKind, DbHandle, Project};
    use prabu_pty::PtyManager;
    use serde_json::Value;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Duration;

    const CLAUDE: &str = r#"#!/bin/sh
prompt="$(cat)"
echo "$prompt" > "$HOME/prompt"
echo '{"type":"system","subtype":"init","session_id":"sid","model":"claude-opus-5-6"}'
case "$prompt" in
  *edit*) echo 2 > a.txt; mkdir -p new; echo new > new/b.txt; echo 2 > .env;;
  *wait*) exec sleep 30;;
  *elsewhere*)
    echo '{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t","name":"Bash","input":{"command":"echo 1 > ~/note.txt"}}]}}'
    echo 1 > "$HOME/note.txt";;
esac
echo '{"type":"assistant","message":{"content":[{"type":"text","text":"ok"}]}}'
echo '{"type":"result","subtype":"success","session_id":"sid","is_error":false}'
"#;

    async fn turn(state: &AppState, prompt: &str) {
        orchestrator::start_turn(state.clone(), "s".into(), prompt.into(), true).await.unwrap();
        orchestrator::wait_for_sessions(state, &["s".into()], 20).await.unwrap();
    }

    async fn last_event(state: &AppState) -> CanonicalEvent {
        state.db.list_events("s".into(), 1).await.unwrap().remove(0)
    }

    #[tokio::test]
    async fn a_turn_is_undone_and_the_agent_hears_about_it() {
        let tmp = tempfile::tempdir().unwrap();
        let prefix = tmp.path().join("prefix");
        let folder = tmp.path().join("project");
        for dir in [&prefix.join("bin"), &prefix.join("home"), &folder] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let claude = prefix.join("bin/claude");
        std::fs::write(&claude, CLAUDE).unwrap();
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(folder.join("a.txt"), "1\n").unwrap();
        std::fs::write(folder.join(".env"), "1\n").unwrap();
        std::fs::write(folder.join(".gitignore"), ".env\n").unwrap();
        let read = |name: &str| std::fs::read_to_string(folder.join(name)).ok();

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let token = "e".repeat(64);
        let auth =
            AuthState::load_or_generate(None, Some(token.clone()), "127.0.0.1".into()).unwrap();
        let state = AppState::new(
            DbHandle::open_in_memory().unwrap(),
            PtyManager::new(),
            auth,
            tmp.path().join("data"),
            prefix.clone(),
            tmp.path().join("web"),
            *b"com.prb.cc",
            url.clone(),
            None,
            3,
        );
        let project = Project {
            id: "p".into(),
            name: "p".into(),
            root_path: folder.to_string_lossy().into(),
            is_git: false,
            default_branch: "main".into(),
            created_at: Utc::now(),
        };
        state.db.insert_project(project).await.unwrap();
        let worktree = Worktree {
            id: "w".into(),
            project_id: "p".into(),
            name: "main".into(),
            path: folder.to_string_lossy().into(),
            branch: "main".into(),
            is_main: true,
            created_at: Utc::now(),
        };
        state.db.insert_worktree(worktree).await.unwrap();
        let session = Session {
            id: "s".into(),
            project_id: "p".into(),
            worktree_id: "w".into(),
            parent_session_id: None,
            handoff_from_session_id: None,
            title: "s".into(),
            agent_kind: AgentKind::ClaudeBridge,
            provider: String::new(),
            model: String::new(),
            command: Some("native_glibc".into()),
            status: SessionStatus::Idle,
            unread: false,
            auto_approve: false,
            pty_id: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        };
        state.db.insert_session(session.clone()).await.unwrap();
        let router = build_router(state.clone());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let http = reqwest::Client::new();
        let call = |post: bool, path: String, token: String| {
            let url = format!("{url}/api/sessions/s/undo/{path}");
            let request = if post { http.post(url) } else { http.get(url) };
            async move {
                let response = request.bearer_auth(token).send().await.unwrap();
                (response.status().as_u16(), response.json::<Value>().await.unwrap())
            }
        };

        turn(&state, "just talk").await;
        let quiet = state.db.list_events("s".into(), 50).await.unwrap();
        assert!(!quiet.iter().any(|e| matches!(e.payload, CanonicalEventKind::FilesChanged { .. })));

        turn(&state, "edit").await;
        let edited = last_event(&state).await;
        let CanonicalEventKind::FilesChanged { files, file_count: 2, restored: false, .. } =
            &edited.payload
        else {
            panic!("{edited:?}");
        };
        assert_eq!((files[0].path.as_str(), files[0].status.as_str()), ("a.txt", "modified"));
        assert_eq!((files[1].path.as_str(), files[1].status.as_str()), ("new/b.txt", "added"));

        let (status, body) = call(false, edited.id.clone(), token.clone()).await;
        assert_eq!((status, body["files"].as_array().unwrap().len()), (200, 2));
        let (_, body) = call(false, format!("{}/diff?path=a.txt", edited.id), token.clone()).await;
        assert!(body["diff"].as_str().unwrap().ends_with("-1\n+2\n"), "{body}");
        let agent = state.auth.agent_token("s");
        for post in [false, true] {
            assert_eq!(call(post, edited.id.clone(), agent.clone()).await.0, 403);
        }
        assert_eq!(call(true, "unknown".into(), token.clone()).await.0, 400);

        turn(&state, "elsewhere").await;
        let CanonicalEventKind::ChangedOutside { folders } = last_event(&state).await.payload
        else {
            panic!("nothing recorded outside the project");
        };
        assert_eq!((folders.len(), folders[0].files.join(" ")), (1, "note.txt".into()));

        // Not while an agent is at work in the folder.
        orchestrator::start_turn(state.clone(), "s".into(), "wait".into(), true).await.unwrap();
        let (status, body) = call(true, edited.id.clone(), token.clone()).await;
        assert_eq!(status, 400);
        assert!(body["error"].as_str().unwrap().contains("still working"), "{body}");
        state.cancel_session("s");
        while state.runs.is_active("s") {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }

        let (status, body) = call(true, edited.id.clone(), token.clone()).await;
        assert_eq!((status, body["file_count"].as_u64()), (200, Some(2)), "{body}");
        assert_eq!(read("a.txt").as_deref(), Some("1\n"));
        assert_eq!(read(".env").as_deref(), Some("2\n"), "ignored files are not part of it");
        assert!(!folder.join("new").exists());
        let undone = last_event(&state).await;
        assert!(matches!(undone.payload, CanonicalEventKind::FilesChanged { restored: true, .. }));

        // The agent hears about it until it has answered.
        let sent = || std::fs::read_to_string(prefix.join("home/prompt")).unwrap();
        orchestrator::start_turn(state.clone(), "s".into(), "wait".into(), true).await.unwrap();
        state.cancel_session("s");
        turn(&state, "go on").await;
        assert!(sent().contains("earlier version: a.txt, new/b.txt. Read"), "{}", sent());
        turn(&state, "and on").await;
        assert!(!sent().contains("Prabu Code"), "{}", sent());

        // Undoing can be undone.
        assert_eq!(call(true, undone.id, token.clone()).await.0, 200);
        assert_eq!(read("a.txt").as_deref(), Some("2\n"));
        assert_eq!(read("new/b.txt").as_deref(), Some("new\n"));

        // A turn that the end of the app cut off.
        before_turn(&state, &session).await;
        std::fs::write(folder.join("a.txt"), "half\n").unwrap();
        state.db.update_session_status("s".into(), SessionStatus::Working, None).await.unwrap();
        orchestrator::close_interrupted_turns(&state).await.unwrap();
        let events = state.db.list_events("s".into(), 2).await.unwrap();
        assert!(matches!(events[0].payload, CanonicalEventKind::FilesChanged { file_count: 1, .. }));
        assert!(matches!(events[1].payload, CanonicalEventKind::SystemNotice { .. }));

        let stores = tmp.path().join("data/checkpoints");
        std::fs::create_dir(stores.join("gone")).unwrap();
        clean_up(&state).await;
        assert!(!stores.join("gone").exists());
        assert!(stores.join("w/cleaned-up").exists());
        assert_eq!(call(true, edited.id, token).await.0, 200);
        assert_eq!(read("a.txt").as_deref(), Some("1\n"));
    }
}
