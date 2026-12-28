//! Which model, effort and mode a session uses, and what else could be chosen.
//!
//! The choices come from the engines themselves. They are kept for a while so that the
//! picker opens at once.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{anyhow, Result};
use chrono::Utc;
use prabu_agents::acp::AcpConfigOption;
use prabu_agents::direct_models::list_direct_models;
use prabu_agents::options::{
    acp_option_id, is_valid_option_value, list_claude_models, list_codex_models, EngineOptions,
    OptionChoice, OptionList,
};
use prabu_agents::AgentTurnRequest;
use prabu_core::{AgentKind, Project, Session, SessionStatus, Worktree};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use uuid::Uuid;

use crate::orchestrator::{
    build_agent_request, is_native_claude_session, probe_acp_options, DaemonToolExecutor,
};
use crate::state::{
    default_claude_mode_for_profile, default_codex_sandbox_for_profile, engine_secret_keys,
    AppState, WsBroadcast, SETTING_PERMISSION_PROFILE,
};

const CATALOG_MAX_AGE_SECS: i64 = 10 * 60;
const SETTING_KEYS_CHANGED_AT: &str = "keys_changed_at";

const CLAUDE_MODES: &[(&str, &str, &str)] = &[
    ("default", "Careful", "Refuses edits and commands that need permission"),
    ("acceptEdits", "Accept edits", "Edits files without asking; risky commands are refused"),
    ("plan", "Plan", "Reads and plans, changes nothing"),
    ("auto", "Auto", "Runs tools on its own, with safety checks"),
    ("bypassPermissions", "Bypass", "Never asks and never checks"),
];
const CODEX_MODES: &[(&str, &str, &str)] = &[
    ("workspace-write", "Workspace", "Writes inside the project only"),
    ("read-only", "Read only", "Reads and plans, changes nothing"),
    ("danger-full-access", "Full access", "Any file and any command"),
];
const DIRECT_PROVIDERS: &[(&str, &str, &str)] = &[
    ("anthropic", "Anthropic", ""),
    ("gemini", "Google Gemini", ""),
    ("openai", "OpenAI", ""),
    ("openrouter", "OpenRouter", "Models from many providers"),
    ("ollama", "Ollama", "Models on your own server"),
    ("mock", "Mock", "Offline test engine"),
];

#[derive(Serialize, Deserialize)]
struct Catalog {
    fetched_at: i64,
    options: EngineOptions,
}

/// What was last chosen for an engine, used for its new chats.
#[derive(Default, Serialize, Deserialize)]
pub struct LastChoice {
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub effort: String,
}

/// These two run a different engine for every provider.
fn engine_key(kind: &AgentKind, provider: &str) -> String {
    match kind {
        AgentKind::DirectLlm | AgentKind::GenericAcp => format!("{}:{provider}", kind.as_str()),
        _ => kind.as_str().to_string(),
    }
}

async fn setting(state: &AppState, key: String) -> Option<String> {
    state.db.get_setting(key).await.ok().flatten().filter(|v| !v.trim().is_empty())
}

pub async fn saved_options(state: &AppState, session: &Session) -> BTreeMap<String, String> {
    let mut saved: BTreeMap<String, String> = setting(state, format!("options:{}", session.id))
        .await
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default();
    if session.agent_kind == AgentKind::CodexCli && !saved.contains_key("effort") {
        // Where versions before 1.4 kept it.
        if let Some(effort) = setting(state, format!("codex_effort:{}", session.id)).await {
            saved.insert("effort".into(), effort);
        }
    }
    saved
}

pub async fn save_option(state: &AppState, session: &Session, name: &str, value: &str) -> Result<()> {
    let mut saved = saved_options(state, session).await;
    // An empty value is kept: it means the default was chosen.
    saved.insert(name.into(), value.into());
    state
        .db
        .set_setting(format!("options:{}", session.id), serde_json::to_string(&saved)?)
        .await
}

pub async fn last_choice(state: &AppState, kind: &AgentKind, provider: &str) -> LastChoice {
    setting(state, format!("last_options:{}", engine_key(kind, provider)))
        .await
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default()
}

/// Modes are left out: they decide what an agent may do, so a new chat always starts from
/// the permission profile.
async fn remember_choice(
    state: &AppState,
    kind: &AgentKind,
    provider: &str,
    options: &EngineOptions,
) -> Result<()> {
    let current = |list: &Option<OptionList>| list.as_ref().map(|l| l.current.clone());
    let last = LastChoice {
        model: current(&options.model).unwrap_or_default(),
        effort: current(&options.effort).unwrap_or_default(),
    };
    let key = format!("last_options:{}", engine_key(kind, provider));
    state.db.set_setting(key, serde_json::to_string(&last)?).await
}

fn last_provider_key(kind: &AgentKind) -> String {
    format!("last_provider:{}", kind.as_str())
}

fn static_list(id: &str, name: &str, current: &str, items: &[(&str, &str, &str)]) -> OptionList {
    let choices = items.iter().map(|(v, n, d)| OptionChoice::new(v, n, d)).collect();
    OptionList::new(id, name, current, choices)
}

/// The mode of a Claude or Codex session, or of a new chat when there is no session.
pub async fn native_mode(state: &AppState, kind: &AgentKind, session: Option<&Session>) -> String {
    let key = if *kind == AgentKind::CodexCli { "codex_sandbox" } else { "claude_mode" };
    if let Some(session) = session {
        if let Some(mode) = setting(state, format!("{key}:{}", session.id)).await {
            return mode;
        }
    }
    let profile = setting(state, SETTING_PERMISSION_PROFILE.into()).await.unwrap_or_default();
    let auto_approve = session.is_some_and(|s| s.auto_approve);
    if *kind == AgentKind::CodexCli {
        default_codex_sandbox_for_profile(&profile, auto_approve).into()
    } else {
        default_claude_mode_for_profile(&profile, auto_approve).into()
    }
}

async fn store_catalog(
    state: &AppState,
    kind: &AgentKind,
    key: &str,
    mut options: EngineOptions,
) -> EngineOptions {
    if kind.is_acp() {
        let before = stored_catalog(state, key).await.map(|c| c.options).unwrap_or_default();
        keep_known_efforts(&mut options, &before);
    }
    let catalog = Catalog { fetched_at: Utc::now().timestamp(), options };
    if let Ok(json) = serde_json::to_string(&catalog) {
        let _ = state.db.set_setting(format!("engine_catalog:{key}"), json).await;
    }
    catalog.options
}

/// ACP agents report effort levels only for the model in use. Adds what they reported
/// earlier for the other ones.
fn keep_known_efforts(options: &mut EngineOptions, before: &EngineOptions) {
    let known = |model: &str| -> Vec<String> {
        let Some(models) = &before.model else {
            return vec![];
        };
        if models.current == model {
            let levels = before.effort.iter().flat_map(|e| &e.choices);
            return levels.map(|c| c.value.clone()).collect();
        }
        let choice = models.choices.iter().find(|c| c.value == model);
        choice.and_then(|c| c.efforts.clone()).unwrap_or_default()
    };
    if let Some(models) = &mut options.model {
        for choice in models.choices.iter_mut().filter(|c| c.value != models.current) {
            choice.efforts = Some(known(&choice.value));
        }
    }
}

async fn stored_catalog(state: &AppState, key: &str) -> Option<Catalog> {
    serde_json::from_str(&setting(state, format!("engine_catalog:{key}")).await?).ok()
}

/// A saved or removed API key can change the models an engine offers. Lists from before are
/// then only a fallback.
pub async fn keys_changed(state: &AppState) {
    let now = Utc::now().timestamp().to_string();
    let _ = state.db.set_setting(SETTING_KEYS_CHANGED_AT.into(), now).await;
}

/// What the engine offers, before anything is chosen.
async fn catalog(
    state: &AppState,
    kind: &AgentKind,
    provider: &str,
    folder: Option<PathBuf>,
    refresh: bool,
) -> EngineOptions {
    let key = engine_key(kind, provider);
    let stored = stored_catalog(state, &key).await;
    let keys_changed_at = setting(state, SETTING_KEYS_CHANGED_AT.into())
        .await
        .and_then(|at| at.parse().ok())
        .unwrap_or(0);
    let current = |c: &&Catalog| !refresh && c.fetched_at > keys_changed_at;
    if let Some(catalog) = stored.as_ref().filter(current) {
        // ACP agents report their list again in every session.
        let age = Utc::now().timestamp() - catalog.fetched_at;
        if kind.is_acp() || (0..CATALOG_MAX_AGE_SECS).contains(&age) {
            return catalog.options.clone();
        }
    }
    match fetch_catalog(state, kind, provider, folder).await {
        Ok(options) => store_catalog(state, kind, &key, options).await,
        // An older list is more useful than none, for example without a connection.
        Err(e) => with_notice(stored, &format!("{e:#}")),
    }
}

fn with_notice(stored: Option<Catalog>, notice: &str) -> EngineOptions {
    let options = stored.map(|c| c.options).unwrap_or_default();
    EngineOptions { notice: notice.into(), ..options }
}

async fn fetch_catalog(
    state: &AppState,
    kind: &AgentKind,
    provider: &str,
    folder: Option<PathBuf>,
) -> Result<EngineOptions> {
    let home = state.prefix_dir.join("home");
    let folder = folder.filter(|f| f.is_dir()).unwrap_or(home);
    let model = match kind {
        AgentKind::ClaudeBridge => {
            let env = state.child_env(None, engine_secret_keys(kind)).await;
            list_claude_models(&state.prefix_dir, &folder, &env).await?
        }
        AgentKind::CodexCli => {
            let env = state.child_env(None, engine_secret_keys(kind)).await;
            list_codex_models(&state.prefix_dir, &folder, &env).await?
        }
        kind if kind.is_acp() => return probe_new_acp_session(state, kind, provider, folder).await,
        AgentKind::DirectLlm => {
            list_direct_models(provider, &state.secrets_for_turn(kind).await).await?
        }
        AgentKind::ZCodeCli => {
            return Ok(EngineOptions {
                notice: "ZCode has no option for this. Choose its model in the Terminal tab.".into(),
                ..EngineOptions::default()
            })
        }
        _ => return Ok(EngineOptions::default()),
    };
    Ok(EngineOptions { model: Some(model), ..EngineOptions::default() })
}

/// Opens an agent only to read its options, for a new chat with an engine not used before.
async fn probe_new_acp_session(
    state: &AppState,
    kind: &AgentKind,
    provider: &str,
    folder: PathBuf,
) -> Result<EngineOptions> {
    let now = Utc::now();
    let path = folder.to_string_lossy().to_string();
    let session = Session {
        id: format!("options-{}", Uuid::new_v4()),
        project_id: String::new(),
        worktree_id: String::new(),
        parent_session_id: None,
        handoff_from_session_id: None,
        title: String::new(),
        agent_kind: kind.clone(),
        provider: provider.into(),
        model: String::new(),
        command: kind.default_command().map(String::from),
        status: SessionStatus::Idle,
        unread: false,
        auto_approve: false,
        pty_id: None,
        created_at: now,
        updated_at: now,
    };
    let project = Project {
        id: String::new(),
        name: String::new(),
        root_path: path.clone(),
        is_git: false,
        default_branch: String::new(),
        created_at: now,
    };
    let worktree = Worktree {
        id: String::new(),
        project_id: String::new(),
        name: String::new(),
        path,
        branch: String::new(),
        is_main: true,
        created_at: now,
    };
    let mut req =
        build_agent_request(state, &session, &worktree, &project, String::new(), vec![]).await;
    req.prabu_ctl_path = None;
    let (_cancel, cancel) = watch::channel(false);
    let executor = Arc::new(DaemonToolExecutor { state: state.clone() });
    let info = state.acp.ensure_connected(&req, executor, cancel).await;
    state.acp.close_session(&session.id).await;
    state.auth.revoke_agent_token(&session.id);
    Ok(EngineOptions::from_acp(&info?))
}

pub async fn for_new_chat(
    state: &AppState,
    kind: &AgentKind,
    provider: &str,
    folder: Option<PathBuf>,
    refresh: bool,
) -> EngineOptions {
    let provider = resolve_provider(state, kind, provider).await;
    let last = last_choice(state, kind, &provider).await;
    let mut options = catalog(state, kind, &provider, folder, refresh).await;
    select(&mut options, kind, &last.model, &last.effort);
    add_own_choices(state, &mut options, kind, &provider, None).await;
    options
}

pub async fn resolve_provider(state: &AppState, kind: &AgentKind, provider: &str) -> String {
    match provider.trim() {
        "" => setting(state, last_provider_key(kind))
            .await
            .unwrap_or_else(|| kind.default_provider().into()),
        provider => provider.into(),
    }
}

pub async fn choose_for_new_chats(
    state: &AppState,
    kind: &AgentKind,
    provider: &str,
    option: &str,
    value: &str,
) -> Result<EngineOptions> {
    let mut provider = resolve_provider(state, kind, provider).await;
    if option == "provider" {
        check_provider(kind, value)?;
        state.db.set_setting(last_provider_key(kind), value.into()).await?;
        provider = value.into();
    }
    let mut options = for_new_chat(state, kind, &provider, None, false).await;
    if option != "provider" {
        check_value(value)?;
        let last = last_choice(state, kind, &provider).await;
        match option {
            "model" => select(&mut options, kind, value, &last.effort),
            "effort" => select(&mut options, kind, &last.model, value),
            _ => return Err(anyhow!("`{option}` can only be set in a chat")),
        }
        remember_choice(state, kind, &provider, &options).await?;
    }
    Ok(options)
}

pub async fn for_session(state: &AppState, session: &Session, refresh: bool) -> EngineOptions {
    let kind = &session.agent_kind;
    let key = engine_key(kind, &session.provider);
    let mut options = if !kind.is_acp() {
        if *kind == AgentKind::ClaudeBridge && !is_native_claude_session(state, session).await {
            return EngineOptions::default();
        }
        catalog(state, kind, &session.provider, None, refresh).await
    } else if state.runs.is_active(&session.id) {
        // The agent only answers between turns.
        match stored_catalog(state, &key).await {
            Some(catalog) => catalog.options,
            None => with_notice(None, "The agent shows its options after this turn."),
        }
    } else if let (true, Some(catalog)) =
        (state.has_open_tui(&session.id), stored_catalog(state, &key).await)
    {
        // Asking would start a second agent next to the one in the terminal.
        catalog.options
    } else {
        match probe_acp_options(state, &session.id).await {
            Ok(info) => {
                return store_catalog(state, kind, &key, EngineOptions::from_acp(&info)).await
            }
            Err(e) => with_notice(stored_catalog(state, &key).await, &format!("{e:#}")),
        }
    };

    let saved = saved_options(state, session).await;
    let saved = |name: &str| saved.get(name).cloned().unwrap_or_default();
    select(&mut options, kind, &session.model, &saved("effort"));
    if let Some(mode) = options.mode.as_mut().filter(|m| m.offers(&saved("mode"))) {
        mode.current = saved("mode");
    }
    for list in &mut options.other {
        let value = saved(&list.id);
        if list.offers(&value) {
            list.current = value;
        }
    }
    add_own_choices(state, &mut options, kind, &session.provider, Some(session)).await;
    options
}

fn select(options: &mut EngineOptions, kind: &AgentKind, model: &str, effort: &str) {
    let unset = kind.is_acp() && options.model.as_ref().is_some_and(|m| !m.offers(model));
    let current = options.model.as_ref().map(|m| m.current.clone()).unwrap_or_default();
    options.select(if unset { &current } else { model }, effort);
}

/// Adds the choices that Prabu Code offers itself.
async fn add_own_choices(
    state: &AppState,
    options: &mut EngineOptions,
    kind: &AgentKind,
    provider: &str,
    session: Option<&Session>,
) {
    let modes = match kind {
        AgentKind::DirectLlm => {
            let list = static_list("provider", "Provider", provider, DIRECT_PROVIDERS);
            options.provider = Some(list);
            return;
        }
        AgentKind::ClaudeBridge => CLAUDE_MODES,
        AgentKind::CodexCli => CODEX_MODES,
        _ => return,
    };
    let current = native_mode(state, kind, session).await;
    options.mode = Some(static_list("mode", "Mode", &current, modes));
}

fn check_value(value: &str) -> Result<()> {
    if is_valid_option_value(value) {
        Ok(())
    } else {
        Err(anyhow!("`{value}` is not a valid choice"))
    }
}

/// The options a new chat is created with.
pub async fn start_with(
    state: &AppState,
    session: &Session,
    effort: &str,
    mode: Option<String>,
) -> Result<()> {
    if !effort.is_empty() {
        check_value(effort)?;
        save_option(state, session, "effort", effort).await?;
    }
    match mode.filter(|m| !m.is_empty()) {
        Some(mode) if session.agent_kind.is_acp() => save_option(state, session, "mode", &mode).await,
        Some(mode) => set_native_mode(state, session, &mode).await,
        None => Ok(()),
    }
}

fn check_provider(kind: &AgentKind, provider: &str) -> Result<()> {
    if *kind == AgentKind::DirectLlm && DIRECT_PROVIDERS.iter().any(|(id, ..)| *id == provider) {
        Ok(())
    } else {
        Err(anyhow!("unknown provider `{provider}`"))
    }
}

/// Changes one option of a session. A turn that is running keeps what it started with.
pub async fn choose(
    state: &AppState,
    session: &Session,
    option: &str,
    value: &str,
) -> Result<EngineOptions> {
    let kind = &session.agent_kind;
    let working_acp = kind.is_acp() && state.runs.is_active(&session.id);
    match option {
        _ if kind.is_acp() => choose_in_agent(state, session, option, value).await?,
        "provider" => {
            check_provider(kind, value)?;
            let last = last_choice(state, kind, value).await;
            state
                .db
                .update_session_model(session.id.clone(), Some(value.into()), last.model)
                .await?;
            save_option(state, session, "effort", &last.effort).await?;
            state.db.set_setting(last_provider_key(kind), value.into()).await?;
        }
        "model" => {
            check_value(value)?;
            set_model(state, session, value).await?;
        }
        "effort" => {
            check_value(value)?;
            save_option(state, session, "effort", value).await?;
        }
        "mode" => set_native_mode(state, session, value).await?,
        _ => return Err(anyhow!("{} has no option `{option}`", kind.display_name())),
    }

    let updated = state
        .db
        .get_session(session.id.clone())
        .await?
        .ok_or_else(|| anyhow!("session not found"))?;
    state.emit(WsBroadcast::SessionUpdated { session: updated.clone() });
    let options = for_session(state, &updated, false).await;

    if options.model.is_some() && matches!(option, "model" | "effort") {
        // The engine would refuse an effort level that this model does not have. A working
        // ACP agent has not told yet.
        let effort = options.effort.as_ref().map(|e| e.current.clone()).unwrap_or_default();
        let saved = saved_options(state, &updated).await.remove("effort");
        if !working_acp && saved.is_some_and(|e| e != effort) {
            save_option(state, &updated, "effort", &effort).await?;
        }
        remember_choice(state, kind, &updated.provider, &options).await?;
    }
    Ok(options)
}

async fn set_model(state: &AppState, session: &Session, model: &str) -> Result<()> {
    state.db.update_session_model(session.id.clone(), None, model.into()).await
}

pub async fn set_native_mode(state: &AppState, session: &Session, mode: &str) -> Result<()> {
    let (key, modes) = match session.agent_kind {
        AgentKind::ClaudeBridge => ("claude_mode", CLAUDE_MODES),
        AgentKind::CodexCli => ("codex_sandbox", CODEX_MODES),
        _ => return Err(anyhow!("this agent has no modes")),
    };
    if !modes.iter().any(|(id, ..)| *id == mode) {
        return Err(anyhow!("unknown mode `{mode}`"));
    }
    state.db.set_setting(format!("{key}:{}", session.id), mode.into()).await
}

async fn choose_in_agent(
    state: &AppState,
    session: &Session,
    option: &str,
    value: &str,
) -> Result<()> {
    if !state.runs.is_active(&session.id) {
        let info = probe_acp_options(state, &session.id).await?;
        let id = acp_option_id(&info.config_options, option)
            .ok_or_else(|| anyhow!("{} has no option `{option}`", info.agent_name))?;
        state.acp.set_option(&session.id, id, value).await?;
    } else {
        let options = for_session(state, session, false).await;
        let list = match option {
            "model" => options.model.as_ref(),
            "effort" => options.effort.as_ref(),
            "mode" => options.mode.as_ref(),
            id => options.other.iter().find(|l| l.id == id),
        };
        if !list.is_some_and(|l| l.offers(value)) {
            return Err(anyhow!("`{value}` cannot be chosen while the agent is working"));
        }
    }
    match option {
        "model" => set_model(state, session, value).await,
        _ => save_option(state, session, option, value).await,
    }
}

/// The name an agent's own option is saved under.
pub fn option_name<'a>(reported: &'a [AcpConfigOption], id: &'a str) -> &'a str {
    ["model", "effort", "mode"]
        .into_iter()
        .find(|name| acp_option_id(reported, name) == Some(id))
        .unwrap_or(id)
}

/// The previous turn may have changed the choices after `req` was made.
pub async fn update_request(state: &AppState, req: &mut AgentTurnRequest) {
    if let Ok(Some(session)) = state.db.get_session(req.session_id.clone()).await {
        req.options = saved_options(state, &session).await.into_iter().collect();
        req.provider = session.provider;
        req.model = session.model;
    }
}

/// Agents can change their own model or mode, for example when they leave plan mode.
/// Keeps such a change, unless the user chose something else during the turn.
pub async fn keep_agent_changes(state: &AppState, session_id: &str, req: &AgentTurnRequest) {
    let Some(reported) = state.acp.current_options(session_id).await else {
        return;
    };
    let Ok(Some(session)) = state.db.get_session(session_id.to_string()).await else {
        return;
    };
    let current = |name: &str| {
        let id = acp_option_id(&reported, name)?;
        let option = reported.iter().find(|o| o.id == id)?;
        Some(option.current_value.clone()).filter(|v| !v.is_empty())
    };
    let saved = saved_options(state, &session).await;
    for (name, before) in req.options.iter().filter(|(_, before)| !before.is_empty()) {
        if let Some(now) = current(name).filter(|now| now != before) {
            if saved.get(name) == Some(before) {
                let _ = save_option(state, &session, name, &now).await;
            }
        }
    }
    if let Some(model) = current("model").filter(|m| *m != req.model) {
        if session.model == req.model {
            let _ = set_model(state, &session, &model).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{build_router, orchestrator, AuthState};
    use prabu_core::{CanonicalEventKind, DbHandle};
    use prabu_pty::PtyManager;
    use serde_json::{json, Value};
    use std::path::Path;
    use std::time::Duration;

    const CLAUDE: &str = r#"#!/usr/bin/env python3
import sys, json
if "--input-format" in sys.argv:
    sys.stdin.readline()
    levels = ["low", "medium", "high", "max"]
    models = [
        {"value": "default", "resolvedModel": "claude-big", "displayName": "Default", "supportedEffortLevels": levels},
        {"value": "big", "resolvedModel": "claude-big", "displayName": "Big", "supportedEffortLevels": levels},
        {"value": "small", "resolvedModel": "claude-small", "displayName": "Small"},
    ]
    print(json.dumps({"type": "control_response", "response": {"response": {"models": models}}}), flush=True)
else:
    sys.stdin.read()
    print(json.dumps({"type": "stream_event", "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": " ".join(sys.argv[1:])}}}))
    print(json.dumps({"type": "result", "subtype": "success", "session_id": "c1", "is_error": False}))
"#;

    const CODEX: &str = r#"#!/usr/bin/env python3
import sys, json
for line in sys.stdin:
    if json.loads(line).get("id") == 2:
        efforts = [{"reasoningEffort": "low"}, {"reasoningEffort": "xhigh"}]
        print(json.dumps({"id": 2, "result": {"data": [
            {"model": "gpt-a", "displayName": "GPT A", "isDefault": True, "supportedReasoningEfforts": efforts}
        ]}}), flush=True)
"#;

    // Forgets every choice when it is started again, as real agents do.
    const OPENCODE: &str = r#"#!/usr/bin/env python3
import sys, json, os, time
open("started", "a").write("x")
state = {"model": "a", "level": "low", "mode": "build"}
def option(id, category, values):
    return {"id": id, "name": id, "category": category, "currentValue": state[id],
            "options": [{"value": v, "name": v} for v in values]}
def options():
    levels = ["low"] if state["model"] == "c" else ["low", "high"]
    models = ["a", "b", "c"] + (["deepseek"] if os.environ.get("DEEPSEEK_API_KEY") else [])
    return [option("model", "model", models), option("level", "thought_level", levels),
            option("mode", "mode", ["build", "plan"])]
def send(message):
    print(json.dumps({"jsonrpc": "2.0", **message}), flush=True)
for line in sys.stdin:
    msg = json.loads(line)
    method, params, result = msg.get("method"), msg.get("params", {}), {}
    if method == "initialize":
        result = {"protocolVersion": 1, "agentInfo": {"name": "opencode"}}
    elif method in ("session/new", "session/load", "session/resume"):
        result = {"sessionId": "oc-1", "configOptions": options()}
    elif method == "session/set_config_option":
        state[params["configId"]] = params["value"]
        if state["model"] == "c":
            state["level"] = "low"
        result = {"configOptions": options()}
    elif method == "session/prompt":
        prompt = json.dumps(params)
        if "wait for me" in prompt:
            open("waiting", "w").close()
            while not os.path.exists("go"):
                time.sleep(0.02)
        used = "/".join(state.values())
        if "leave plan mode" in prompt:
            state["mode"] = "build"
            send({"method": "session/update", "params": {"sessionId": "oc-1", "update": {
                "sessionUpdate": "config_option_update", "configOptions": options()}}})
        send({"method": "session/update", "params": {"sessionId": "oc-1", "update": {
            "sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "used " + used}}}})
        result = {"stopReason": "end_turn"}
    if "id" in msg:
        send({"id": msg["id"], "result": result})
"#;

    struct App {
        state: AppState,
        url: String,
        token: String,
        repo: PathBuf,
        _tmp: tempfile::TempDir,
    }

    impl App {
        async fn start() -> Self {
            let tmp = tempfile::tempdir().unwrap();
            let prefix = tmp.path().join("prefix");
            let repo = tmp.path().join("repo");
            for dir in [prefix.join("bin"), prefix.join("home"), repo.clone()] {
                std::fs::create_dir_all(dir).unwrap();
            }
            for (name, script) in [("claude", CLAUDE), ("codex", CODEX), ("opencode", OPENCODE)] {
                write_script(&prefix.join("bin").join(name), script);
            }
            let db = DbHandle::open_in_memory().unwrap();
            let token = "f".repeat(64);
            let auth =
                AuthState::load_or_generate(None, Some(token.clone()), "127.0.0.1".into()).unwrap();
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let state = AppState::new(
                db.clone(),
                PtyManager::new(),
                auth,
                tmp.path().join("data"),
                prefix,
                tmp.path().join("web"),
                *b"com.prb.cc",
                url.clone(),
                None,
                3,
            );
            let path = repo.to_string_lossy().to_string();
            db.insert_project(Project {
                id: "p".into(),
                name: "Demo".into(),
                root_path: path.clone(),
                is_git: false,
                default_branch: "main".into(),
                created_at: Utc::now(),
            })
            .await
            .unwrap();
            db.insert_worktree(Worktree {
                id: "w".into(),
                project_id: "p".into(),
                name: "main".into(),
                path,
                branch: "main".into(),
                is_main: true,
                created_at: Utc::now(),
            })
            .await
            .unwrap();
            let router = build_router(state.clone());
            tokio::spawn(async move {
                let _ = axum::serve(listener, router).await;
            });
            Self { state, url, token, repo, _tmp: tmp }
        }

        async fn send(&self, path: &str, body: Option<Value>) -> (u16, Value) {
            let http = reqwest::Client::new();
            let url = format!("{}{path}", self.url);
            let request = match body {
                Some(body) => http.post(url).json(&body),
                None => http.get(url),
            };
            let response = request.bearer_auth(&self.token).send().await.unwrap();
            (response.status().as_u16(), response.json().await.unwrap_or_default())
        }

        async fn new_chat(&self, kind: &str, extra: Value) -> Session {
            let mut body = json!({ "project_id": "p", "title": "", "agent_kind": kind });
            body.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            let (status, session) = self.send("/api/sessions", Some(body)).await;
            assert_eq!(status, 201, "{session}");
            serde_json::from_value(session).unwrap()
        }

        async fn choose(&self, session: &Session, option: &str, value: &str) -> (u16, Value) {
            let path = format!("/api/sessions/{}/options", session.id);
            self.send(&path, Some(json!({ "option": option, "value": value }))).await
        }

        async fn options(&self, session: &Session) -> Value {
            self.send(&format!("/api/sessions/{}/options", session.id), None).await.1
        }

        async fn begin(&self, session: &Session, prompt: &str) {
            orchestrator::start_turn(self.state.clone(), session.id.clone(), prompt.into(), true)
                .await
                .unwrap();
        }

        /// Waits for the turn and returns the agent's last answer.
        async fn answer(&self, session: &Session) -> String {
            let ids = [session.id.clone()];
            let done = orchestrator::wait_for_sessions(&self.state, &ids, 15).await.unwrap();
            assert_eq!(done[0].status, SessionStatus::Done);
            let events = self.state.db.list_events(session.id.clone(), 200).await.unwrap();
            let mut answers = events.into_iter().filter_map(|e| match e.payload {
                CanonicalEventKind::AssistantMessage { text } => Some(text),
                _ => None,
            });
            answers.next_back().unwrap_or_default()
        }

        async fn ask(&self, session: &Session, prompt: &str) -> String {
            self.begin(session, prompt).await;
            self.answer(session).await
        }
    }

    fn write_script(path: &Path, script: &str) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(path, script).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn values(list: &Value) -> Vec<&str> {
        list["choices"].as_array().unwrap().iter().map(|c| c["value"].as_str().unwrap()).collect()
    }

    #[tokio::test]
    async fn claude_uses_the_chosen_model_and_effort_also_in_new_chats() {
        let app = App::start().await;
        let chat = app.new_chat("claude_bridge", json!({})).await;

        let options = app.options(&chat).await;
        assert_eq!(values(&options["model"]), ["", "big", "small"]);
        assert_eq!(options["model"]["choices"][0]["label"], "Big");
        assert_eq!(values(&options["effort"]), ["", "low", "medium", "high", "max"]);
        assert_eq!(options["mode"]["current"], "acceptEdits");

        app.choose(&chat, "model", "big").await;
        app.choose(&chat, "mode", "plan").await;
        let (_, options) = app.choose(&chat, "effort", "max").await;
        assert_eq!(options["effort"]["current"], "max");
        let args = app.ask(&chat, "hi").await;
        assert!(args.contains("--model big") && args.contains("--effort max"), "{args}");
        assert!(args.contains("--permission-mode plan"), "{args}");

        // A new chat starts with the same model, but never with the same permissions.
        let next = app.new_chat("claude_bridge", json!({})).await;
        let options = app.options(&next).await;
        assert_eq!(options["model"]["current"], "big");
        assert_eq!(options["effort"]["current"], "max");
        assert_eq!(options["mode"]["current"], "acceptEdits");

        // This model has no effort levels, so none may be sent for it.
        let (_, options) = app.choose(&next, "model", "small").await;
        assert!(options["effort"].is_null());
        let args = app.ask(&next, "hi").await;
        assert!(args.contains("--model small") && !args.contains("--effort"), "{args}");
    }

    #[tokio::test]
    async fn options_can_be_chosen_before_the_chat_exists() {
        let app = App::start().await;
        let (_, options) = app.send("/api/options?agent_kind=codex_cli", None).await;
        assert_eq!(values(&options["model"]), ["", "gpt-a"]);
        assert_eq!(values(&options["effort"]), ["", "low", "xhigh"]);
        assert_eq!(options["mode"]["current"], "workspace-write");

        let choice = json!({ "agent_kind": "codex_cli", "option": "effort", "value": "xhigh" });
        assert_eq!(app.send("/api/options", Some(choice)).await.0, 200);
        let chat = app.new_chat("codex_cli", json!({ "mode": "read-only" })).await;
        let options = app.options(&chat).await;
        assert_eq!(options["effort"]["current"], "xhigh");
        assert_eq!(options["mode"]["current"], "read-only");

        let (_, options) = app.send("/api/options?agent_kind=opencode_acp&project_id=p", None).await;
        assert_eq!(values(&options["model"]), ["a", "b", "c"]);
        assert_eq!(values(&options["effort"]), ["low", "high"]);
        assert_eq!(app.state.db.list_sessions(None).await.unwrap().len(), 1);

        let (_, options) = app.send("/api/options?agent_kind=zcode_cli", None).await;
        assert!(options["model"].is_null());
        assert!(options["notice"].as_str().unwrap().contains("Terminal"));
    }

    #[tokio::test]
    async fn chat_starts_the_agent_anew_after_a_terminal() {
        let app = App::start().await;
        let started = || std::fs::read_to_string(app.repo.join("started")).unwrap().len();
        let chat = app.new_chat("opencode_acp", json!({})).await;
        app.choose(&chat, "model", "b").await;
        app.ask(&chat, "hi").await;
        assert_eq!(started(), 1);

        orchestrator::attach_session_tui(&app.state, &chat.id).await.unwrap();
        while started() < 2 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(app.options(&chat).await["model"]["current"], "b");
        assert_eq!(started(), 2, "no second agent next to the terminal");

        // Choosing an option does start one, which then misses what is said in the terminal.
        app.choose(&chat, "effort", "high").await;
        assert_eq!(started(), 3);
        assert_eq!(app.ask(&chat, "hi").await, "used b/high/build");
        assert_eq!(started(), 4);
        app.ask(&chat, "hi").await;
        assert_eq!(started(), 4);
    }

    #[tokio::test]
    async fn choices_survive_a_restart_of_an_acp_agent() {
        let app = App::start().await;
        let chat = app.new_chat("opencode_acp", json!({})).await;
        for (option, value) in [("model", "b"), ("effort", "high"), ("mode", "plan")] {
            let (status, options) = app.choose(&chat, option, value).await;
            assert_eq!((status, &options[option]["current"]), (200, &json!(value)));
        }
        app.state.acp.close_session(&chat.id).await;
        assert_eq!(app.ask(&chat, "hi").await, "used b/high/plan");

        // What the agent changed itself is not turned back.
        app.ask(&chat, "leave plan mode").await;
        assert_eq!(app.ask(&chat, "hi").await, "used b/high/build");
        app.state.acp.close_session(&chat.id).await;
        assert_eq!(app.ask(&chat, "hi").await, "used b/high/build");

        let (_, options) = app.choose(&chat, "model", "c").await;
        assert_eq!(options["effort"]["current"], "low");
        assert_eq!(app.ask(&chat, "hi").await, "used c/low/build");

        // The levels seen for each model are known for new chats too.
        let choice = json!({ "agent_kind": "opencode_acp", "option": "model", "value": "b" });
        let (_, options) = app.send("/api/options", Some(choice)).await;
        assert_eq!(values(&options["effort"]), ["", "low", "high"]);
        let (_, options) = app.send("/api/options?agent_kind=opencode_acp", None).await;
        assert_eq!(options["model"]["current"], "b");
    }

    #[tokio::test]
    async fn a_saved_key_adds_its_models_to_new_and_open_chats() {
        let app = App::start().await;
        let chat = app.new_chat("opencode_acp", json!({})).await;
        assert_eq!(app.ask(&chat, "hi").await, "used a/low/build");
        let new_chats = "/api/options?agent_kind=opencode_acp";
        assert_eq!(values(&app.send(new_chats, None).await.1["model"]), ["a", "b", "c"]);

        let key = json!({ "DEEPSEEK_API_KEY": "sk-1" });
        assert_eq!(app.send("/api/secrets", Some(key)).await.0, 200);
        let with_key = ["a", "b", "c", "deepseek"];
        assert_eq!(values(&app.send(new_chats, None).await.1["model"]), with_key);
        assert_eq!(values(&app.options(&chat).await["model"]), with_key);
        assert_eq!(app.choose(&chat, "model", "deepseek").await.0, 200);
        assert_eq!(app.ask(&chat, "hi").await, "used deepseek/low/build");
    }

    #[tokio::test]
    async fn reading_options_during_the_first_message_starts_one_agent() {
        let app = App::start().await;
        let chat = app.new_chat("opencode_acp", json!({})).await;
        let (options, answer) = tokio::join!(app.options(&chat), app.ask(&chat, "hi"));
        assert!(options["notice"].is_string());
        assert_eq!(answer, "used a/low/build");
        assert_eq!(std::fs::read_to_string(app.repo.join("started")).unwrap(), "x");
    }

    #[tokio::test]
    async fn a_choice_made_during_a_turn_counts_from_the_next_one() {
        let app = App::start().await;
        let chat = app.new_chat("opencode_acp", json!({})).await;
        app.options(&chat).await;
        app.begin(&chat, "wait for me").await;
        while !app.repo.join("waiting").exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }

        app.choose(&chat, "effort", "high").await;
        let (status, options) = app.choose(&chat, "model", "b").await;
        assert_eq!((status, &options["model"]["current"]), (200, &json!("b")));
        assert!(options["effort"].is_null(), "levels of b are not known yet");
        assert_eq!(app.choose(&chat, "model", "unknown").await.0, 400);

        std::fs::write(app.repo.join("go"), "").unwrap();
        assert_eq!(app.answer(&chat).await, "used a/low/build");
        let options = app.options(&chat).await;
        assert_eq!(options["model"]["current"], "b");
        assert_eq!(options["effort"]["current"], "high");
        assert_eq!(app.ask(&chat, "hi").await, "used b/high/build");
    }

    #[tokio::test]
    async fn direct_api_keeps_a_model_for_every_provider() {
        let app = App::start().await;
        let models = json!({ "models": [{ "name": "qwen3:8b" }] });
        let ollama = axum::Router::new()
            .route("/api/tags", axum::routing::get(|| async { axum::Json(models) }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let host = listener.local_addr().unwrap().to_string();
        tokio::spawn(async move { axum::serve(listener, ollama).await });
        app.state.secrets.write().await.insert("OLLAMA_HOST".into(), host);

        let chat = app.new_chat("direct_llm", json!({})).await;
        let options = app.options(&chat).await;
        assert_eq!(options["provider"]["current"], "anthropic");
        assert!(options["notice"].as_str().unwrap().contains("ANTHROPIC_API_KEY"));

        let (_, options) = app.choose(&chat, "provider", "ollama").await;
        assert_eq!(values(&options["model"]), ["", "qwen3:8b"]);
        app.choose(&chat, "model", "qwen3:8b").await;
        app.choose(&chat, "provider", "mock").await;
        let (_, options) = app.choose(&chat, "provider", "ollama").await;
        assert_eq!(options["model"]["current"], "qwen3:8b");

        let next = app.new_chat("direct_llm", json!({})).await;
        assert_eq!((next.provider.as_str(), next.model.as_str()), ("ollama", "qwen3:8b"));
    }

    #[tokio::test]
    async fn unknown_choices_are_refused() {
        let app = App::start().await;
        let chat = app.new_chat("claude_bridge", json!({})).await;
        for (option, value) in [
            ("model", "--dangerously-skip-permissions"),
            ("effort", "high --model x"),
            ("mode", "root"),
            ("provider", "openai"),
            ("color", "red"),
        ] {
            assert_eq!(app.choose(&chat, option, value).await.0, 400, "{option}={value}");
        }
        let mode = json!({ "agent_kind": "claude_bridge", "option": "mode", "value": "bypassPermissions" });
        assert_eq!(app.send("/api/options", Some(mode)).await.0, 400);

        // Agents may not change what they are allowed to do.
        let agent = app.state.auth.agent_token(&chat.id);
        let url = format!("{}/api/sessions/{}/options", app.url, chat.id);
        let body = json!({ "option": "mode", "value": "bypassPermissions" });
        let response =
            reqwest::Client::new().post(url).bearer_auth(agent).json(&body).send().await.unwrap();
        assert_eq!(response.status(), 403);
    }
}
