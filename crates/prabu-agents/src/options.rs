//! One description of what can be chosen for an agent, whichever engine runs it.

use crate::acp::{AcpConfigOption, AcpSessionInfo};
use crate::claude_cli::{resolve_claude_binary, set_claude_env};
use crate::codex_cli::{resolve_codex_binary, set_codex_env};
use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

const LIST_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct EngineOptions {
    pub provider: Option<OptionList>,
    pub model: Option<OptionList>,
    pub effort: Option<OptionList>,
    pub mode: Option<OptionList>,
    pub other: Vec<OptionList>,
    /// Why something cannot be chosen here, shown to the user.
    pub notice: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OptionList {
    pub id: String,
    pub name: String,
    pub current: String,
    pub choices: Vec<OptionChoice>,
}

/// An empty `value` leaves the choice to the engine.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OptionChoice {
    pub value: String,
    pub name: String,
    pub description: String,
    pub group: String,
    /// What to show once chosen, when `name` alone does not say it.
    pub label: String,
    /// Older models, listed after the main ones.
    pub more: bool,
    /// The full model id behind an alias.
    pub resolved: String,
    /// Effort levels of this model. `None` when the engine reports them separately.
    pub efforts: Option<Vec<String>>,
}

impl OptionChoice {
    pub fn new(value: &str, name: &str, description: &str) -> Self {
        Self {
            value: value.into(),
            name: name.into(),
            description: description.into(),
            ..Self::default()
        }
    }
}

impl OptionList {
    pub fn new(id: &str, name: &str, current: &str, choices: Vec<OptionChoice>) -> Self {
        Self { id: id.into(), name: name.into(), current: current.into(), choices }
    }

    pub fn offers(&self, value: &str) -> bool {
        self.choices.iter().any(|c| c.value == value)
    }

    fn find(&self, model: &str) -> Option<&OptionChoice> {
        self.choices.iter().find(|c| c.value == model).or_else(|| {
            // Engines report the full id after a turn, also when an alias was chosen.
            let mut resolved = self.choices.iter().filter(|c| c.resolved == model);
            resolved.clone().find(|c| !c.value.is_empty()).or_else(|| resolved.next())
        })
    }
}

impl EngineOptions {
    /// Marks `model` and `effort` as chosen and lists the effort levels of that model.
    pub fn select(&mut self, model: &str, effort: &str) {
        let Some(models) = &mut self.model else {
            return;
        };
        let chosen = match models.find(model) {
            Some(choice) => choice.clone(),
            None => {
                let custom = OptionChoice {
                    efforts: models.choices.first().and_then(|c| c.efforts.clone()),
                    ..OptionChoice::new(model, model, "")
                };
                models.choices.push(custom.clone());
                custom
            }
        };
        models.current = chosen.value;

        let Some(levels) = chosen.efforts else {
            if let Some(efforts) = self.effort.as_mut().filter(|e| e.offers(effort)) {
                efforts.current = effort.into();
            }
            return;
        };
        self.effort = (!levels.is_empty()).then(|| {
            let mut choices = vec![OptionChoice::new("", "Default", "Chosen by the model")];
            choices.extend(levels.iter().map(|l| OptionChoice::new(l, &effort_name(l), "")));
            let current = if levels.iter().any(|l| l == effort) { effort } else { "" };
            OptionList::new("effort", "Effort", current, choices)
        });
    }

    pub fn from_acp(info: &AcpSessionInfo) -> Self {
        let mut out = Self::default();
        for option in &info.config_options {
            if option.options.is_empty() {
                continue;
            }
            let list = OptionList {
                id: option.id.clone(),
                name: option.name.clone(),
                current: option.current_value.clone(),
                choices: option
                    .options
                    .iter()
                    .map(|c| OptionChoice {
                        group: c.group.clone(),
                        ..OptionChoice::new(&c.value, &c.name, &c.description)
                    })
                    .collect(),
            };
            let slot = match AcpRole::of(option) {
                AcpRole::Model => &mut out.model,
                AcpRole::Effort => &mut out.effort,
                AcpRole::Mode => &mut out.mode,
                AcpRole::Other => {
                    out.other.push(list);
                    continue;
                }
            };
            if slot.is_none() {
                *slot = Some(list);
            } else {
                out.other.push(list);
            }
        }
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AcpRole {
    Model,
    Effort,
    Mode,
    Other,
}

impl AcpRole {
    fn of(option: &AcpConfigOption) -> Self {
        let is = |name: &str| option.category == name || option.id == name;
        if is("model") {
            Self::Model
        } else if is("thought_level") || is("effort") || is("reasoning_effort") {
            Self::Effort
        } else if is("mode") {
            Self::Mode
        } else {
            Self::Other
        }
    }
}

/// The agent's own id for `"model"`, `"effort"` or `"mode"`; other ids are the agent's already.
pub fn acp_option_id<'a>(options: &'a [AcpConfigOption], name: &'a str) -> Option<&'a str> {
    let role = match name {
        "model" => AcpRole::Model,
        "effort" => AcpRole::Effort,
        "mode" => AcpRole::Mode,
        _ => return options.iter().find(|o| o.id == name).map(|o| o.id.as_str()),
    };
    options.iter().find(|o| AcpRole::of(o) == role).map(|o| o.id.as_str())
}

pub fn effort_name(level: &str) -> String {
    match level {
        "none" => "Off".into(),
        "xhigh" => "Extra high".into(),
        _ => {
            let mut chars = level.chars();
            chars.next().map_or(String::new(), |c| c.to_uppercase().chain(chars).collect())
        }
    }
}

/// A model or effort that is safe to pass as a command argument.
pub fn is_valid_option_value(value: &str) -> bool {
    value.len() <= 200
        && !value.starts_with('-')
        && !value.chars().any(|c| c.is_control() || c.is_whitespace() || "\"'\\`$".contains(c))
}

/// Asks Claude Code which models this account can use. Sends no prompt.
pub async fn list_claude_models(
    prefix_dir: &Path,
    cwd: &Path,
    env: &[(String, String)],
) -> Result<OptionList> {
    let bin = resolve_claude_binary(Some(prefix_dir), env)
        .ok_or_else(|| anyhow!("Claude Code is not installed yet."))?;
    let mut cmd = Command::new(bin);
    cmd.args(["-p", "--input-format", "stream-json", "--output-format", "stream-json"])
        .args(["--verbose", "--strict-mcp-config", "--no-session-persistence"])
        .current_dir(cwd);
    set_claude_env(&mut cmd, Some(prefix_dir), env);
    let request = json!({
        "type": "control_request",
        "request_id": "models",
        "request": { "subtype": "initialize" }
    });
    let reply = exchange(cmd, &[request], |line| line["type"] == "control_response").await?;
    parse_claude_models(&reply["response"]["response"]["models"])
        .ok_or_else(|| anyhow!("Claude Code did not report its models"))
}

fn parse_claude_models(models: &Value) -> Option<OptionList> {
    let text = |m: &Value, key: &str| m[key].as_str().unwrap_or_default().to_string();
    let mut choices: Vec<OptionChoice> = models
        .as_array()?
        .iter()
        .filter(|m| m["value"].is_string())
        .map(|m| OptionChoice {
            value: Some(text(m, "value")).filter(|v| v != "default").unwrap_or_default(),
            name: text(m, "displayName"),
            description: text(m, "description"),
            more: m["overflow"].as_bool().unwrap_or(false),
            resolved: text(m, "resolvedModel"),
            efforts: Some(strings(&m["supportedEffortLevels"])),
            ..OptionChoice::default()
        })
        .collect();
    label_default(&mut choices);
    (!choices.is_empty()).then(|| OptionList::new("model", "Model", "", choices))
}

/// Asks Codex which models this account can use.
pub async fn list_codex_models(
    prefix_dir: &Path,
    cwd: &Path,
    env: &[(String, String)],
) -> Result<OptionList> {
    let bin = resolve_codex_binary(Some(prefix_dir), env)
        .ok_or_else(|| anyhow!("Codex CLI is not installed yet."))?;
    let mut cmd = Command::new(bin);
    cmd.arg("app-server").current_dir(cwd);
    set_codex_env(&mut cmd, Some(prefix_dir), env);
    let requests = [
        json!({ "id": 1, "method": "initialize", "params": {
            "clientInfo": { "name": "prabu-code", "title": "Prabu Code", "version": env!("CARGO_PKG_VERSION") }
        } }),
        json!({ "method": "initialized" }),
        json!({ "id": 2, "method": "model/list", "params": {} }),
    ];
    let reply = exchange(cmd, &requests, |line| line["id"] == 2).await?;
    if let Some(message) = reply["error"]["message"].as_str() {
        return Err(anyhow!("Codex could not list its models: {message}"));
    }
    parse_codex_models(&reply["result"]["data"])
        .ok_or_else(|| anyhow!("Codex did not report its models"))
}

fn parse_codex_models(models: &Value) -> Option<OptionList> {
    let models: Vec<&Value> = models
        .as_array()?
        .iter()
        .filter(|m| m["model"].is_string() && m["hidden"] != true)
        .collect();
    let choice = |m: &Value| OptionChoice {
        efforts: Some(
            m["supportedReasoningEfforts"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|e| e["reasoningEffort"].as_str().map(String::from))
                .collect(),
        ),
        resolved: m["model"].as_str().unwrap_or_default().into(),
        ..OptionChoice::new(
            m["model"].as_str().unwrap_or_default(),
            m["displayName"].as_str().unwrap_or_default(),
            m["description"].as_str().unwrap_or_default(),
        )
    };
    let default = models.iter().find(|m| m["isDefault"] == true).or(models.first())?;
    let mut choices = vec![OptionChoice {
        value: String::new(),
        name: "Default".into(),
        ..choice(default)
    }];
    choices.extend(models.iter().map(|m| choice(m)));
    label_default(&mut choices);
    Some(OptionList::new("model", "Model", "", choices))
}

/// Shows the default as the model it stands for.
pub(crate) fn label_default(choices: &mut [OptionChoice]) {
    let Some(resolved) = choices.iter().find(|c| c.value.is_empty()).map(|c| c.resolved.clone())
    else {
        return;
    };
    let name = choices
        .iter()
        .find(|c| !c.value.is_empty() && c.resolved == resolved)
        .map_or(resolved, |c| c.name.clone());
    for choice in choices.iter_mut().filter(|c| c.value.is_empty()) {
        choice.label = name.clone();
    }
}

pub(crate) fn strings(value: &Value) -> Vec<String> {
    value.as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect()
}

/// Sends JSON lines to a short-lived process and returns the first line that `is_reply`.
async fn exchange(
    mut cmd: Command,
    requests: &[Value],
    is_reply: impl Fn(&Value) -> bool,
) -> Result<Value> {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .context("could not start the engine to list its models")?;
    let mut stdin = child.stdin.take().context("missing stdin")?;
    let mut lines = BufReader::new(child.stdout.take().context("missing stdout")?).lines();

    let reply = tokio::time::timeout(LIST_TIMEOUT, async {
        for request in requests {
            stdin.write_all(format!("{request}\n").as_bytes()).await?;
        }
        stdin.flush().await?;
        while let Some(line) = lines.next_line().await? {
            if let Some(value) = serde_json::from_str::<Value>(&line).ok().filter(&is_reply) {
                return Ok(value);
            }
        }
        Err(anyhow!("the engine exited without listing its models"))
    })
    .await
    .unwrap_or_else(|_| Err(anyhow!("the engine took too long to list its models")));
    let _ = child.kill().await;
    reply
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claude() -> EngineOptions {
        let models = json!([
            { "value": "default", "resolvedModel": "claude-opus-5-6", "displayName": "Default (recommended)",
              "description": "Opus 5.6", "supportedEffortLevels": ["low", "xhigh"] },
            { "value": "opus", "resolvedModel": "claude-opus-5-6", "displayName": "Opus 5.6",
              "description": "For complex work", "supportedEffortLevels": ["low", "xhigh"] },
            { "value": "claude-haiku-4-5", "resolvedModel": "claude-haiku-4-5", "displayName": "Haiku 4.5",
              "description": "Fastest", "overflow": true },
        ]);
        EngineOptions { model: parse_claude_models(&models), ..EngineOptions::default() }
    }

    #[test]
    fn effort_levels_follow_the_chosen_claude_model() {
        let mut options = claude();
        options.select("", "xhigh");
        let models = options.model.as_ref().unwrap();
        assert_eq!((models.current.as_str(), models.choices[0].label.as_str()), ("", "Opus 5.6"));
        let effort = options.effort.clone().unwrap();
        assert_eq!(effort.current, "xhigh");
        assert_eq!(
            effort.choices.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
            ["Default", "Low", "Extra high"]
        );

        // The full id reported after a turn is the alias that was chosen.
        options.select("claude-opus-5-6", "max");
        assert_eq!(options.model.as_ref().unwrap().current, "opus");
        assert_eq!(options.effort.as_ref().unwrap().current, "");

        options.select("claude-haiku-4-5", "low");
        assert!(options.model.as_ref().unwrap().choices[2].more);
        assert!(options.effort.is_none());

        options.select("claude-opus-9", "low");
        assert_eq!(options.model.as_ref().unwrap().current, "claude-opus-9");
        assert_eq!(options.effort.as_ref().unwrap().current, "low");
    }

    #[test]
    fn reads_codex_models() {
        let list = parse_codex_models(&json!([
            { "model": "gpt-a", "displayName": "GPT A", "description": "Fast", "hidden": false,
              "supportedReasoningEfforts": [{ "reasoningEffort": "low", "description": "" }] },
            { "model": "gpt-b", "displayName": "GPT B", "description": "Best", "hidden": false, "isDefault": true,
              "supportedReasoningEfforts": [{ "reasoningEffort": "high", "description": "" }] },
            { "model": "gpt-c", "displayName": "GPT C", "hidden": true, "supportedReasoningEfforts": [] },
        ]))
        .unwrap();
        let values: Vec<_> = list.choices.iter().map(|c| c.value.as_str()).collect();
        assert_eq!(values, ["", "gpt-a", "gpt-b"]);
        assert_eq!(list.choices[0].label, "GPT B");
        assert_eq!(list.choices[0].efforts, Some(vec!["high".to_string()]));
    }

    #[test]
    fn option_values_cannot_become_other_arguments() {
        for ok in ["", "opus", "opencode/deepseek-v4.1-flash-free", "gemini-4-neon", "a:b@1"] {
            assert!(is_valid_option_value(ok), "{ok}");
        }
        for bad in ["--resume", "a b", "a\nb", "a\"b", "$(id)"] {
            assert!(!is_valid_option_value(bad), "{bad}");
        }
    }
}
