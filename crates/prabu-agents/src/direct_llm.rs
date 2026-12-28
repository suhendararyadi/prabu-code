use crate::{AgentStreamEvent, AgentTurnRequest, EventSender, ToolExecutor};
use anyhow::{anyhow, Context, Result};
use prabu_core::SessionStatus;
use reqwest::{Client, Method, RequestBuilder};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;
use uuid::Uuid;

pub fn tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "read_file",
            "description": "Read a UTF-8 text file inside the active Git worktree.",
            "parameters": {
                "type": "object",
                "properties": { "path": { "type": "string", "description": "Relative path from worktree root." } },
                "required": ["path"]
            }
        }),
        json!({
            "name": "write_file",
            "description": "Write or create a file inside the active Git worktree.",
            "parameters": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "content": { "type": "string" }
                },
                "required": ["path", "content"]
            }
        }),
        json!({
            "name": "edit_file",
            "description": "Replace an exact unique string inside a file.",
            "parameters": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "old_text": { "type": "string" },
                    "new_text": { "type": "string" }
                },
                "required": ["path", "old_text", "new_text"]
            }
        }),
        json!({
            "name": "list_files",
            "description": "List files and directories inside the active Git worktree.",
            "parameters": {
                "type": "object",
                "properties": { "max_depth": { "type": "integer", "default": 4 } }
            }
        }),
        json!({
            "name": "search_text",
            "description": "Search for a regex or literal string across files in the worktree.",
            "parameters": {
                "type": "object",
                "properties": { "query": { "type": "string" } },
                "required": ["query"]
            }
        }),
        json!({
            "name": "run_shell",
            "description": "Execute a shell command in the active worktree (subject to user approval).",
            "parameters": {
                "type": "object",
                "properties": { "command": { "type": "string" } },
                "required": ["command"]
            }
        }),
        json!({
            "name": "prabu_session_list",
            "description": "List all connected agent sessions in the current project.",
            "parameters": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "prabu_session_read",
            "description": "Read recent events from another connected session.",
            "parameters": {
                "type": "object",
                "properties": {
                    "session_id": { "type": "string" },
                    "limit": { "type": "integer", "default": 20 },
                    "messages_only": { "type": "boolean", "default": false },
                    "max_tool_chars": { "type": "integer", "default": 2000 }
                },
                "required": ["session_id"]
            }
        }),
        json!({
            "name": "prabu_spawn_worker",
            "description": "Spawn a parallel child worker agent session (optionally in a new isolated Git worktree).",
            "parameters": {
                "type": "object",
                "properties": {
                    "title": { "type": "string" },
                    "agent_kind": { "type": "string", "description": "direct_llm | open_code_acp | claude_bridge | agy_cli | codex_cli | kilo_cli | qwen_cli | kimi_cli | minimax_cli | deepseek_cli | openclaw_cli | hermes_cli | zcode_cli | pty_terminal" },
                    "provider": { "type": "string" },
                    "model": { "type": "string" },
                    "branch": { "type": "string" },
                    "create_worktree": { "type": "boolean", "default": true },
                    "task_prompt": { "type": "string" }
                },
                "required": ["title", "task_prompt"]
            }
        }),
        json!({
            "name": "prabu_handoff",
            "description": "Hand off the current task with a structured Context Packet to another agent/model.",
            "parameters": {
                "type": "object",
                "properties": {
                    "target_agent_kind": { "type": "string" },
                    "target_provider": { "type": "string" },
                    "target_model": { "type": "string" },
                    "goal": { "type": "string" },
                    "summary": { "type": "string" },
                    "decisions": { "type": "array", "items": { "type": "string" } },
                    "next_instructions": { "type": "string" },
                    "include_diff": { "type": "boolean", "default": true }
                },
                "required": ["target_agent_kind", "goal", "summary", "next_instructions"]
            }
        }),
        json!({
            "name": "prabu_send_message",
            "description": "Send a coordination message to another agent session.",
            "parameters": {
                "type": "object",
                "properties": {
                    "to_session_id": { "type": "string" },
                    "content": { "type": "string" }
                },
                "required": ["to_session_id", "content"]
            }
        }),
        json!({
            "name": "prabu_wait",
            "description": "Wait until child/target sessions finish or need approval.",
            "parameters": {
                "type": "object",
                "properties": {
                    "session_ids": { "type": "array", "items": { "type": "string" } },
                    "timeout_secs": { "type": "integer", "default": 120 }
                },
                "required": ["session_ids"]
            }
        }),
        json!({
            "name": "prabu_board_read",
            "description": "Read a shared Markdown document from .prabu/context/ (PLAN.md, DECISIONS.md, BOARD.md).",
            "parameters": {
                "type": "object",
                "properties": { "name": { "type": "string" } },
                "required": ["name"]
            }
        }),
        json!({
            "name": "prabu_board_write",
            "description": "Write or update a shared Markdown document in .prabu/context/.",
            "parameters": {
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "content": { "type": "string" }
                },
                "required": ["name", "content"]
            }
        }),
        json!({
            "name": "prabu_process_list",
            "description": "List the running agents, terminals and servers with their ports, folder and the session that started them. Servers outlive the turn that started them, so look here before you start one.",
            "parameters": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "prabu_process_stop",
            "description": "Stop a server or other background program of this project, with everything it started (subject to user approval).",
            "parameters": {
                "type": "object",
                "properties": {
                    "pid": { "type": "integer" },
                    "started": { "type": "integer", "description": "From prabu_process_list" }
                },
                "required": ["pid", "started"]
            }
        }),
    ]
}

#[derive(Debug, Clone)]
struct LlmToolCall {
    id: String,
    name: String,
    args: Value,
}

#[derive(Debug, Clone, Default)]
struct LlmResponse {
    thinking: String,
    text: String,
    tool_calls: Vec<LlmToolCall>,
    /// The answer in the provider's own format. It goes back unchanged after tool calls,
    /// because reasoning models need their (often encrypted) reasoning again.
    raw: Vec<Value>,
    cut_off: bool,
}

struct ToolOutput {
    call: LlmToolCall,
    output: String,
    is_error: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Provider {
    Anthropic,
    Gemini,
    OpenAi,
    OpenRouter,
    Ollama,
    Mock,
}

impl Provider {
    pub(crate) fn parse(name: &str) -> Self {
        match name.to_ascii_lowercase().as_str() {
            "anthropic" | "claude" => Self::Anthropic,
            "gemini" | "google" => Self::Gemini,
            "openrouter" => Self::OpenRouter,
            "ollama" => Self::Ollama,
            "mock" => Self::Mock,
            _ => Self::OpenAi,
        }
    }

    pub(crate) fn default_model(self) -> &'static str {
        match self {
            Self::Anthropic => "claude-sonnet-5-6",
            Self::Gemini => "gemini-3.8-flash",
            Self::OpenAi => "gpt-4.1-mini",
            Self::OpenRouter => "deepseek/deepseek-chat",
            Self::Ollama => "qwen2.5-coder:7b",
            Self::Mock => "mock",
        }
    }

    fn setting_names(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Anthropic => ("ANTHROPIC_API_KEY", "ANTHROPIC_BASE_URL", "https://api.anthropic.com"),
            Self::Gemini => {
                ("GEMINI_API_KEY", "GEMINI_BASE_URL", "https://generativelanguage.googleapis.com")
            }
            Self::OpenAi => ("OPENAI_API_KEY", "OPENAI_BASE_URL", "https://api.openai.com"),
            Self::OpenRouter => {
                ("OPENROUTER_API_KEY", "OPENROUTER_BASE_URL", "https://openrouter.ai/api")
            }
            Self::Ollama | Self::Mock => ("OLLAMA_API_KEY", "OLLAMA_HOST", "http://127.0.0.1:11434"),
        }
    }

    fn base_url(self, secrets: &HashMap<String, String>) -> String {
        let (_, name, default) = self.setting_names();
        let url = secrets.get(name).map(|s| s.trim()).filter(|s| !s.is_empty()).unwrap_or(default);
        let url = url.trim_end_matches('/').trim_end_matches("/v1");
        if url.contains("://") {
            url.into()
        } else {
            format!("http://{url}")
        }
    }

    /// A request to `path` with the provider's own way to sign in.
    pub(crate) fn request(
        self,
        client: &Client,
        method: Method,
        path: &str,
        secrets: &HashMap<String, String>,
    ) -> Result<RequestBuilder> {
        let (name, ..) = self.setting_names();
        let key = secrets.get(name).map(|s| s.trim()).unwrap_or_default();
        if key.is_empty() && self != Self::Ollama {
            return Err(anyhow!("{name} is not configured. Add it in Settings -> API keys."));
        }
        let request = client.request(method, format!("{}{path}", self.base_url(secrets)));
        Ok(match self {
            Self::Anthropic => {
                request.header("x-api-key", key).header("anthropic-version", "2023-06-01")
            }
            Self::Gemini => request.header("x-goog-api-key", key),
            _ if key.is_empty() => request,
            _ => request.bearer_auth(key),
        })
    }

    /// Chat messages in the format of the provider.
    fn first_messages(self, req: &AgentTurnRequest, system_prompt: &str) -> Vec<Value> {
        let message = |role: &str, text: &str| match self {
            Self::Gemini => {
                let role = if role == "assistant" { "model" } else { role };
                json!({ "role": role, "parts": [{ "text": text }] })
            }
            _ => json!({ "role": role, "content": text }),
        };
        let system = matches!(self, Self::OpenRouter | Self::Ollama)
            .then(|| message("system", system_prompt));
        let history = req.history.iter().map(|h| message(&h.role, &h.text));
        system.into_iter().chain(history).chain([message("user", &req.prompt)]).collect()
    }

    fn tool_results(self, outputs: &[ToolOutput]) -> Vec<Value> {
        match self {
            Self::Anthropic => {
                let blocks: Vec<Value> = outputs
                    .iter()
                    .map(|o| {
                        json!({
                            "type": "tool_result",
                            "tool_use_id": o.call.id,
                            "content": o.output,
                            "is_error": o.is_error
                        })
                    })
                    .collect();
                vec![json!({ "role": "user", "content": blocks })]
            }
            Self::Gemini => {
                let parts: Vec<Value> = outputs
                    .iter()
                    .map(|o| {
                        json!({ "functionResponse": {
                            "id": o.call.id,
                            "name": o.call.name,
                            "response": { "output": o.output, "is_error": o.is_error }
                        } })
                    })
                    .collect();
                vec![json!({ "role": "user", "parts": parts })]
            }
            Self::OpenAi => outputs
                .iter()
                .map(|o| {
                    json!({
                        "type": "function_call_output",
                        "call_id": o.call.id,
                        "output": o.output
                    })
                })
                .collect(),
            _ => outputs
                .iter()
                .map(|o| json!({ "role": "tool", "tool_call_id": o.call.id, "content": o.output }))
                .collect(),
        }
    }
}

pub async fn run_direct_llm_turn(
    req: &AgentTurnRequest,
    events: EventSender,
    executor: Arc<dyn ToolExecutor>,
    mut cancel: watch::Receiver<bool>,
) -> Result<()> {
    let provider = Provider::parse(&req.provider);
    let max_turns = req.max_turns.clamp(1, 32);
    // Models can think for minutes before they answer.
    let client = Client::builder().timeout(Duration::from_secs(600)).build()?;

    let _ = events.send(AgentStreamEvent::Status(SessionStatus::Working));

    let system_prompt = if req.system_preamble.trim().is_empty() {
        crate::build_default_system_prompt(&req.session_id, &req.worktree_path)
    } else {
        req.system_preamble.clone()
    };
    let mut messages = provider.first_messages(req, &system_prompt);
    let notice = |text: String| {
        let _ = events.send(AgentStreamEvent::Notice { level: "warn".into(), text });
    };

    for turn_idx in 0..max_turns {
        let answer = async {
            match provider {
                Provider::Anthropic => call_anthropic(&client, req, &system_prompt, &messages).await,
                Provider::Gemini => call_gemini(&client, req, &system_prompt, &messages).await,
                Provider::OpenAi => call_openai(&client, req, &system_prompt, &messages).await,
                Provider::OpenRouter | Provider::Ollama => {
                    call_chat_completions(&client, provider, req, &messages).await
                }
                Provider::Mock => Ok(call_mock(turn_idx, &req.prompt)),
            }
        };
        let resp = tokio::select! {
            _ = cancelled(&mut cancel) => return Err(anyhow!("turn cancelled by user")),
            resp = answer => resp?,
        };

        if !resp.thinking.is_empty() {
            let _ = events.send(AgentStreamEvent::Thinking(resp.thinking));
        }
        if !resp.text.is_empty() {
            let _ = events.send(AgentStreamEvent::Text(resp.text));
        }
        if resp.cut_off {
            // A tool call at the end may be incomplete, so none is run.
            notice("The model stopped at its length limit before it was finished.".into());
        }
        if resp.tool_calls.is_empty() || resp.cut_off {
            let _ = events.send(AgentStreamEvent::Status(SessionStatus::Done));
            let _ = events.send(AgentStreamEvent::Finished);
            return Ok(());
        }

        let mut outputs = Vec::new();
        for call in resp.tool_calls {
            if *cancel.borrow() {
                return Err(anyhow!("turn cancelled by user"));
            }
            let _ = events.send(AgentStreamEvent::ToolCall {
                call_id: call.id.clone(),
                tool_name: call.name.clone(),
                args: call.args.clone(),
            });
            let res = executor
                .execute_tool(&req.session_id, &call.name, call.args.clone(), cancel.clone())
                .await;
            let _ = events.send(AgentStreamEvent::ToolResult {
                call_id: call.id.clone(),
                tool_name: call.name.clone(),
                output: res.output.clone(),
                is_error: res.is_error,
            });
            outputs.push(ToolOutput { call, output: res.output, is_error: res.is_error });
        }
        messages.extend(resp.raw);
        messages.extend(provider.tool_results(&outputs));
    }

    notice(format!("Reached max tool-calling turns ({max_turns})."));
    let _ = events.send(AgentStreamEvent::Status(SessionStatus::Done));
    let _ = events.send(AgentStreamEvent::Finished);
    Ok(())
}

/// Ends when the turn is cancelled, and never when nobody can cancel it any more.
async fn cancelled(cancel: &mut watch::Receiver<bool>) {
    if cancel.wait_for(|c| *c).await.is_err() {
        std::future::pending::<()>().await;
    }
}

fn call_mock(turn_idx: usize, prompt: &str) -> LlmResponse {
    if turn_idx == 0 && prompt.contains("TEST_TOOL:") {
        return LlmResponse {
            thinking: "Mock planner inspecting workspace board.".into(),
            text: "Checking the shared board first.".into(),
            tool_calls: vec![LlmToolCall {
                id: "mock-call-1".into(),
                name: "prabu_board_read".into(),
                args: json!({ "name": "BOARD.md" }),
            }],
            ..LlmResponse::default()
        };
    }
    LlmResponse {
        thinking: "Mock synthesis complete.".into(),
        text: format!("Mock response for: {}", prompt.chars().take(120).collect::<String>()),
        ..LlmResponse::default()
    }
}

fn text_of(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

fn items(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn parse_args(raw: &Value) -> Value {
    raw.as_str().and_then(|s| serde_json::from_str(s).ok()).unwrap_or_else(|| json!({}))
}

fn chosen_model(provider: Provider, req: &AgentTurnRequest) -> &str {
    match req.model.trim() {
        "" => provider.default_model(),
        model => model,
    }
}

/// Sends a request and returns the JSON answer, or the provider's own error message.
pub(crate) async fn fetch_json(provider: Provider, request: RequestBuilder) -> Result<Value> {
    let resp = request.send().await.with_context(|| format!("could not reach {provider:?}"))?;
    let status = resp.status();
    let body = resp.text().await?;
    let json: Value = serde_json::from_str(&body).unwrap_or_default();
    if !status.is_success() {
        let message = json["error"]["message"].as_str().or(json["error"].as_str());
        let message = message.map_or_else(|| body.chars().take(300).collect(), String::from);
        return Err(anyhow!("{provider:?} API error ({status}): {message}"));
    }
    if json.is_null() {
        return Err(anyhow!("{provider:?} sent an answer that is not JSON"));
    }
    Ok(json)
}

async fn call_anthropic(
    client: &Client,
    req: &AgentTurnRequest,
    system_prompt: &str,
    messages: &[Value],
) -> Result<LlmResponse> {
    let tools: Vec<Value> = tool_definitions()
        .iter()
        .map(|t| {
            json!({
                "name": t["name"],
                "description": t["description"],
                "input_schema": t["parameters"]
            })
        })
        .collect();
    let mut body = json!({
        "model": chosen_model(Provider::Anthropic, req),
        "max_tokens": 16000,
        "system": system_prompt,
        "messages": messages,
        "tools": tools
    });
    if let Some(effort) = req.option("effort") {
        body["output_config"] = json!({ "effort": effort });
    }
    let request =
        Provider::Anthropic.request(client, Method::POST, "/v1/messages", &req.secrets)?;
    let json = fetch_json(Provider::Anthropic, request.json(&body)).await?;
    if json["stop_reason"] == "refusal" {
        return Err(anyhow!("Claude declined to answer this request."));
    }

    let mut out = LlmResponse {
        raw: vec![json!({ "role": "assistant", "content": json["content"] })],
        cut_off: json["stop_reason"] == "max_tokens",
        ..LlmResponse::default()
    };
    for block in items(&json["content"]) {
        match block["type"].as_str().unwrap_or_default() {
            "thinking" => out.thinking.push_str(&text_of(&block["thinking"])),
            "text" => out.text.push_str(&text_of(&block["text"])),
            "tool_use" => out.tool_calls.push(LlmToolCall {
                id: text_of(&block["id"]),
                name: text_of(&block["name"]),
                args: block["input"].clone(),
            }),
            _ => {}
        }
    }
    Ok(out)
}

async fn call_gemini(
    client: &Client,
    req: &AgentTurnRequest,
    system_prompt: &str,
    contents: &[Value],
) -> Result<LlmResponse> {
    let mut body = json!({
        "systemInstruction": { "parts": [{ "text": system_prompt }] },
        "contents": contents,
        "tools": [{ "functionDeclarations": tool_definitions() }]
    });
    if let Some(effort) = req.option("effort") {
        body["generationConfig"] = json!({ "thinkingConfig": { "thinkingLevel": effort } });
    }
    let model = chosen_model(Provider::Gemini, req);
    let path = format!("/v1beta/models/{model}:generateContent");
    let request = Provider::Gemini.request(client, Method::POST, &path, &req.secrets)?;
    let json = fetch_json(Provider::Gemini, request.json(&body)).await?;

    let candidate = &json["candidates"][0];
    let mut content = candidate["content"].clone();
    let mut out = LlmResponse {
        cut_off: candidate["finishReason"] == "MAX_TOKENS",
        ..LlmResponse::default()
    };
    for part in content["parts"].as_array_mut().into_iter().flatten() {
        let text = text_of(&part["text"]);
        if part["thought"] == true {
            out.thinking.push_str(&text);
        } else {
            out.text.push_str(&text);
        }
        if let Some(call) = part.get_mut("functionCall") {
            if !call["id"].is_string() {
                call["id"] = json!(format!("gem-{}", Uuid::new_v4().simple()));
            }
            let args = Some(call["args"].clone()).filter(Value::is_object);
            out.tool_calls.push(LlmToolCall {
                id: text_of(&call["id"]),
                name: text_of(&call["name"]),
                args: args.unwrap_or_else(|| json!({})),
            });
        }
    }
    out.raw = vec![content];
    Ok(out)
}

/// OpenAI's Responses API. Its older chat API has no tools for models that reason.
async fn call_openai(
    client: &Client,
    req: &AgentTurnRequest,
    system_prompt: &str,
    input: &[Value],
) -> Result<LlmResponse> {
    let tools: Vec<Value> = tool_definitions()
        .into_iter()
        .map(|mut t| {
            t["type"] = json!("function");
            t["strict"] = json!(false);
            t
        })
        .collect();
    let mut body = json!({
        "model": chosen_model(Provider::OpenAi, req),
        "instructions": system_prompt,
        "input": input,
        "tools": tools,
        "store": false
    });
    if let Some(effort) = req.option("effort") {
        body["reasoning"] = json!({ "effort": effort });
    }
    let request = Provider::OpenAi.request(client, Method::POST, "/v1/responses", &req.secrets)?;
    let json = fetch_json(Provider::OpenAi, request.json(&body)).await?;
    if let Some(message) = json["error"]["message"].as_str() {
        return Err(anyhow!("OpenAi API error: {message}"));
    }

    let mut out = LlmResponse {
        raw: items(&json["output"]).cloned().collect(),
        cut_off: json["status"] == "incomplete",
        ..LlmResponse::default()
    };
    for item in items(&json["output"]) {
        match item["type"].as_str().unwrap_or_default() {
            "reasoning" => {
                items(&item["summary"]).for_each(|s| out.thinking.push_str(&text_of(&s["text"])))
            }
            "message" => {
                for part in items(&item["content"]) {
                    out.text.push_str(&text_of(&part["text"]));
                    out.text.push_str(&text_of(&part["refusal"]));
                }
            }
            "function_call" => out.tool_calls.push(LlmToolCall {
                id: text_of(&item["call_id"]),
                name: text_of(&item["name"]),
                args: parse_args(&item["arguments"]),
            }),
            _ => {}
        }
    }
    Ok(out)
}

/// OpenRouter and Ollama.
async fn call_chat_completions(
    client: &Client,
    provider: Provider,
    req: &AgentTurnRequest,
    messages: &[Value],
) -> Result<LlmResponse> {
    let tools: Vec<Value> = tool_definitions()
        .into_iter()
        .map(|t| json!({ "type": "function", "function": t }))
        .collect();
    let mut body = json!({
        "model": chosen_model(provider, req),
        "messages": messages,
        "tools": tools
    });
    if let Some(effort) = req.option("effort") {
        body["reasoning"] = json!({ "effort": effort });
    }
    let request = provider.request(client, Method::POST, "/v1/chat/completions", &req.secrets)?;
    let json = fetch_json(provider, request.json(&body)).await?;
    let message = json
        .pointer("/choices/0/message")
        .ok_or_else(|| anyhow!("invalid response from {provider:?}: {json}"))?;

    let mut raw = json!({ "role": "assistant", "content": message["content"] });
    for field in ["tool_calls", "reasoning_details"] {
        if message[field].is_array() {
            raw[field] = message[field].clone();
        }
    }
    let thinking = message["reasoning_content"].as_str().or(message["reasoning"].as_str());
    Ok(LlmResponse {
        thinking: thinking.unwrap_or_default().into(),
        text: text_of(&message["content"]),
        tool_calls: items(&message["tool_calls"])
            .map(|call| LlmToolCall {
                id: text_of(&call["id"]),
                name: text_of(&call["function"]["name"]),
                args: parse_args(&call["function"]["arguments"]),
            })
            .collect(),
        raw: vec![raw],
        cut_off: json["choices"][0]["finish_reason"] == "length",
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::ToolExecutionResult;
    use async_trait::async_trait;
    use std::path::PathBuf;
    use std::sync::Mutex;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::sync::mpsc;

    /// Answers each request with the next reply and keeps the bodies it was sent.
    pub(crate) struct Server {
        pub(crate) url: String,
        bodies: Arc<Mutex<Vec<Value>>>,
    }

    impl Server {
        pub(crate) async fn start(replies: Vec<Value>) -> Self {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let bodies = Arc::new(Mutex::new(vec![]));
            let seen = bodies.clone();
            tokio::spawn(async move {
                for reply in replies {
                    let (stream, _) = listener.accept().await.unwrap();
                    let mut stream = BufReader::new(stream);
                    let mut length = 0;
                    loop {
                        let mut line = String::new();
                        stream.read_line(&mut line).await.unwrap();
                        let line = line.trim().to_ascii_lowercase();
                        if let Some(value) = line.strip_prefix("content-length:") {
                            length = value.trim().parse().unwrap();
                        }
                        if line.is_empty() {
                            break;
                        }
                    }
                    let mut body = vec![0; length];
                    stream.read_exact(&mut body).await.unwrap();
                    seen.lock().unwrap().push(serde_json::from_slice(&body).unwrap_or_default());
                    let reply = reply.to_string();
                    let head = "HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-length:";
                    let answer = format!("{head} {}\r\n\r\n{reply}", reply.len());
                    stream.write_all(answer.as_bytes()).await.unwrap();
                }
            });
            Self { url, bodies }
        }
    }

    struct MockExec;
    #[async_trait]
    impl ToolExecutor for MockExec {
        async fn execute_tool(
            &self,
            _sid: &str,
            name: &str,
            _args: Value,
            _cancel: watch::Receiver<bool>,
        ) -> ToolExecutionResult {
            assert_eq!(name, "prabu_board_read");
            ToolExecutionResult {
                output: "# Shared Board\nTask A ready".into(),
                is_error: false,
            }
        }
        async fn request_permission(
            &self,
            _sid: &str,
            _name: &str,
            _summary: &str,
            _args: Value,
            _cancel: watch::Receiver<bool>,
        ) -> bool {
            true
        }
    }

    fn request(provider: &str, model: &str, secrets: HashMap<String, String>) -> AgentTurnRequest {
        AgentTurnRequest {
            session_id: "s1".into(),
            project_id: "p1".into(),
            worktree_path: PathBuf::from("/tmp"),
            project_root: PathBuf::from("/tmp"),
            prompt: "TEST_TOOL: check board".into(),
            provider: provider.into(),
            model: model.into(),
            command: None,
            system_preamble: String::new(),
            secrets,
            prefix_dir: None,
            extra_env: vec![],
            daemon_url: "http://127.0.0.1:1".into(),
            daemon_token: "tok".into(),
            prabu_ctl_path: None,
            auto_approve: true,
            history: vec![],
            max_turns: 4,
            resume_session_id: None,
            options: vec![("effort".into(), "high".into())],
        }
    }

    /// Runs a turn with one tool call. Returns the answer and the two request bodies.
    async fn turn_with_tool(provider: &str, name: &str, replies: Vec<Value>) -> (String, Vec<Value>) {
        let server = Server::start(replies).await;
        let secrets = HashMap::from([
            (format!("{name}_API_KEY"), "key".to_string()),
            (format!("{name}_BASE_URL"), server.url.clone()),
        ]);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (_cancel, cancel) = watch::channel(false);
        let req = request(provider, "some-model", secrets);
        run_direct_llm_turn(&req, tx, Arc::new(MockExec), cancel).await.unwrap();
        let mut text = String::new();
        while let Ok(event) = rx.try_recv() {
            if let AgentStreamEvent::Text(t) = event {
                text.push_str(&t);
            }
        }
        let bodies = server.bodies.lock().unwrap().clone();
        (text, bodies)
    }

    #[tokio::test]
    async fn anthropic_gets_its_thinking_back_after_a_tool_call() {
        let content = json!([
            { "type": "thinking", "thinking": "", "signature": "sig" },
            { "type": "tool_use", "id": "t1", "name": "prabu_board_read", "input": { "name": "BOARD.md" } }
        ]);
        let (text, bodies) = turn_with_tool("anthropic", "ANTHROPIC", vec![
            json!({ "stop_reason": "tool_use", "content": content }),
            json!({ "stop_reason": "end_turn", "content": [{ "type": "text", "text": "ok" }] }),
        ])
        .await;
        assert_eq!(text, "ok");
        assert_eq!(bodies[0]["output_config"]["effort"], "high");
        assert_eq!(bodies[1]["messages"][1]["content"], content);
        assert_eq!(bodies[1]["messages"][2]["content"][0]["tool_use_id"], "t1");
    }

    #[tokio::test]
    async fn gemini_gets_its_thought_signature_and_call_id_back() {
        let content = json!({ "role": "model", "parts": [{
            "thoughtSignature": "sig",
            "functionCall": { "id": "g1", "name": "prabu_board_read", "args": { "name": "BOARD.md" } }
        }] });
        let (text, bodies) = turn_with_tool("gemini", "GEMINI", vec![
            json!({ "candidates": [{ "content": content }] }),
            json!({ "candidates": [{ "content": { "role": "model", "parts": [{ "text": "ok" }] } }] }),
        ])
        .await;
        assert_eq!(text, "ok");
        assert_eq!(bodies[0]["generationConfig"]["thinkingConfig"]["thinkingLevel"], "high");
        assert_eq!(bodies[1]["contents"][1], content);
        assert_eq!(bodies[1]["contents"][2]["parts"][0]["functionResponse"]["id"], "g1");
    }

    #[tokio::test]
    async fn openai_gets_its_reasoning_items_back() {
        let reasoning = json!({ "type": "reasoning", "id": "rs", "summary": [], "encrypted_content": "x" });
        let call = json!({ "type": "function_call", "id": "fc", "call_id": "c1",
            "name": "prabu_board_read", "arguments": "{\"name\":\"BOARD.md\"}" });
        let (text, bodies) = turn_with_tool("openai", "OPENAI", vec![
            json!({ "status": "completed", "error": null, "output": [reasoning, call] }),
            json!({ "status": "completed", "error": null, "output": [
                { "type": "message", "content": [{ "type": "output_text", "text": "ok" }] }
            ] }),
        ])
        .await;
        assert_eq!(text, "ok");
        assert_eq!(bodies[0]["reasoning"]["effort"], "high");
        assert_eq!(bodies[0]["store"], false);
        let input = bodies[1]["input"].as_array().unwrap();
        assert_eq!(input[1..3], [reasoning, call]);
        assert_eq!(input[3]["type"], "function_call_output");
        assert_eq!(input[3]["call_id"], "c1");
    }

    #[tokio::test]
    async fn openrouter_gets_its_reasoning_details_back() {
        let details = json!([{ "type": "reasoning.encrypted", "data": "x" }]);
        let message = json!({ "role": "assistant", "content": null, "reasoning_details": details,
            "tool_calls": [{ "id": "c1", "type": "function",
                "function": { "name": "prabu_board_read", "arguments": "{}" } }] });
        let (text, bodies) = turn_with_tool("openrouter", "OPENROUTER", vec![
            json!({ "choices": [{ "finish_reason": "tool_calls", "message": message }] }),
            json!({ "choices": [{ "finish_reason": "stop", "message": { "content": "ok" } }] }),
        ])
        .await;
        assert_eq!(text, "ok");
        assert_eq!(bodies[0]["reasoning"]["effort"], "high");
        assert_eq!(bodies[0]["messages"][0]["role"], "system");
        assert_eq!(bodies[1]["messages"][2], message);
        assert_eq!(bodies[1]["messages"][3]["tool_call_id"], "c1");
    }

    #[tokio::test]
    async fn an_incomplete_tool_call_is_not_run() {
        let server = Server::start(vec![json!({ "stop_reason": "max_tokens", "content": [
            { "type": "tool_use", "id": "t1", "name": "run_shell", "input": {} }
        ] })])
        .await;
        let secrets = HashMap::from([
            ("ANTHROPIC_API_KEY".to_string(), "key".to_string()),
            ("ANTHROPIC_BASE_URL".to_string(), server.url.clone()),
        ]);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (_cancel, cancel) = watch::channel(false);
        let req = request("anthropic", "", secrets);
        run_direct_llm_turn(&req, tx, Arc::new(MockExec), cancel).await.unwrap();
        let mut notices = 0;
        while let Ok(event) = rx.try_recv() {
            assert!(!matches!(event, AgentStreamEvent::ToolCall { .. }));
            notices += matches!(event, AgentStreamEvent::Notice { .. }) as usize;
        }
        assert_eq!(notices, 1);
    }

    #[tokio::test]
    async fn direct_llm_mock_executes_tool_loop() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (_ctx, crx) = watch::channel(false);
        let req = request("mock", "mock-v1", HashMap::new());
        run_direct_llm_turn(&req, tx, Arc::new(MockExec), crx)
            .await
            .unwrap();
        let mut saw_tool_call = false;
        let mut saw_tool_res = false;
        let mut saw_done = false;
        while let Ok(ev) = rx.try_recv() {
            match ev {
                AgentStreamEvent::ToolCall { tool_name, .. } if tool_name == "prabu_board_read" => {
                    saw_tool_call = true;
                }
                AgentStreamEvent::ToolResult { output, .. } if output.contains("Task A ready") => {
                    saw_tool_res = true;
                }
                AgentStreamEvent::Finished => saw_done = true,
                _ => {}
            }
        }
        assert!(saw_tool_call && saw_tool_res && saw_done);
    }
}
