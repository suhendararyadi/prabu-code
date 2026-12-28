use anyhow::Result;
use prabu_box::{
    bootstrap_prefix, parse_target_pkg, refresh_claude_native_wrapper, DEFAULT_PRABU_PKG,
};
use prabu_core::storage::back_up_daily;
use prabu_core::{DbHandle, SessionStatus};
use prabu_daemon::{blocked_calls, orchestrator, undo};
use prabu_daemon::state::KNOWN_SECRET_KEYS;
use prabu_daemon::{build_router, AppState, AuthState, WsBroadcast};
use prabu_pty::PtyManager;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tracing_subscriber::EnvFilter;

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.split_first() {
        Some((first, command)) if first == blocked_calls::ARGUMENT => blocked_calls::run(command),
        _ => serve(),
    }
}

#[tokio::main]
async fn serve() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let mut host = "127.0.0.1".to_string();
    let mut port: u16 = 45207;
    let mut data_dir = PathBuf::from("./prabu-data");
    let mut prefix_dir: Option<PathBuf> = None;
    let mut web_dir = PathBuf::from("./web/dist");
    let mut token_file: Option<PathBuf> = None;
    let mut pkg_id_str: Option<String> = std::env::var("PRABU_PKG_ID").ok();
    let mut max_workers: usize = 3;

    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--host" => {
                i += 1;
                if i < args.len() {
                    host = args[i].clone();
                }
            }
            "--port" => {
                i += 1;
                if i < args.len() {
                    port = args[i].parse().unwrap_or(45207);
                }
            }
            "--data-dir" => {
                i += 1;
                if i < args.len() {
                    data_dir = PathBuf::from(&args[i]);
                }
            }
            "--prefix-dir" => {
                i += 1;
                if i < args.len() {
                    prefix_dir = Some(PathBuf::from(&args[i]));
                }
            }
            "--web-dir" => {
                i += 1;
                if i < args.len() {
                    web_dir = PathBuf::from(&args[i]);
                }
            }
            "--token-file" => {
                i += 1;
                if i < args.len() {
                    token_file = Some(PathBuf::from(&args[i]));
                }
            }
            "--pkg-id" => {
                i += 1;
                if i < args.len() {
                    pkg_id_str = Some(args[i].clone());
                }
            }
            "--max-workers" => {
                i += 1;
                if i < args.len() {
                    max_workers = args[i].parse().unwrap_or(3);
                }
            }
            _ => {}
        }
        i += 1;
    }

    let target_pkg = pkg_id_str
        .as_deref()
        .and_then(|s| parse_target_pkg(s).ok())
        .unwrap_or(*DEFAULT_PRABU_PKG);

    std::fs::create_dir_all(&data_dir)?;
    let prefix_dir = prefix_dir
        .or_else(|| std::env::var("PREFIX").ok().map(PathBuf::from))
        .unwrap_or_else(|| data_dir.join("usr"));
    let _ = bootstrap_prefix(&prefix_dir, &target_pkg);
    if let Err(e) = refresh_claude_native_wrapper(&prefix_dir, &target_pkg) {
        tracing::warn!("could not refresh the Claude Code launcher: {e:#}");
    }

    let db = DbHandle::open(&data_dir.join("prabu.db"))?;
    if let Ok(Some(saved_cap)) = db.get_setting("max_workers".into()).await {
        if let Ok(v) = saved_cap.parse::<usize>() {
            max_workers = v.clamp(1, 10);
        }
    }

    let env_token = std::env::var("PRABU_HOST_TOKEN").ok();
    let has_env_token = env_token.is_some();
    // Child processes inherit the environment, and agents must not see the host token.
    std::env::remove_var("PRABU_HOST_TOKEN");
    remove_stale_mcp_configs(&prefix_dir.join("tmp"));
    let auth = AuthState::load_or_generate(token_file.as_deref(), env_token, host.clone())?;
    let daemon_url = format!("http://{host}:{port}");
    let prabu_ctl_path = find_prabu_ctl(&prefix_dir);

    let pty = PtyManager::new();
    let state = AppState::new(
        db.clone(),
        pty.clone(),
        auth,
        data_dir.clone(),
        prefix_dir.clone(),
        web_dir.clone(),
        target_pkg,
        daemon_url.clone(),
        prabu_ctl_path,
        max_workers,
    );
    // The state now holds the saved API keys. Drop them here so that engines, installers
    // and other child processes do not all inherit them.
    for key in KNOWN_SECRET_KEYS {
        std::env::remove_var(key);
    }

    match orchestrator::close_interrupted_turns(&state).await {
        Ok(0) => {}
        Ok(n) => tracing::info!("closed {n} turn(s) cut off by the last shutdown"),
        Err(e) => tracing::warn!("could not close interrupted turns: {e:#}"),
    }

    // Wire OSC 7501 status updates from PTY sessions back into SQLite + WebSocket feed.
    let state_for_pty = state.clone();
    let rt_handle = tokio::runtime::Handle::current();
    pty.set_status_callback(Arc::new(move |pty_id, status| {
        let st = state_for_pty.clone();
        rt_handle.spawn(async move {
            if let Ok(sessions) = st.db.list_sessions(None).await {
                if let Some(sess) = sessions.into_iter().find(|s| s.pty_id.as_deref() == Some(&pty_id)) {
                    let unread = matches!(status, SessionStatus::Blocked | SessionStatus::Done | SessionStatus::Error);
                    let _ = st.db.update_session_status(sess.id.clone(), status, Some(unread)).await;
                    if let Ok(Some(updated)) = st.db.get_session(sess.id).await {
                        st.emit(WsBroadcast::SessionUpdated { session: updated });
                    }
                }
            }
        });
    }));

    let addr = format!("{host}:{port}");
    tracing::info!("prabu-daemon listening on http://{addr} (data={}, web={})", data_dir.display(), web_dir.display());
    if token_file.is_none() && !has_env_token {
        tracing::info!("PRABU_HOST_TOKEN generated (ephemeral session)");
    }

    // Terminals closed with the previous daemon, for example by an app update.
    let state_for_terminals = state.clone();
    tokio::spawn(async move {
        for session in state_for_terminals.db.list_sessions(None).await.unwrap_or_default() {
            orchestrator::sync_terminal(&state_for_terminals, &session.id).await;
        }
    });

    let db_path = data_dir.join("prabu.db");
    let state_for_upkeep = state.clone();
    tokio::spawn(async move {
        // Opening the app comes first.
        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(60 * 60));
        loop {
            interval.tick().await;
            let path = db_path.clone();
            match tokio::task::spawn_blocking(move || back_up_daily(&path)).await {
                Ok(Ok(Some(file))) => tracing::info!("backed up the database to {}", file.display()),
                Ok(Ok(None)) => {}
                Ok(Err(e)) => tracing::error!("database backup failed: {e:#}"),
                Err(e) => tracing::error!("database backup stopped: {e}"),
            }
            undo::clean_up(&state_for_upkeep).await;
        }
    });

    // Periodically reap idle ACP stdio processes to prevent Android LMK pressure.
    let acp_reaper = state.acp.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(60));
        loop {
            interval.tick().await;
            let reaped = acp_reaper.reap_idle().await;
            if reaped > 0 {
                tracing::info!("reaped {reaped} idle ACP session process(es)");
            }
        }
    });

    // Optional structured IPC channel for PrabuService.java (smart WakeLock & native notifications).
    if std::env::var("PRABU_ANDROID_IPC").as_deref() == Ok("1") {
        let ipc_state = state.clone();
        tokio::spawn(async move {
            use std::io::Write;
            let mut rx = ipc_state.event_tx.subscribe();
            let mut tick = tokio::time::interval(std::time::Duration::from_secs(5));
            let emit_line = |val: serde_json::Value| {
                let mut out = std::io::stdout().lock();
                let _ = writeln!(out, "__PRABU_IPC__ {val}");
                let _ = out.flush();
            };

            let mut last_working: Option<(bool, usize, usize)> = None;
            let check_activity = |st: &AppState, last: &mut Option<(bool, usize, usize)>| {
                let active_workers = st.active_turn_count();
                let active_ptys = st.pty.active_count();
                // An install has to keep going while the screen is off, too.
                let installing = st.package_jobs.load(Ordering::Relaxed) > 0;
                let working = active_workers > 0 || active_ptys > 0 || installing;
                let cur = (working, active_workers, active_ptys);
                if *last != Some(cur) {
                    *last = Some(cur);
                    emit_line(serde_json::json!({
                        "type": "activity",
                        "working": working,
                        "active_workers": active_workers,
                        "active_ptys": active_ptys,
                    }));
                }
            };

            check_activity(&ipc_state, &mut last_working);
            loop {
                tokio::select! {
                    ev = rx.recv() => {
                        match ev {
                            Ok(WsBroadcast::ApprovalCreated { approval }) => {
                                emit_line(serde_json::json!({
                                    "type": "approval",
                                    "id": approval.id,
                                    "session_id": approval.session_id,
                                    "tool_name": approval.tool_name,
                                    "summary": approval.summary,
                                }));
                            }
                            Ok(WsBroadcast::ApprovalResolved { approval }) => {
                                emit_line(serde_json::json!({
                                    "type": "approval_resolved",
                                    "id": approval.id,
                                }));
                            }
                            Ok(WsBroadcast::SessionUpdated { session }) => {
                                check_activity(&ipc_state, &mut last_working);
                                if session.unread && matches!(
                                    session.status,
                                    SessionStatus::Done | SessionStatus::Error | SessionStatus::Blocked
                                ) {
                                    emit_line(serde_json::json!({
                                        "type": "session_attention",
                                        "session_id": session.id,
                                        "title": session.title,
                                        "status": session.status.as_str(),
                                    }));
                                }
                            }
                            Ok(_) => {}
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                                check_activity(&ipc_state, &mut last_working);
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                        }
                    }
                    _ = tick.tick() => {
                        check_activity(&ipc_state, &mut last_working);
                    }
                }
            }
        });
    }

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    let shutdown_state = state.clone();
    let app = build_router(state);
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    shutdown_state.pty.kill_all();
    shutdown_state.acp.close_all().await;
    Ok(())
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut sigterm = signal(SignalKind::terminate()).ok();
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = async {
                if let Some(ref mut s) = sigterm {
                    s.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

/// Agents killed together with the daemon leave their MCP config, and its token, behind.
fn remove_stale_mcp_configs(tmp_dir: &Path) {
    for entry in std::fs::read_dir(tmp_dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("prabu-mcp-") && name.ends_with(".json") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn find_prabu_ctl(prefix_dir: &std::path::Path) -> Option<PathBuf> {
    let candidates = [
        prefix_dir.join("bin/prabu-ctl"),
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("prabu-ctl")))
            .unwrap_or_default(),
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("libprabu_ctl.so")))
            .unwrap_or_default(),
    ];
    candidates
        .into_iter()
        .find(|p| !p.as_os_str().is_empty() && p.exists())
}
