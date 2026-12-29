use crate::auth::AuthState;
use prabu_core::{AgentKind, ApprovalItem, CanonicalEvent, DbHandle, HandoffPacket, Session};
use prabu_pty::PtyManager;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{broadcast, oneshot, watch, OwnedMutexGuard, RwLock};

pub const KNOWN_SECRET_KEYS: &[&str] = &[
    "ANTHROPIC_API_KEY",
    "GEMINI_API_KEY",
    "OPENAI_API_KEY",
    "OPENROUTER_API_KEY",
    "OLLAMA_HOST",
    "DEEPSEEK_API_KEY",
    "MOONSHOT_API_KEY",
    "DASHSCOPE_API_KEY",
    "MINIMAX_API_KEY",
    "ZHIPU_API_KEY",
    "KILOCODE_API_KEY",
];

/// Saved settings an engine gets in its environment. Engines tied to one provider get
/// only that provider's key. The others can use a model from any provider, so they get all.
pub fn engine_secret_keys(kind: &AgentKind) -> &'static [&'static str] {
    match kind {
        AgentKind::ClaudeBridge => &["ANTHROPIC_API_KEY"],
        AgentKind::AgyCli => &["GEMINI_API_KEY"],
        AgentKind::CodexCli => &["OPENAI_API_KEY"],
        AgentKind::KimiCli => &["MOONSHOT_API_KEY"],
        AgentKind::MiniMaxCli => &["MINIMAX_API_KEY"],
        AgentKind::DeepSeekCli => &["DEEPSEEK_API_KEY"],
        AgentKind::ZCodeCli => &["ZHIPU_API_KEY"],
        // The daemon calls the provider itself; the agent's shell commands need no key.
        AgentKind::DirectLlm => &[],
        AgentKind::OpenCodeAcp
        | AgentKind::KiloCli
        | AgentKind::QwenCli
        | AgentKind::OpenClawCli
        | AgentKind::HermesCli
        | AgentKind::GenericAcp
        | AgentKind::PtyTerminal => KNOWN_SECRET_KEYS,
    }
}

/// Engines a saved setting reaches: those that use it as it is, and those that only receive it,
/// because they need their own setup for it or may ignore it.
pub fn engines_for_key(key: &str) -> (Vec<&'static str>, Vec<&'static str>) {
    let mut use_it = Vec::new();
    let mut receive_it = Vec::new();
    for kind in [
        AgentKind::ClaudeBridge,
        AgentKind::CodexCli,
        AgentKind::AgyCli,
        AgentKind::DeepSeekCli,
        AgentKind::KimiCli,
        AgentKind::QwenCli,
        AgentKind::MiniMaxCli,
        AgentKind::ZCodeCli,
        AgentKind::KiloCli,
        AgentKind::OpenCodeAcp,
        AgentKind::DirectLlm,
        AgentKind::OpenClawCli,
        AgentKind::HermesCli,
    ] {
        let uses = match kind {
            AgentKind::DirectLlm => matches!(
                key,
                "ANTHROPIC_API_KEY"
                    | "GEMINI_API_KEY"
                    | "OPENAI_API_KEY"
                    | "OPENROUTER_API_KEY"
                    | "OLLAMA_HOST"
            ),
            // Checked with OpenCode 2.6.7: these two add no models to its list.
            AgentKind::OpenCodeAcp => !matches!(key, "OLLAMA_HOST" | "KILOCODE_API_KEY"),
            AgentKind::KiloCli => key == "KILOCODE_API_KEY",
            AgentKind::QwenCli => key == "DASHSCOPE_API_KEY",
            AgentKind::OpenClawCli | AgentKind::HermesCli => false,
            _ => engine_secret_keys(&kind).contains(&key),
        };
        if uses {
            use_it.push(kind.as_str());
        } else if engine_secret_keys(&kind).contains(&key) {
            receive_it.push(kind.as_str());
        }
    }
    (use_it, receive_it)
}

/// Keys for a terminal running `command`: an engine's own keys, or all for a plain shell.
pub fn terminal_secret_keys(command: &str) -> &'static [&'static str] {
    let program = command.split_whitespace().next().unwrap_or_default();
    let kind = match program.rsplit('/').next().unwrap_or_default() {
        "claude" => AgentKind::ClaudeBridge,
        "agy" => AgentKind::AgyCli,
        "codex" => AgentKind::CodexCli,
        "kimi" => AgentKind::KimiCli,
        "mcode" => AgentKind::MiniMaxCli,
        "dsh" => AgentKind::DeepSeekCli,
        "zcode" => AgentKind::ZCodeCli,
        _ => AgentKind::PtyTerminal,
    };
    engine_secret_keys(&kind)
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WsBroadcast {
    SessionUpdated {
        session: Session,
    },
    EventAppended {
        event: CanonicalEvent,
    },
    ApprovalCreated {
        approval: ApprovalItem,
    },
    ApprovalResolved {
        approval: ApprovalItem,
    },
    HandoffCreated {
        handoff: HandoffPacket,
    },
    BoardUpdated {
        project_id: String,
        doc: String,
    },
    PkgLog {
        job_id: String,
        line: String,
        done: bool,
        error: Option<String>,
    },
    OpenExternalUrl {
        url: String,
    },
    StreamDelta {
        session_id: String,
        kind: String,
        delta: String,
    },
    OtaProgress {
        target: String,
        stage: String,
        percent: u8,
        message: String,
    },
}

struct ActiveTurn {
    id: u64,
    cancel: watch::Sender<bool>,
}

/// Keeps at most one agent process driving each session, whether it was started
/// by a chat turn or by a terminal that resumes the same conversation.
#[derive(Clone, Default)]
pub struct SessionRuns {
    next_id: Arc<AtomicU64>,
    turns: Arc<Mutex<HashMap<String, ActiveTurn>>>,
    locks: Arc<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>>,
    tuis: Arc<Mutex<HashMap<String, Vec<String>>>>,
    /// Held while terminal transcripts are copied, so that no line is copied twice.
    pub transcript_lock: Arc<tokio::sync::Mutex<()>>,
}

impl SessionRuns {
    /// Cancels the session's current turn, if any, and registers a new one.
    pub fn begin_turn(&self, session_id: &str) -> (u64, watch::Receiver<bool>) {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (cancel, cancel_rx) = watch::channel(false);
        let previous = self
            .turns
            .lock()
            .unwrap()
            .insert(session_id.to_string(), ActiveTurn { id, cancel });
        if let Some(previous) = previous {
            let _ = previous.cancel.send(true);
        }
        (id, cancel_rx)
    }

    /// Unregisters a finished turn. Returns `false` when a newer turn has already
    /// replaced it, in which case the newer turn owns the session status.
    pub fn finish_turn(&self, session_id: &str, turn_id: u64) -> bool {
        let mut turns = self.turns.lock().unwrap();
        if turns.get(session_id).is_some_and(|t| t.id == turn_id) {
            turns.remove(session_id);
            return true;
        }
        false
    }

    pub fn cancel(&self, session_id: &str) -> bool {
        match self.turns.lock().unwrap().get(session_id) {
            Some(turn) => {
                let _ = turn.cancel.send(true);
                true
            }
            None => false,
        }
    }

    pub fn is_active(&self, session_id: &str) -> bool {
        self.turns.lock().unwrap().contains_key(session_id)
    }

    pub fn active_count(&self) -> usize {
        self.turns.lock().unwrap().len()
    }

    /// Lock for opening the session's agent in a terminal, or `None` while chat is using it.
    /// A finished turn is reported just before its lock is released, so wait that out.
    pub async fn lock_for_terminal(&self, session_id: &str) -> Option<OwnedMutexGuard<()>> {
        if self.is_active(session_id) {
            return None;
        }
        tokio::time::timeout(Duration::from_secs(2), self.lock_for(session_id).lock_owned())
            .await
            .ok()
    }

    /// Lock held for as long as an agent process may be running for the session.
    pub fn lock_for(&self, session_id: &str) -> Arc<tokio::sync::Mutex<()>> {
        self.locks
            .lock()
            .unwrap()
            .entry(session_id.to_string())
            .or_default()
            .clone()
    }

    pub fn register_tui(&self, session_id: &str, pty_id: &str) {
        self.tuis
            .lock()
            .unwrap()
            .entry(session_id.to_string())
            .or_default()
            .push(pty_id.to_string());
    }

    pub fn tuis(&self, session_id: &str) -> Vec<String> {
        self.tuis.lock().unwrap().get(session_id).cloned().unwrap_or_default()
    }

    pub fn take_tuis(&self, session_id: &str) -> Vec<String> {
        self.tuis.lock().unwrap().remove(session_id).unwrap_or_default()
    }
}

#[derive(Clone)]
pub struct AppState {
    pub db: DbHandle,
    pub pty: PtyManager,
    pub auth: AuthState,
    pub data_dir: PathBuf,
    pub prefix_dir: PathBuf,
    pub web_dir: PathBuf,
    pub target_pkg: [u8; 10],
    pub daemon_url: String,
    pub prabu_ctl_path: Option<PathBuf>,
    pub event_tx: broadcast::Sender<WsBroadcast>,
    pub secrets: Arc<RwLock<HashMap<String, String>>>,
    pub previews: crate::preview::PreviewProxies,
    pub runs: SessionRuns,
    /// Held while a project folder is copied or put back, by worktree id.
    folder_locks: Arc<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>>,
    /// Installs and removals that are running.
    pub package_jobs: Arc<AtomicUsize>,
    pub pending_approvals: Arc<Mutex<HashMap<String, oneshot::Sender<bool>>>>,
    pub max_workers: Arc<RwLock<usize>>,
    pub acp: prabu_agents::AcpManager,
    /// Public key of the installed APK, which web updates must be signed with.
    pub update_key: Option<String>,
    pub ota_last_check: Arc<RwLock<Option<crate::ota::OtaCheckResult>>>,
    pub ota_last_error: Arc<RwLock<Option<String>>>,
    pub ota_downloaded_apk: Arc<RwLock<Option<crate::ota::DownloadedApkInfo>>>,
}

impl AppState {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        db: DbHandle,
        pty: PtyManager,
        auth: AuthState,
        data_dir: PathBuf,
        prefix_dir: PathBuf,
        web_dir: PathBuf,
        target_pkg: [u8; 10],
        daemon_url: String,
        prabu_ctl_path: Option<PathBuf>,
        max_workers: usize,
    ) -> Self {
        let mut initial_secrets = HashMap::new();
        for key in KNOWN_SECRET_KEYS {
            if let Ok(v) = std::env::var(key) {
                if !v.trim().is_empty() {
                    initial_secrets.insert((*key).to_string(), v.trim().to_string());
                }
            }
        }
        let (event_tx, _) = broadcast::channel(1024);
        Self {
            db,
            pty,
            auth,
            data_dir,
            prefix_dir,
            web_dir,
            target_pkg,
            daemon_url,
            prabu_ctl_path,
            event_tx,
            secrets: Arc::new(RwLock::new(initial_secrets)),
            previews: Default::default(),
            runs: SessionRuns::default(),
            folder_locks: Default::default(),
            package_jobs: Default::default(),
            pending_approvals: Arc::new(Mutex::new(HashMap::new())),
            max_workers: Arc::new(RwLock::new(max_workers.max(1))),
            acp: prabu_agents::AcpManager::new(),
            update_key: std::env::var("PRABU_UPDATE_KEY").ok().filter(|key| !key.is_empty()),
            ota_last_check: Arc::new(RwLock::new(None)),
            ota_last_error: Arc::new(RwLock::new(None)),
            ota_downloaded_apk: Arc::new(RwLock::new(None)),
        }
    }

    pub fn emit(&self, msg: WsBroadcast) {
        let _ = self.event_tx.send(msg);
    }

    pub fn folder_lock(&self, worktree_id: &str) -> Arc<tokio::sync::Mutex<()>> {
        self.folder_locks.lock().unwrap().entry(worktree_id.to_string()).or_default().clone()
    }

    pub async fn secrets_snapshot(&self) -> HashMap<String, String> {
        self.secrets.read().await.clone()
    }

    /// Saved settings for a turn: all of them when the daemon calls the provider itself,
    /// otherwise only what the engine's process may see.
    pub async fn secrets_for_turn(&self, kind: &AgentKind) -> HashMap<String, String> {
        let mut secrets = self.secrets_snapshot().await;
        if *kind != AgentKind::DirectLlm {
            let keys = engine_secret_keys(kind);
            secrets.retain(|k, _| keys.contains(&k.as_str()));
        }
        secrets
    }

    pub async fn secrets_status(&self) -> Value {
        let guard = self.secrets.read().await;
        let mut map = serde_json::Map::new();
        for key in KNOWN_SECRET_KEYS {
            let val = guard.get(*key).map(String::as_str).unwrap_or("");
            let configured = !val.is_empty();
            let chars: Vec<char> = val.chars().collect();
            let hint = if !configured {
                String::new()
            } else if *key == "OLLAMA_HOST" {
                val.to_string()
            } else if chars.len() <= 8 {
                "****".to_string()
            } else {
                let end = &chars[chars.len() - 4..];
                format!("{}...{}", String::from_iter(&chars[..4]), String::from_iter(end))
            };
            let (used_by, also_sent_to) = engines_for_key(key);
            map.insert(
                (*key).to_string(),
                json!({
                    "configured": configured,
                    "hint": hint,
                    "used_by": used_by,
                    "also_sent_to": also_sent_to,
                }),
            );
        }
        Value::Object(map)
    }

    /// Environment for a child process, with only the saved settings named in `secret_keys`.
    pub async fn child_env(
        &self,
        session_id: Option<&str>,
        secret_keys: &[&str],
    ) -> Vec<(String, String)> {
        let mut env = Vec::new();
        let bin_dir = self.prefix_dir.join("bin");
        let home_dir = self.prefix_dir.join("home");
        let home_str = if home_dir.exists() {
            home_dir.to_string_lossy().to_string()
        } else {
            std::env::var("HOME").unwrap_or_else(|_| self.data_dir.to_string_lossy().to_string())
        };
        let home_path = PathBuf::from(&home_str);
        let local_bin = home_path.join(".local/bin");

        let existing_path = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_string());
        let new_path = if bin_dir.exists() {
            format!("{}:{}:{existing_path}", bin_dir.display(), local_bin.display())
        } else {
            format!("{}:{existing_path}", local_bin.display())
        };
        env.push(("PATH".into(), new_path));
        env.push(("PREFIX".into(), self.prefix_dir.to_string_lossy().to_string()));
        let tmp_str = self.prefix_dir.join("tmp").to_string_lossy().to_string();
        env.push(("TMPDIR".into(), tmp_str.clone()));
        env.push(("CLAUDE_CODE_TMPDIR".into(), tmp_str.clone()));

        env.push(("HOME".into(), home_str));
        env.push((
            "XDG_CONFIG_HOME".into(),
            home_path.join(".config").to_string_lossy().to_string(),
        ));
        env.push((
            "XDG_DATA_HOME".into(),
            home_path.join(".local/share").to_string_lossy().to_string(),
        ));
        env.push((
            "XDG_CACHE_HOME".into(),
            home_path.join(".cache").to_string_lossy().to_string(),
        ));

        if let Some(shell) = prabu_box::agent_shell(&self.prefix_dir) {
            env.push(("SHELL".into(), shell.to_string_lossy().to_string()));
        }

        let lib_dir = self.prefix_dir.join("lib");
        if lib_dir.exists() {
            let ld_val = match std::env::var("LD_LIBRARY_PATH") {
                Ok(existing) if !existing.trim().is_empty() => {
                    format!("{}:{existing}", lib_dir.display())
                }
                _ => lib_dir.to_string_lossy().to_string(),
            };
            env.push(("LD_LIBRARY_PATH".into(), ld_val));
        }

        let cert_file = self.prefix_dir.join("etc/tls/cert.pem");
        if cert_file.exists() {
            let cert_str = cert_file.to_string_lossy().to_string();
            env.push(("SSL_CERT_FILE".into(), cert_str.clone()));
            env.push(("NODE_EXTRA_CA_CERTS".into(), cert_str));
        }

        let open_url_bin = self.prefix_dir.join("bin/prabu-open-url");
        let xdg_open = self.prefix_dir.join("bin/xdg-open");
        if open_url_bin.exists() {
            env.push(("BROWSER".into(), open_url_bin.to_string_lossy().to_string()));
        } else if xdg_open.exists() {
            env.push(("BROWSER".into(), xdg_open.to_string_lossy().to_string()));
        }

        env.push(("PRABU_DAEMON_URL".into(), self.daemon_url.clone()));
        env.push((
            "PRABU_TOKEN".into(),
            self.auth.agent_token(session_id.unwrap_or_default()),
        ));
        if let Some(sid) = session_id {
            env.push(("PRABU_SESSION_ID".into(), sid.to_string()));
        }
        for (k, v) in self.secrets.read().await.iter() {
            if !v.is_empty() && secret_keys.contains(&k.as_str()) {
                env.push((k.clone(), v.clone()));
            }
        }
        env
    }

    pub fn cancel_session(&self, session_id: &str) -> bool {
        self.runs.cancel(session_id)
    }

    /// Stops agent terminals that resumed this session's conversation. Plain shells
    /// and dev servers opened from the session are left alone.
    pub fn has_open_tui(&self, session_id: &str) -> bool {
        let is_open = |id: &String| self.pty.info(id).is_ok_and(|info| info.alive);
        self.runs.tuis(session_id).iter().any(is_open)
    }

    pub fn close_agent_tuis(&self, session_id: &str) -> usize {
        self.runs
            .take_tuis(session_id)
            .iter()
            .filter(|id| {
                let alive = self.pty.info(id).is_ok_and(|info| info.alive);
                self.pty.kill(id).is_ok() && alive
            })
            .count()
    }

    pub fn active_turn_count(&self) -> usize {
        self.runs.active_count()
    }
}

pub const SETTING_PERMISSION_PROFILE: &str = "permission_profile";

pub fn normalize_permission_profile(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "ask" => "ask",
        "full_auto" | "full-auto" | "full" => "full_auto",
        _ => "workspace",
    }
}

pub fn default_claude_mode_for_profile(profile: &str, session_auto_approve: bool) -> &'static str {
    if session_auto_approve {
        return "bypassPermissions";
    }
    match normalize_permission_profile(profile) {
        "ask" => "default",
        "full_auto" => "bypassPermissions",
        _ => "acceptEdits",
    }
}

pub fn default_codex_sandbox_for_profile(
    profile: &str,
    session_auto_approve: bool,
) -> &'static str {
    if session_auto_approve {
        return "danger-full-access";
    }
    match normalize_permission_profile(profile) {
        "ask" => "read-only",
        "full_auto" => "danger-full-access",
        _ => "workspace-write",
    }
}
