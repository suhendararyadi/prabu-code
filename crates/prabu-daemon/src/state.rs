use crate::auth::AuthState;
use prabu_core::{ApprovalItem, CanonicalEvent, DbHandle, HandoffPacket, Session};
use prabu_pty::PtyManager;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::sync::{broadcast, oneshot, watch, RwLock};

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
    pub active_cancels: Arc<Mutex<HashMap<String, watch::Sender<bool>>>>,
    pub pending_approvals: Arc<Mutex<HashMap<String, oneshot::Sender<bool>>>>,
    pub max_workers: Arc<RwLock<usize>>,
    pub acp: prabu_agents::AcpManager,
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
            active_cancels: Arc::new(Mutex::new(HashMap::new())),
            pending_approvals: Arc::new(Mutex::new(HashMap::new())),
            max_workers: Arc::new(RwLock::new(max_workers.max(1))),
            acp: prabu_agents::AcpManager::new(),
            ota_last_check: Arc::new(RwLock::new(None)),
            ota_last_error: Arc::new(RwLock::new(None)),
            ota_downloaded_apk: Arc::new(RwLock::new(None)),
        }
    }

    pub fn emit(&self, msg: WsBroadcast) {
        let _ = self.event_tx.send(msg);
    }

    pub async fn secrets_snapshot(&self) -> HashMap<String, String> {
        self.secrets.read().await.clone()
    }

    pub async fn secrets_status(&self) -> Value {
        let guard = self.secrets.read().await;
        let mut map = serde_json::Map::new();
        for key in KNOWN_SECRET_KEYS {
            let val = guard.get(*key).map(String::as_str).unwrap_or("");
            let configured = !val.is_empty();
            let hint = if !configured {
                String::new()
            } else if val.len() <= 8 {
                "****".to_string()
            } else {
                format!("{}...{}", &val[..4], &val[val.len() - 4..])
            };
            map.insert(
                (*key).to_string(),
                json!({
                    "configured": configured,
                    "hint": hint
                }),
            );
        }
        Value::Object(map)
    }

    pub async fn child_env(&self, session_id: Option<&str>) -> Vec<(String, String)> {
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
        env.push(("PRABU_TOKEN".into(), self.auth.token.clone()));
        if let Some(sid) = session_id {
            env.push(("PRABU_SESSION_ID".into(), sid.to_string()));
        }
        for (k, v) in self.secrets.read().await.iter() {
            if !v.is_empty() {
                env.push((k.clone(), v.clone()));
            }
        }
        env
    }

    pub fn cancel_session(&self, session_id: &str) -> bool {
        if let Some(tx) = self.active_cancels.lock().unwrap().get(session_id) {
            let _ = tx.send(true);
            return true;
        }
        false
    }

    pub fn active_turn_count(&self) -> usize {
        self.active_cancels.lock().unwrap().len()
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
