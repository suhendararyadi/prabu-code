//! What runs in the app right now: agents, terminals, and the servers they left behind.

use anyhow::{anyhow, bail, Result};
use prabu_core::processes::{self, Process};
use prabu_core::Session;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

use crate::outside;
use crate::state::AppState;

const GRACE: Duration = Duration::from_secs(3);

#[derive(Debug, Serialize)]
pub struct Running {
    /// With `started`, names the program even after its pid was given to another one.
    pub pid: i32,
    pub started: u64,
    pub kind: &'static str, // "agent" | "terminal" | "program"
    pub name: String,
    pub folder: Option<String>,
    /// The chat it belongs to or was started from.
    pub session_id: Option<String>,
    pub session_title: Option<String>,
    /// An agent that is busy with a message, not one that waits for the next.
    pub working: bool,
    pub memory: u64,
    pub seconds: u64,
    pub ports: Vec<u16>,
}

/// A program with everything it started. The first process is the one to name it by.
struct Program {
    processes: Vec<Process>,
    /// Started by the daemon itself, so an agent, a terminal or a helper.
    own: bool,
}

pub async fn list(state: &AppState) -> Result<Vec<Running>> {
    let sessions: HashMap<String, Session> =
        state.db.list_sessions(None).await?.into_iter().map(|s| (s.id.clone(), s)).collect();
    let state = state.clone();
    Ok(tokio::task::spawn_blocking(move || {
        programs().iter().filter_map(|program| describe(&state, &sessions, program)).collect()
    })
    .await?)
}

/// The name of a program that the agent of `session_id` may stop. Agents, terminals and the
/// programs of other projects are left to the user.
pub async fn name_for_agent(
    state: &AppState,
    session_id: &str,
    pid: i32,
    started: u64,
) -> Result<String> {
    let program = list(state).await?.into_iter().find(|p| (p.pid, p.started) == (pid, started));
    let program = program.ok_or_else(|| anyhow!("It is not running any more."))?;
    let caller = state.db.get_session(session_id.to_string()).await?;
    let caller = caller.ok_or_else(|| anyhow!("session {session_id} not found"))?;
    let origin = match &program.session_id {
        Some(id) => state.db.get_session(id.clone()).await?.map(|s| s.project_id),
        None => None,
    };
    let in_project = match origin {
        Some(project) => project == caller.project_id,
        None => {
            let worktrees = state.db.list_worktrees(Some(caller.project_id)).await?;
            let folder = program.folder.as_deref().map(Path::new);
            folder.is_some_and(|folder| {
                let ids: Vec<_> = folder.ancestors().filter_map(outside::identity).collect();
                worktrees
                    .iter()
                    .any(|w| outside::identity(Path::new(&w.path)).is_some_and(|id| ids.contains(&id)))
            })
        }
    };
    if program.kind != "program" || !in_project {
        bail!("Only the user can stop this one, in Settings, Running.");
    }
    Ok(program.name)
}

/// Ends a program from the list, with everything it started.
pub async fn stop(state: &AppState, pid: i32, started: u64) -> Result<()> {
    let program = tokio::task::spawn_blocking(programs)
        .await?
        .into_iter()
        .find(|p| (p.processes[0].pid, p.processes[0].started) == (pid, started))
        .ok_or_else(|| anyhow!("It is not running any more."))?;
    let terminal = state.pty.list().into_iter().find(|pty| pty.pid as i32 == pid);
    if program.own && terminal.is_none() {
        if let Some(session) = program.processes[0].variable("PRABU_SESSION_ID") {
            state.cancel_session(&session);
        }
    }
    tokio::task::spawn_blocking(move || processes::stop(&program.processes, GRACE)).await?;
    if let Some(terminal) = terminal {
        let _ = state.pty.kill(&terminal.id);
    }
    Ok(())
}

/// The ports that programs accept connections on, with the command behind each.
pub fn servers() -> Vec<(u16, String)> {
    programs()
        .iter()
        .flat_map(|program| &program.processes)
        .flat_map(|process| process.ports().into_iter().map(|port| (port, process.command.join(" "))))
        .collect()
}

fn programs() -> Vec<Program> {
    group(processes::list(), std::process::id() as i32)
        .into_iter()
        // Elsewhere than on Android, the user also has programs that are not the app's.
        .filter(|program| {
            program.own
                || cfg!(target_os = "android")
                || program.processes[0].variable("PRABU_SESSION_ID").is_some()
        })
        .collect()
}

fn group(all: Vec<Process>, daemon: i32) -> Vec<Program> {
    let by_pid: HashMap<i32, &Process> = all.iter().map(|p| (p.pid, p)).collect();
    // The app started the daemon and is not one of the programs.
    let mut app = HashSet::from([daemon]);
    let mut parent = by_pid.get(&daemon).map(|p| p.parent);
    while let Some(pid) = parent.filter(|pid| app.insert(*pid)) {
        parent = by_pid.get(&pid).map(|p| p.parent);
    }

    let mut programs: BTreeMap<i32, Program> = BTreeMap::new();
    for process in all.iter().filter(|p| !app.contains(&p.pid)) {
        let mut top = process;
        while let Some(parent) = by_pid.get(&top.parent).filter(|p| !app.contains(&p.pid)) {
            top = parent;
        }
        let own = top.parent == daemon;
        // Commands of a terminal whose shell has ended still have its number in common.
        let id = if own || top.session == 0 { top.pid } else { top.session };
        let program =
            programs.entry(id).or_insert_with(|| Program { processes: Vec::new(), own: false });
        program.own |= own;
        program.processes.push(process.clone());
    }
    for (id, program) in &mut programs {
        program.processes.sort_by_key(|p| (p.pid != *id, p.started, p.pid));
    }
    programs.into_values().collect()
}

fn describe(
    state: &AppState,
    sessions: &HashMap<String, Session>,
    program: &Program,
) -> Option<Running> {
    let first = &program.processes[0];
    let terminal = state.pty.list().into_iter().find(|pty| pty.pid as i32 == first.pid);
    let session = first.variable("PRABU_SESSION_ID").and_then(|id| sessions.get(&id));
    let (kind, name) = match (&terminal, session) {
        // Started with a script, which says nothing to the user.
        (Some(terminal), Some(session)) if state.runs.tuis(&session.id).contains(&terminal.id) => {
            ("terminal", session.agent_kind.display_name().to_string())
        }
        (Some(terminal), _) => ("terminal", short_command(terminal.command.split(' '))),
        (None, Some(session)) if program.own => {
            ("agent", session.agent_kind.display_name().to_string())
        }
        _ => ("program", short_command(first.command.iter().map(String::as_str))),
    };
    let seconds = first.age().as_secs();
    // Git and the like, which the daemon calls all the time.
    if program.own && kind == "program" && seconds < 3 {
        return None;
    }
    let mut ports: Vec<u16> = program.processes.iter().flat_map(Process::ports).collect();
    ports.sort_unstable();
    ports.dedup();
    Some(Running {
        pid: first.pid,
        started: first.started,
        kind,
        name,
        folder: first.folder().map(|folder| folder.to_string_lossy().into_owned()),
        session_id: session.map(|s| s.id.clone()),
        session_title: session.map(|s| s.title.clone()),
        working: kind == "agent" && session.is_some_and(|s| state.runs.is_active(&s.id)),
        memory: program.processes.iter().map(Process::memory).sum(),
        seconds,
        ports,
    })
}

/// The command without the folder of the program and at a length that fits a line.
fn short_command<'a>(words: impl Iterator<Item = &'a str>) -> String {
    let mut words = words.map(str::trim);
    let program = words.next().unwrap_or_default();
    let program = program.rsplit('/').next().unwrap_or(program).trim_start_matches('-');
    let line = std::iter::once(program).chain(words).collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(80) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{build_router, orchestrator, AuthState};
    use chrono::Utc;
    use prabu_core::{AgentKind, DbHandle, Project, SessionStatus, Worktree};
    use prabu_pty::PtyManager;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn programs_are_told_apart() {
        let process = |pid, parent, session| Process {
            pid,
            parent,
            session,
            started: pid as u64,
            command: vec![pid.to_string()],
        };
        let all = vec![
            process(5, 1, 0),     // the app
            process(10, 5, 0),    // the daemon
            process(20, 10, 0),   // an agent
            process(21, 20, 0),   // its MCP server
            process(22, 20, 22),  // a command it runs, in a session of its own
            process(30, 10, 30),  // a terminal
            process(31, 30, 30),  // a server in it
            process(32, 1, 30),   // cut loose there
            process(41, 1, 40),   // a detached server whose shell has ended
            process(43, 41, 40),
            process(42, 1, 40),
            process(50, 1, 50),
        ];
        let found: Vec<(bool, Vec<i32>)> = group(all, 10)
            .iter()
            .map(|program| (program.own, program.processes.iter().map(|p| p.pid).collect()))
            .collect();
        let expected = [
            (true, vec![20, 21, 22]),
            (true, vec![30, 31, 32]),
            (false, vec![41, 42, 43]),
            (false, vec![50]),
        ];
        assert_eq!(found, expected);
    }

    const CLAUDE: &str = r#"#!/bin/sh
cat > /dev/null
echo '{"type":"system","subtype":"init","session_id":"sid","model":"claude-opus-5-6"}'
sleep 61 &
echo $! > "$HOME/command"
wait
"#;

    async fn until<T, F: std::future::Future<Output = Option<T>>>(check: impl Fn() -> F) -> T {
        for _ in 0..300 {
            if let Some(found) = check().await {
                return found;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("took too long");
    }

    #[tokio::test]
    async fn agents_and_terminals_stop_with_what_they_started() {
        let tmp = tempfile::tempdir().unwrap();
        let prefix = tmp.path().join("prefix");
        let folder = tmp.path().join("project");
        for dir in [&prefix.join("bin"), &prefix.join("home"), &folder] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let claude = prefix.join("bin/claude");
        std::fs::write(&claude, CLAUDE).unwrap();
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
        let token = "e".repeat(64);
        let auth =
            AuthState::load_or_generate(None, Some(token.clone()), "127.0.0.1".into()).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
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
        let now = Utc::now();
        let path = folder.to_string_lossy().into_owned();
        let project = Project {
            id: "p".into(),
            name: "p".into(),
            root_path: path.clone(),
            is_git: false,
            default_branch: "main".into(),
            created_at: now,
        };
        state.db.insert_project(project).await.unwrap();
        let worktree = Worktree {
            id: "w".into(),
            project_id: "p".into(),
            name: "main".into(),
            path,
            branch: "main".into(),
            is_main: true,
            created_at: now,
        };
        state.db.insert_worktree(worktree).await.unwrap();
        let session = Session {
            id: "running-test".into(),
            project_id: "p".into(),
            worktree_id: "w".into(),
            parent_session_id: None,
            handoff_from_session_id: None,
            title: "Fix the login".into(),
            agent_kind: AgentKind::ClaudeBridge,
            provider: String::new(),
            model: String::new(),
            command: Some("native_glibc".into()),
            status: SessionStatus::Idle,
            unread: false,
            auto_approve: false,
            pty_id: None,
            created_at: now,
            updated_at: now,
        };
        state.db.insert_session(session).await.unwrap();
        let router = build_router(state.clone());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

        // Other tests start programs of this process too.
        let find = |kind: &'static str| {
            let state = &state;
            move || async move {
                let all = list(state).await.unwrap();
                let ours = |r: &Running| r.session_id.as_deref() == Some("running-test");
                all.into_iter().find(|r| r.kind == kind && ours(r))
            }
        };
        let command = || async {
            let pid = std::fs::read_to_string(prefix.join("home/command")).ok()?;
            let pid: i32 = pid.trim().parse().ok()?;
            processes::list().into_iter().find(|p| p.pid == pid)
        };
        let gone = |pid: i32| move || async move {
            (!processes::list().iter().any(|p| p.pid == pid)).then_some(())
        };
        let start = || orchestrator::start_turn(state.clone(), "running-test".into(), "x".into(), true);

        // The Stop button of the chat.
        start().await.unwrap();
        let running = until(command).await;
        let agent = until(find("agent")).await;
        assert_eq!((agent.name.as_str(), agent.working), ("Claude Code", true));
        assert_eq!(agent.session_title.as_deref(), Some("Fix the login"));
        assert!(agent.memory > 0 && agent.folder.unwrap().ends_with("/project"));
        state.cancel_session("running-test");
        until(gone(running.pid)).await;
        until(|| async { (!state.runs.is_active("running-test")).then_some(()) }).await;
        std::fs::remove_file(prefix.join("home/command")).unwrap();

        // The same from the list. Agents may not stop each other.
        let http = reqwest::Client::new();
        let call = |path: String, started: u64, token: &str| {
            let request = http.post(format!("{url}/api/running/{path}/stop")).bearer_auth(token);
            let request = request.json(&serde_json::json!({ "started": started }));
            async move { request.send().await.unwrap().status().as_u16() }
        };
        start().await.unwrap();
        let running = until(command).await;
        let agent = until(find("agent")).await;
        let pid = agent.pid.to_string();
        let agent_token = state.auth.agent_token("running-test");
        assert_eq!(call(pid.clone(), agent.started, &agent_token).await, 403);
        assert_eq!(call(pid.clone(), agent.started + 1, &token).await, 404);
        assert_eq!(call(pid, agent.started, &token).await, 200);
        until(gone(running.pid)).await;
        until(|| async { (!state.runs.is_active("running-test")).then_some(()) }).await;

        // A server that was cut loose from its chat may be stopped by an agent of the project.
        let script = "setsid sleep 63 >/dev/null 2>&1 &";
        std::process::Command::new("sh")
            .args(["-c", script])
            .env("PRABU_SESSION_ID", "running-test")
            .current_dir(&folder)
            .output()
            .unwrap();
        // For a moment it is still `setsid`, which becomes the server.
        let server = until(|| async { find("program")().await.filter(|p| p.name == "sleep 63") }).await;
        let request = http.get(format!("{url}/api/running")).bearer_auth(&agent_token);
        assert_eq!(request.send().await.unwrap().status().as_u16(), 200);
        assert_eq!(call(server.pid.to_string(), server.started, &agent_token).await, 200);
        until(gone(server.pid)).await;
        let session = state.db.get_session("running-test".into()).await.unwrap().unwrap();
        assert_eq!(session.status, SessionStatus::Idle);

        let env = [("PRABU_SESSION_ID".to_string(), "running-test".to_string())];
        let args = ["-c".to_string(), "sleep 62 & wait".to_string()];
        let pty = state.pty.spawn("t".into(), "sh", &args, &folder, &env, 24, 80).unwrap();
        let terminal = until(find("terminal")).await;
        assert_eq!((terminal.pid, terminal.name.as_str()), (pty.pid as i32, "sh -c sleep 62 & wait"));
        stop(&state, terminal.pid, terminal.started).await.unwrap();
        assert!(find("terminal")().await.is_none() && state.pty.list().is_empty());
    }

    #[test]
    fn commands_are_short() {
        assert_eq!(short_command(["/usr/bin/bash", "dev.sh"].into_iter()), "bash dev.sh");
        assert_eq!(short_command(["-bash"].into_iter()), "bash");
        assert_eq!(short_command(["é".repeat(90).as_str()].into_iter()).chars().count(), 81);
    }
}
