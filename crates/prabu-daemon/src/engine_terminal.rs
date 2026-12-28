//! Brings what is said in the terminals of OpenCode, AGY and Codex into the session's own
//! history, like `claude_terminal` does for Claude.
//!
//! These engines do not tell which conversation their terminal shows. AGY and Codex keep its
//! file open. OpenCode has one database for all conversations, where one that goes on right
//! after Enter was pressed in a terminal is the one in that terminal.

use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Result;
use chrono::{DateTime, Utc};
use prabu_agents::codex_cli::extract_mcp_result_text;
use prabu_core::processes::{self, Process};
use prabu_core::{AgentKind, CanonicalEventKind};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::claude_terminal::new_lines;
use crate::orchestrator::append_and_emit;
use crate::outside::same_folder;
use crate::state::AppState;

const POLL_INTERVAL: Duration = Duration::from_secs(2);
/// How long after Enter OpenCode may take to store the message, in milliseconds.
const ENTER_TO_MESSAGE: i64 = 3_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Engine {
    OpenCode,
    Agy,
    Codex,
}

/// Exists for as long as the terminal is open.
#[derive(Debug, Serialize, Deserialize)]
struct Cursor {
    engine: Engine,
    pty_id: String,
    folder: PathBuf,
    /// In milliseconds. What is older was not said in this terminal.
    opened: i64,
    conversations: BTreeMap<String, Conversation>,
    /// The conversation someone last wrote in, which chat continues.
    current: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Conversation {
    /// Bytes of the file or, for OpenCode, the number of the last message that has been read.
    position: u64,
    file: Option<PathBuf>,
    /// Someone wrote in it. The conversations of subagents never get that far.
    started: bool,
    /// Tool calls of AGY that wait for a result, as id and name. Results come in order.
    open_calls: VecDeque<(String, String)>,
}

/// One line of a file or message of the database.
struct Entry {
    at: i64,
    position: u64,
    events: Vec<CanonicalEventKind>,
}

impl Engine {
    pub fn of(kind: &AgentKind) -> Option<Self> {
        match kind {
            AgentKind::OpenCodeAcp => Some(Engine::OpenCode),
            AgentKind::AgyCli => Some(Engine::Agy),
            AgentKind::CodexCli => Some(Engine::Codex),
            _ => None,
        }
    }

    fn sid_key(self, session_id: &str) -> String {
        let prefix = match self {
            Engine::OpenCode => "opencode_sid",
            Engine::Agy => "agy_sid",
            Engine::Codex => "codex_sid",
        };
        format!("{prefix}:{session_id}")
    }
}

fn cursor_key(session_id: &str) -> String {
    format!("engine_terminal:{session_id}")
}

/// Copies new messages from a terminal that was just opened into the session until it closes.
pub async fn follow(state: &AppState, session_id: &str, engine: Engine, pty_id: &str) -> Result<()> {
    sync(state, session_id).await?;
    let _guard = state.runs.transcript_lock.lock().await;
    let mut cursor = Cursor {
        engine,
        pty_id: pty_id.to_string(),
        folder: PathBuf::from(state.pty.info(pty_id)?.cwd),
        // AGY only writes down the second.
        opened: Utc::now().timestamp() * 1000,
        conversations: BTreeMap::new(),
        current: None,
    };
    let resumed = state.db.get_setting(engine.sid_key(session_id)).await?;
    if let Some(sid) = resumed.filter(|sid| !sid.trim().is_empty() && sid != "default") {
        let home = state.prefix_dir.join("home");
        let lookup = sid.clone();
        // A conversation that cannot be found is found later, when the terminal uses it.
        let conversation =
            tokio::task::spawn_blocking(move || conversation_so_far(engine, &home, &lookup)).await?;
        cursor.conversations.extend(conversation.map(|found| (sid.clone(), found)));
        cursor.current = Some(sid);
    }
    state.db.set_setting(cursor_key(session_id), serde_json::to_string(&cursor)?).await?;

    let (state, session_id, pty_id) = (state.clone(), session_id.to_string(), pty_id.to_string());
    tokio::spawn(async move {
        let mut last_error = String::new();
        loop {
            tokio::time::sleep(POLL_INTERVAL).await;
            let alive = is_open(&state, &pty_id);
            if let Err(e) = sync(&state, &session_id).await {
                let error = format!("{e:#}");
                if error != last_error {
                    tracing::warn!("could not read the terminal of {session_id}: {error}");
                    last_error = error;
                }
            }
            if !alive {
                break;
            }
        }
    });
    Ok(())
}

/// Imports what was said in the session's terminal since the last call.
pub async fn sync(state: &AppState, session_id: &str) -> Result<()> {
    let _guard = state.runs.transcript_lock.lock().await;
    let saved = state.db.get_setting(cursor_key(session_id)).await?;
    let Some(saved) = saved.filter(|value| !value.is_empty()) else {
        return Ok(());
    };
    let mut cursor: Cursor = serde_json::from_str(&saved)?;
    let open = is_open(state, &cursor.pty_id);
    let result = import(state, session_id, &mut cursor, open).await;
    // From here on chat writes in the same conversation, and records that itself.
    let updated = if open { serde_json::to_string(&cursor)? } else { String::new() };
    if updated != saved {
        state.db.set_setting(cursor_key(session_id), updated).await?;
    }
    result
}

/// Forgets a deleted session's terminal.
pub async fn forget(state: &AppState, session_id: &str) {
    let _guard = state.runs.transcript_lock.lock().await;
    let _ = state.db.set_setting(cursor_key(session_id), String::new()).await;
}

fn is_open(state: &AppState, pty_id: &str) -> bool {
    state.pty.info(pty_id).is_ok_and(|info| info.alive)
}

async fn import(state: &AppState, session_id: &str, cursor: &mut Cursor, open: bool) -> Result<()> {
    let engine = cursor.engine;
    let database = state.prefix_dir.join("home/.local/share/opencode/opencode.db");
    if engine == Engine::OpenCode {
        let entered = state.pty.entered_at(&cursor.pty_id).unwrap_or_default();
        let (database, folder, opened) = (database.clone(), cursor.folder.clone(), cursor.opened);
        let active = tokio::task::spawn_blocking(move || opencode_active(&database, &folder, opened));
        for (id, first_message) in active.await?? {
            let here = |enter: &i64| (0..=ENTER_TO_MESSAGE).contains(&(first_message - enter));
            if !cursor.conversations.contains_key(&id) && entered.iter().any(here) {
                cursor.conversations.insert(id, Conversation::default());
            }
        }
    } else if open {
        let pid = state.pty.info(&cursor.pty_id)?.pid as i32;
        let files = tokio::task::spawn_blocking(move || {
            let tree = processes::tree(&processes::list(), pid);
            tree.iter().flat_map(Process::open_files).collect::<Vec<_>>()
        });
        for (id, file) in files.await?.iter().filter_map(|file| conversation_file(engine, file)) {
            let conversation = cursor.conversations.entry(id).or_default();
            conversation.file.get_or_insert(file);
        }
    }

    for (id, conversation) in &mut cursor.conversations {
        let entries = match (&conversation.file, engine) {
            (_, Engine::OpenCode) => {
                let (database, id, after) = (database.clone(), id.clone(), conversation.position);
                tokio::task::spawn_blocking(move || opencode_entries(&database, &id, after, open))
                    .await??
            }
            (Some(file), _) => new_lines(file, conversation.position)
                .await?
                .into_iter()
                .map(|(line, position)| Entry {
                    at: line_time(&line),
                    position,
                    events: match engine {
                        Engine::Agy => agy_events(&line, id, &mut conversation.open_calls),
                        _ => codex_events(&line),
                    },
                })
                .collect(),
            (None, _) => continue,
        };
        for entry in entries {
            if entry.at >= cursor.opened {
                for event in entry.events {
                    let typed = matches!(event, CanonicalEventKind::UserMessage { .. });
                    conversation.started |= typed;
                    if !conversation.started {
                        continue;
                    }
                    append_and_emit(state, session_id, event).await?;
                    if typed && cursor.current.as_ref() != Some(id) {
                        state.db.set_setting(engine.sid_key(session_id), id.clone()).await?;
                        cursor.current = Some(id.clone());
                    }
                }
            }
            conversation.position = entry.position;
        }
    }
    Ok(())
}

/// Where a conversation that the terminal continues ends now. What comes later is new.
fn conversation_so_far(engine: Engine, home: &Path, id: &str) -> Option<Conversation> {
    let file = match engine {
        Engine::OpenCode => {
            let database = open_database(&home.join(".local/share/opencode/opencode.db")).ok()??;
            let last = "SELECT max(seq) FROM session_message WHERE session_id = ?1";
            let position = database.query_row(last, [id], |row| row.get::<_, Option<u64>>(0)).ok()??;
            return Some(Conversation { position, ..Conversation::default() });
        }
        Engine::Agy => agy_transcript(&home.join(".gemini/antigravity-cli"), id),
        Engine::Codex => {
            let ending = format!("-{id}.jsonl");
            walkdir::WalkDir::new(home.join(".codex/sessions"))
                .into_iter()
                .flatten()
                .find(|entry| entry.file_name().to_string_lossy().ends_with(&ending))?
                .into_path()
        }
    };
    let position = file.metadata().ok()?.len();
    Some(Conversation { position, file: Some(file), ..Conversation::default() })
}

fn agy_transcript(root: &Path, id: &str) -> PathBuf {
    root.join("brain").join(id).join(".system_generated/logs/transcript_full.jsonl")
}

/// The id and the transcript of a conversation, if that is what the engine has open.
fn conversation_file(engine: Engine, open: &Path) -> Option<(String, PathBuf)> {
    let name = open.file_name()?.to_str()?;
    let folder = open.parent()?;
    match engine {
        Engine::Agy => {
            let id = name.strip_suffix(".db").filter(|_| folder.ends_with("conversations"))?;
            let transcript = agy_transcript(folder.parent()?, id);
            // AGY creates it with the first message.
            transcript.exists().then(|| (id.to_string(), transcript))
        }
        Engine::Codex => {
            let stem = name.strip_prefix("rollout-")?.strip_suffix(".jsonl")?;
            let id = stem.get(stem.len().checked_sub(36)?..)?;
            Some((id.to_string(), open.to_path_buf()))
        }
        Engine::OpenCode => None,
    }
}

fn line_time(line: &Value) -> i64 {
    ["timestamp", "created_at"]
        .iter()
        .find_map(|name| DateTime::parse_from_rfc3339(line[*name].as_str()?).ok())
        .map_or(0, |time| time.timestamp_millis())
}

fn text(value: &Value, name: &str) -> String {
    value[name].as_str().unwrap_or_default().to_string()
}

/// The texts of a list of content blocks. What is not text, such as an image, is only named.
fn block_texts(blocks: &Value) -> String {
    let blocks = blocks.as_array().map(Vec::as_slice).unwrap_or_default();
    let texts = blocks.iter().map(|block| block["text"].as_str().unwrap_or("[Attachment]"));
    texts.collect::<Vec<_>>().join("\n")
}

fn user(text: &str) -> CanonicalEventKind {
    CanonicalEventKind::UserMessage { text: text.trim().to_string(), terminal: true }
}

fn notice(level: &str, text: impl Into<String>) -> CanonicalEventKind {
    CanonicalEventKind::SystemNotice { level: level.into(), text: text.into() }
}

fn interrupted() -> CanonicalEventKind {
    notice("info", "Interrupted in the terminal.")
}

fn tool(id: &str, name: &str, args: Value, output: String, is_error: bool) -> Vec<CanonicalEventKind> {
    let (call_id, tool_name) = (id.to_string(), name.to_string());
    vec![
        CanonicalEventKind::ToolCall { call_id: call_id.clone(), tool_name: tool_name.clone(), args },
        CanonicalEventKind::ToolResult { call_id, tool_name, output, is_error },
    ]
}

fn without_empty(mut events: Vec<CanonicalEventKind>) -> Vec<CanonicalEventKind> {
    events.retain(|event| {
        !matches!(event, CanonicalEventKind::UserMessage { text, .. }
            | CanonicalEventKind::AssistantMessage { text }
            | CanonicalEventKind::Thinking { text } if text.trim().is_empty())
    });
    events
}

fn codex_events(line: &Value) -> Vec<CanonicalEventKind> {
    let payload = &line["payload"];
    if line["type"] != "event_msg" {
        return Vec::new();
    }
    let item = &payload["item"];
    let events = match payload["type"].as_str().unwrap_or_default() {
        "turn_aborted" => vec![interrupted()],
        "task_complete" => payload["error"]["message"]
            .as_str()
            .map(|error| notice("error", error))
            .into_iter()
            .collect(),
        "item_completed" => codex_item(item, &text(item, "id")),
        _ => Vec::new(),
    };
    without_empty(events)
}

/// Named like the items of `codex exec`, which chat uses.
fn codex_item(item: &Value, id: &str) -> Vec<CanonicalEventKind> {
    let failed = item["status"].as_str().is_some_and(|status| status != "completed");
    match item["type"].as_str().unwrap_or_default() {
        "UserMessage" => vec![user(&block_texts(&item["content"]))],
        "AgentMessage" => {
            vec![CanonicalEventKind::AssistantMessage { text: block_texts(&item["content"]) }]
        }
        "Reasoning" => {
            let parts = item["summary_text"].as_array().map(Vec::as_slice).unwrap_or_default();
            let parts: Vec<&str> = parts.iter().filter_map(Value::as_str).collect();
            vec![CanonicalEventKind::Thinking { text: parts.join("\n\n") }]
        }
        "CommandExecution" => {
            let words = item["command"].as_array().map(Vec::as_slice).unwrap_or_default();
            let words: Vec<&str> = words.iter().filter_map(Value::as_str).collect();
            let command = match words[..] {
                [_, flag, script] if flag.starts_with('-') => script.to_string(),
                _ => words.join(" "),
            };
            let mut output = text(item, "aggregated_output");
            let exit_code = item["exit_code"].as_i64().unwrap_or(0);
            if exit_code != 0 {
                output = format!("{}\n[exit code {exit_code}]", output.trim_end());
            }
            tool(id, "bash", json!({ "command": command }), output, failed || exit_code != 0)
        }
        "FileChange" => {
            let changes = item["changes"].as_object().into_iter().flatten();
            let lines: Vec<String> = changes
                .map(|(path, change)| format!("{} {path}", change["type"].as_str().unwrap_or("update")))
                .collect();
            let output = lines.join("\n");
            tool(id, "file_change", json!({ "changes": lines }), output, failed)
        }
        "McpToolCall" => {
            let name = format!("{}/{}", text(item, "server"), text(item, "tool"));
            tool(id, &name, item["arguments"].clone(), extract_mcp_result_text(item), failed)
        }
        "WebSearch" => {
            let query = text(item, "query");
            tool(id, "web_search", json!({ "query": query }), query.clone(), failed)
        }
        _ => Vec::new(),
    }
}

fn agy_events(
    line: &Value,
    conversation: &str,
    open_calls: &mut VecDeque<(String, String)>,
) -> Vec<CanonicalEventKind> {
    let content = text(line, "content");
    let events = match (line["source"].as_str(), line["type"].as_str()) {
        (Some("USER_EXPLICIT"), Some("USER_INPUT")) => {
            // The rest is what AGY adds for the model, such as the time.
            let request = content
                .split_once("<USER_REQUEST>")
                .and_then(|(_, rest)| rest.split_once("</USER_REQUEST>"))
                .map_or(content.as_str(), |(request, _)| request);
            open_calls.clear();
            vec![user(request)]
        }
        (Some("MODEL"), Some("PLANNER_RESPONSE")) => {
            let mut events = vec![
                CanonicalEventKind::Thinking { text: text(line, "thinking") },
                CanonicalEventKind::AssistantMessage { text: content },
            ];
            let calls = line["tool_calls"].as_array().map(Vec::as_slice).unwrap_or_default();
            for (number, call) in calls.iter().enumerate() {
                let call_id = format!("{conversation}-{}-{number}", line["step_index"]);
                let tool_name = text(call, "name");
                open_calls.push_back((call_id.clone(), tool_name.clone()));
                events.push(CanonicalEventKind::ToolCall { call_id, tool_name, args: call["args"].clone() });
            }
            events
        }
        (Some("MODEL"), Some(_)) => {
            let Some((call_id, tool_name)) = open_calls.pop_front() else {
                return Vec::new();
            };
            let is_header = |line: &&str| {
                line.starts_with("Created At: ") || line.starts_with("Completed At: ")
            };
            let output = content.lines().skip_while(is_header).collect::<Vec<_>>().join("\n");
            let is_error = line["exit_code"].as_i64().unwrap_or(0) != 0 || line["status"] == "ERROR";
            vec![CanonicalEventKind::ToolResult { call_id, tool_name, output, is_error }]
        }
        _ => Vec::new(),
    };
    without_empty(events)
}

/// `None` while OpenCode has not been used yet.
fn open_database(path: &Path) -> Result<Option<Connection>> {
    if !path.exists() {
        return Ok(None);
    }
    let database = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    database.busy_timeout(Duration::from_secs(1))?;
    Ok(Some(database))
}

/// The conversations in a folder in which someone wrote since `since`, with the time of the
/// first of those messages.
fn opencode_active(path: &Path, folder: &Path, since: i64) -> Result<Vec<(String, i64)>> {
    let Some(database) = open_database(path)? else {
        return Ok(Vec::new());
    };
    let mut query = database.prepare(
        "SELECT s.id, s.directory, min(m.time_created)
         FROM session_v2 s JOIN session_message m ON m.session_id = s.id
         WHERE s.parent_id IS NULL AND s.time_updated >= ?1
           AND m.type = 'user' AND m.time_created >= ?1
         GROUP BY s.id",
    )?;
    let rows = query.query_map([since], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, i64>(2)?))
    })?;
    let mut active = Vec::new();
    for row in rows {
        let (id, directory, first_message) = row?;
        if same_folder(Path::new(&directory), folder) {
            active.push((id, first_message));
        }
    }
    Ok(active)
}

/// Messages after number `after`, up to an answer that is still being written while `open`.
fn opencode_entries(path: &Path, id: &str, after: u64, open: bool) -> Result<Vec<Entry>> {
    let Some(database) = open_database(path)? else {
        return Ok(Vec::new());
    };
    let mut messages = database.prepare(
        "SELECT seq, id, type, time_created, data FROM session_message
         WHERE session_id = ?1 AND seq > ?2 ORDER BY seq",
    )?;
    let mut parts = database.prepare(
        "SELECT data FROM session_part WHERE session_id = ?1 AND message_id = ?2 ORDER BY ordinal",
    )?;
    let mut rows = messages.query((id, after))?;
    let mut entries = Vec::new();
    while let Some(row) = rows.next()? {
        let (message_id, kind): (String, String) = (row.get(1)?, row.get(2)?);
        let data: Value = serde_json::from_str(&row.get::<_, String>(4)?)?;
        if open && kind == "assistant" && data["time"]["completed"].is_null() && data["error"].is_null() {
            break;
        }
        let parts = parts
            .query_map((id, &message_id), |row| row.get::<_, String>(0))?
            .map(|part| Ok(serde_json::from_str(&part?)?))
            .collect::<Result<Vec<Value>>>()?;
        entries.push(Entry {
            at: row.get(3)?,
            position: row.get(0)?,
            events: opencode_events(&kind, &data, &parts),
        });
    }
    Ok(entries)
}

fn opencode_events(kind: &str, data: &Value, parts: &[Value]) -> Vec<CanonicalEventKind> {
    let mut events = Vec::new();
    match kind {
        "user" => {
            let files = data["files"].as_array().map_or(0, Vec::len);
            events.push(user(&(text(data, "text") + &"\n[Attachment]".repeat(files))));
        }
        "assistant" => {
            for part in parts {
                match part["type"].as_str().unwrap_or_default() {
                    "reasoning" => {
                        events.push(CanonicalEventKind::Thinking { text: text(part, "text") });
                    }
                    "text" => {
                        events.push(CanonicalEventKind::AssistantMessage { text: text(part, "text") });
                    }
                    "tool" => {
                        let state = &part["state"];
                        let mut output = block_texts(&state["content"]);
                        if output.is_empty() {
                            output = text(&state["error"], "message");
                        }
                        let failed = state["status"] != "completed";
                        let (id, name) = (text(part, "id"), text(part, "name"));
                        events.extend(tool(&id, &name, state["input"].clone(), output, failed));
                    }
                    _ => {}
                }
            }
            let error = &data["error"];
            if error["type"] == "aborted" {
                events.push(interrupted());
            } else if let Some(message) = error["message"].as_str() {
                events.push(notice("error", message));
            }
        }
        _ => {}
    }
    without_empty(events)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AuthState;
    use prabu_core::{DbHandle, Project, Session, SessionStatus, Worktree};
    use prabu_pty::PtyManager;
    use std::io::Write;

    fn values(events: Vec<CanonicalEventKind>) -> Vec<Value> {
        events.into_iter().map(|event| serde_json::to_value(event).unwrap()).collect()
    }

    fn call(id: &str, name: &str, args: Value) -> Value {
        json!({ "type": "tool_call", "call_id": id, "tool_name": name, "args": args })
    }

    fn result(id: &str, name: &str, output: &str, is_error: bool) -> Value {
        json!({ "type": "tool_result", "call_id": id, "tool_name": name, "output": output, "is_error": is_error })
    }

    fn typed(text: &str) -> Value {
        json!({ "type": "user_message", "text": text, "terminal": true })
    }

    #[test]
    fn reads_codex() {
        let item = |item: Value| json!({ "type": "event_msg", "payload": { "type": "item_completed", "item": item } });
        let lines = [
            json!({ "type": "session_meta", "payload": { "id": "x" } }),
            json!({ "type": "response_item", "payload": { "type": "message", "role": "user", "content": [{ "type": "input_text", "text": "<environment_context>" }] } }),
            item(json!({ "type": "UserMessage", "content": [{ "type": "text", "text": "Fix it" }, { "type": "local_image", "path": "a.png" }] })),
            item(json!({ "type": "Reasoning", "summary_text": [] })),
            item(json!({ "type": "Reasoning", "summary_text": ["First", "Then"] })),
            item(json!({ "type": "CommandExecution", "id": "c1", "command": ["/bin/bash", "-lc", "make"], "status": "failed", "aggregated_output": "no\n", "exit_code": 2 })),
            item(json!({ "type": "FileChange", "id": "c2", "changes": { "/p/a.go": { "type": "add", "content": "" } }, "status": "completed" })),
            item(json!({ "type": "McpToolCall", "id": "c3", "server": "prabu", "tool": "read", "arguments": { "a": 1 }, "status": "completed", "result": { "content": [{ "type": "text", "text": "ok" }] } })),
            item(json!({ "type": "AgentMessage", "content": [{ "type": "Text", "text": "Done" }] })),
            json!({ "type": "event_msg", "payload": { "type": "task_complete", "last_agent_message": "Done" } }),
            json!({ "type": "event_msg", "payload": { "type": "task_complete", "error": { "message": "No credit" } } }),
            json!({ "type": "event_msg", "payload": { "type": "turn_aborted", "reason": "interrupted" } }),
        ];
        let events = values(lines.iter().flat_map(codex_events).collect());
        let expected = [
            typed("Fix it\n[Attachment]"),
            json!({ "type": "thinking", "text": "First\n\nThen" }),
            call("c1", "bash", json!({ "command": "make" })),
            result("c1", "bash", "no\n[exit code 2]", true),
            call("c2", "file_change", json!({ "changes": ["add /p/a.go"] })),
            result("c2", "file_change", "add /p/a.go", false),
            call("c3", "prabu/read", json!({ "a": 1 })),
            result("c3", "prabu/read", "ok", false),
            json!({ "type": "assistant_message", "text": "Done" }),
            json!({ "type": "system_notice", "level": "error", "text": "No credit" }),
            json!({ "type": "system_notice", "level": "info", "text": "Interrupted in the terminal." }),
        ];
        assert_eq!(events, expected);
    }

    #[test]
    fn reads_agy() {
        let lines = [
            json!({ "step_index": 0, "source": "USER_EXPLICIT", "type": "USER_INPUT", "content": "<USER_REQUEST>\nLook\n</USER_REQUEST>\n<ADDITIONAL_METADATA>\nThe time\n</ADDITIONAL_METADATA>" }),
            json!({ "step_index": 1, "source": "SYSTEM", "type": "SYSTEM_MESSAGE", "content": "hidden" }),
            json!({ "step_index": 2, "source": "MODEL", "type": "PLANNER_RESPONSE", "thinking": "Hm", "tool_calls": [
                { "name": "run_command", "args": { "CommandLine": "ls" } }, { "name": "view_file", "args": {} },
            ] }),
            json!({ "step_index": 3, "source": "MODEL", "type": "GENERIC", "exit_code": 1, "content": "Created At: x\nCompleted At: y\nCommand exited with code 1." }),
            json!({ "step_index": 4, "source": "MODEL", "type": "GENERIC", "content": "Created At: x\npackage main" }),
            json!({ "step_index": 5, "source": "MODEL", "type": "PLANNER_RESPONSE", "content": "Done" }),
        ];
        let mut open_calls = VecDeque::new();
        let events = lines.iter().flat_map(|line| agy_events(line, "c", &mut open_calls)).collect();
        let expected = [
            typed("Look"),
            json!({ "type": "thinking", "text": "Hm" }),
            call("c-2-0", "run_command", json!({ "CommandLine": "ls" })),
            call("c-2-1", "view_file", json!({})),
            result("c-2-0", "run_command", "Command exited with code 1.", true),
            result("c-2-1", "view_file", "package main", false),
            json!({ "type": "assistant_message", "text": "Done" }),
        ];
        assert_eq!(values(events), expected);
    }

    struct Desk {
        state: AppState,
        home: PathBuf,
        folder: PathBuf,
        _tmp: tempfile::TempDir,
    }

    /// Two sessions, "a" and "b", in the same folder.
    async fn desk(kind: AgentKind) -> Desk {
        let tmp = tempfile::tempdir().unwrap();
        let (home, folder) = (tmp.path().join("prefix/home"), tmp.path().join("project"));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&folder).unwrap();
        let state = AppState::new(
            DbHandle::open_in_memory().unwrap(),
            PtyManager::new(),
            AuthState::load_or_generate(None, Some("e".repeat(64)), "127.0.0.1".into()).unwrap(),
            tmp.path().join("data"),
            tmp.path().join("prefix"),
            tmp.path().join("web"),
            *b"com.prb.cc",
            "http://127.0.0.1:1".into(),
            None,
            3,
        );
        let (now, path) = (Utc::now(), folder.to_string_lossy().into_owned());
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
        for id in ["a", "b"] {
            let session = Session {
                id: id.into(),
                project_id: "p".into(),
                worktree_id: "w".into(),
                parent_session_id: None,
                handoff_from_session_id: None,
                title: id.into(),
                agent_kind: kind.clone(),
                provider: String::new(),
                model: String::new(),
                command: None,
                status: SessionStatus::Idle,
                unread: false,
                auto_approve: false,
                pty_id: None,
                created_at: now,
                updated_at: now,
            };
            state.db.insert_session(session).await.unwrap();
        }
        Desk { state, home, folder, _tmp: tmp }
    }

    impl Desk {
        /// The terminal gets the name of its session.
        async fn open(&self, session: &str, engine: Engine, script: &str) {
            let args = ["-c".to_string(), script.to_string()];
            self.state.pty.spawn(session.into(), "sh", &args, &self.folder, &[], 24, 80).unwrap();
            follow(&self.state, session, engine, session).await.unwrap();
        }

        async fn said(&self, session: &str) -> Vec<String> {
            sync(&self.state, session).await.unwrap();
            let events = self.state.db.list_events(session.into(), 50).await.unwrap();
            let text = |event: prabu_core::CanonicalEvent| {
                serde_json::to_value(event.payload).unwrap()["text"].as_str().unwrap().to_string()
            };
            events.into_iter().map(text).collect()
        }

        async fn setting(&self, key: &str) -> Option<String> {
            self.state.db.get_setting(key.into()).await.unwrap()
        }
    }

    fn write_codex(file: &Path, text: &str, at: DateTime<Utc>) {
        let line = json!({ "timestamp": at.to_rfc3339(), "type": "event_msg", "payload": {
            "type": "item_completed", "item": { "type": "UserMessage", "content": [{ "type": "text", "text": text }] },
        } });
        let mut file = std::fs::File::options().create(true).append(true).open(file).unwrap();
        writeln!(file, "{line}").unwrap();
    }

    #[tokio::test]
    async fn follows_the_files_a_terminal_has_open() {
        let desk = desk(AgentKind::CodexCli).await;
        let sessions = desk.home.join(".codex/sessions/2026/12/28");
        std::fs::create_dir_all(&sessions).unwrap();
        let id = |n: u32| format!("01a2bc87-b522-7fb0-bfee-6ce77523d15{n}");
        let file = |n: u32| sessions.join(format!("rollout-2026-12-28T12-02-20-{}.jsonl", id(n)));
        desk.state.db.set_setting("codex_sid:a".into(), id(1)).await.unwrap();
        write_codex(&file(1), "said in chat", Utc::now());
        write_codex(&file(2), "of another conversation", Utc::now() - chrono::Duration::hours(1));

        let script = format!("exec 3>>'{}'; echo ready; sleep 60", file(2).display());
        desk.open("a", Engine::Codex, &script).await;
        while desk.state.pty.snapshot("a").unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        write_codex(&file(1), "goes on", Utc::now());
        write_codex(&file(3), "of a terminal elsewhere", Utc::now());
        assert_eq!(desk.said("a").await, ["goes on"]);
        assert_eq!(desk.setting("codex_sid:a").await, Some(id(1)));

        write_codex(&file(2), "resumed there", Utc::now());
        assert_eq!(desk.said("a").await, ["goes on", "resumed there"]);
        assert_eq!(desk.setting("codex_sid:a").await, Some(id(2)), "chat goes on with it");

        write_codex(&file(2), "last words", Utc::now());
        desk.state.pty.kill("a").unwrap();
        assert_eq!(desk.said("a").await.len(), 3);
        write_codex(&file(2), "said in chat again", Utc::now());
        assert_eq!(desk.said("a").await, ["goes on", "resumed there", "last words"]);
    }

    #[tokio::test]
    async fn tells_opencode_terminals_in_one_folder_apart() {
        let desk = desk(AgentKind::OpenCodeAcp).await;
        let path = desk.home.join(".local/share/opencode");
        std::fs::create_dir_all(&path).unwrap();
        let database = Connection::open(path.join("opencode.db")).unwrap();
        database
            .execute_batch(
                "CREATE TABLE session_v2 (id, parent_id, directory, time_updated);
                 CREATE TABLE session_message (id, session_id, type, seq, time_created, data);
                 CREATE TABLE session_part (message_id, session_id, ordinal, data);",
            )
            .unwrap();
        let folder = desk.folder.to_string_lossy();
        let start = |id: &str| {
            let row = (id, &*folder, i64::MAX);
            database.execute("INSERT INTO session_v2 VALUES (?1, NULL, ?2, ?3)", row).unwrap();
        };
        let say = |id: &str, seq: i64, kind: &str, data: Value| {
            let row = (format!("{id}{seq}"), id, kind, seq, Utc::now().timestamp_millis(), data.to_string());
            database.execute("INSERT INTO session_message VALUES (?1, ?2, ?3, ?4, ?5, ?6)", row).unwrap();
        };
        let part = |id: &str, seq: i64, ordinal: i64, data: Value| {
            let row = (format!("{id}{seq}"), id, ordinal, data.to_string());
            database.execute("INSERT INTO session_part VALUES (?1, ?2, ?3, ?4)", row).unwrap();
        };
        start("old");
        say("old", 4, "user", json!({ "text": "said in chat" }));
        desk.state.db.set_setting("opencode_sid:b".into(), "old".into()).await.unwrap();

        desk.open("a", Engine::OpenCode, "sleep 60").await;
        desk.open("b", Engine::OpenCode, "sleep 60").await;
        start("run");
        say("run", 1, "user", json!({ "text": "of a script" }));
        assert!(desk.said("a").await.is_empty());
        // Further from the script's message than OpenCode ever needs.
        database.execute("UPDATE session_message SET time_created = time_created - 9000 WHERE session_id = 'run'", ()).unwrap();

        desk.state.pty.write("a", b"New one\r").unwrap();
        start("new");
        say("new", 1, "user", json!({ "text": "New one", "files": [] }));
        say("new", 2, "assistant", json!({ "time": { "created": 1 } }));
        part("new", 2, 0, json!({ "type": "text", "text": "Half" }));
        say("old", 5, "user", json!({ "text": "goes on" }));
        assert_eq!(desk.said("a").await, ["New one"], "without the unfinished answer");
        assert_eq!(desk.said("b").await, ["goes on"]);
        assert_eq!(desk.setting("opencode_sid:a").await.as_deref(), Some("new"));
        assert_eq!(desk.setting("opencode_sid:b").await.as_deref(), Some("old"));

        database.execute("UPDATE session_message SET data = ?1 WHERE id = 'new2'", [r#"{"time":{"completed":2}}"#]).unwrap();
        assert_eq!(desk.said("a").await, ["New one", "Half"]);
    }

    #[test]
    fn reads_opencode_answers() {
        let shell = json!({ "type": "tool", "id": "c1", "name": "shell", "state": {
            "status": "completed", "input": { "command": "ls" }, "content": [{ "type": "text", "text": "a.go" }],
        } });
        let failed = json!({ "type": "tool", "id": "c2", "name": "read", "state": {
            "status": "error", "input": {}, "error": { "message": "not found" },
        } });
        let parts = [json!({ "type": "reasoning", "text": "Hm" }), shell, failed, json!({ "type": "text", "text": "Done" })];
        let limit = json!({ "error": { "type": "provider.free-limit", "message": "Limit reached" } });
        let mut expected = vec![
            json!({ "type": "thinking", "text": "Hm" }),
            call("c1", "shell", json!({ "command": "ls" })),
            result("c1", "shell", "a.go", false),
            call("c2", "read", json!({})),
            result("c2", "read", "not found", true),
            json!({ "type": "assistant_message", "text": "Done" }),
            json!({ "type": "system_notice", "level": "error", "text": "Limit reached" }),
        ];
        assert_eq!(values(opencode_events("assistant", &limit, &parts)), expected);

        expected[6] = json!({ "type": "system_notice", "level": "info", "text": "Interrupted in the terminal." });
        let aborted = json!({ "error": { "type": "aborted", "message": "Step interrupted" } });
        assert_eq!(values(opencode_events("assistant", &aborted, &parts)), expected);
    }
}
