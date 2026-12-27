use anyhow::Result;
use prabu_box::{bootstrap_prefix, parse_target_pkg, DEFAULT_PRABU_PKG};
use prabu_core::{DbHandle, SessionStatus};
use prabu_daemon::{build_router, AppState, AuthState, WsBroadcast};
use prabu_pty::PtyManager;
use std::path::PathBuf;
use std::sync::Arc;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<()> {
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

    let db = DbHandle::open(&data_dir.join("prabu.db"))?;
    if let Ok(Some(saved_cap)) = db.get_setting("max_workers".into()).await {
        if let Ok(v) = saved_cap.parse::<usize>() {
            max_workers = v.clamp(1, 10);
        }
    }

    let env_token = std::env::var("PRABU_HOST_TOKEN").ok();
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
    if token_file.is_none() && std::env::var("PRABU_HOST_TOKEN").is_err() {
        tracing::info!("PRABU_HOST_TOKEN generated (ephemeral session)");
    }

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    let app = build_router(state);
    axum::serve(listener, app).await?;
    Ok(())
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
