//! The models of each provider for chats that use its API directly.

use crate::direct_llm::{fetch_json, Provider};
use crate::options::{label_default, strings, OptionChoice, OptionList};
use anyhow::Result;
use reqwest::{Client, Method};
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::HashMap;
use std::time::Duration;

/// Models shown before "More models". Providers list the newest first.
const MAIN_MODELS: usize = 6;
const EFFORTS: [&str; 7] = ["none", "minimal", "low", "medium", "high", "xhigh", "max"];

pub async fn list_direct_models(
    provider: &str,
    secrets: &HashMap<String, String>,
) -> Result<OptionList> {
    let provider = Provider::parse(provider);
    let path = match provider {
        Provider::Anthropic => "/v1/models?limit=100",
        Provider::Gemini => "/v1beta/models?pageSize=1000",
        Provider::OpenAi | Provider::OpenRouter => "/v1/models",
        Provider::Ollama => "/api/tags",
        Provider::Mock => return Ok(with_default(provider, vec![])),
    };
    let client = Client::builder().timeout(Duration::from_secs(20)).build()?;
    let request = provider.request(&client, Method::GET, path, secrets)?;
    let reply = fetch_json(provider, request).await?;
    let list = |key: &str| reply[key].as_array().cloned().unwrap_or_default();
    let models = match provider {
        Provider::Anthropic => list("data").iter().map(anthropic_model).collect(),
        Provider::Gemini => gemini_models(&list("models")),
        Provider::OpenAi => openai_models(list("data")),
        Provider::OpenRouter => list("data").iter().filter_map(openrouter_model).collect(),
        Provider::Ollama | Provider::Mock => {
            list("models").iter().map(|m| model(&m["name"], &m["name"], "", vec![])).collect()
        }
    };
    Ok(with_default(provider, models))
}

fn with_default(provider: Provider, mut models: Vec<OptionChoice>) -> OptionList {
    for choice in models.iter_mut().skip(MAIN_MODELS) {
        choice.more = true;
    }
    let default = provider.default_model();
    let efforts = models.iter().find(|m| m.value == default).and_then(|m| m.efforts.clone());
    models.insert(
        0,
        OptionChoice {
            resolved: default.into(),
            efforts: Some(efforts.unwrap_or_default()),
            ..OptionChoice::new("", "Default", "Chosen by Prabu Code")
        },
    );
    label_default(&mut models);
    OptionList::new("model", "Model", "", models)
}

fn model(id: &Value, name: &Value, description: &str, efforts: Vec<String>) -> OptionChoice {
    let id = id.as_str().unwrap_or_default();
    OptionChoice {
        resolved: id.into(),
        efforts: Some(efforts),
        ..OptionChoice::new(id, name.as_str().unwrap_or(id), description)
    }
}

fn levels(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| n.to_string()).collect()
}

fn anthropic_model(m: &Value) -> OptionChoice {
    let effort = &m["capabilities"]["effort"];
    let supported = EFFORTS.into_iter().filter(|e| effort[e]["supported"] == true);
    model(&m["id"], &m["display_name"], "", supported.map(String::from).collect())
}

fn gemini_models(models: &[Value]) -> Vec<OptionChoice> {
    let mut out: Vec<OptionChoice> = models
        .iter()
        .filter(|m| strings(&m["supportedGenerationMethods"]).iter().any(|s| s == "generateContent"))
        .filter_map(|m| {
            let id = m["name"].as_str()?.trim_start_matches("models/");
            let special =
                ["image", "banana", "omni", "tts", "audio", "live", "robotics", "computer-use"];
            if !id.starts_with("gemini-") || special.iter().any(|s| id.contains(s)) {
                return None;
            }
            let efforts = if m["thinking"] == true { gemini_efforts(id) } else { vec![] };
            Some(model(&id.into(), &m["displayName"], "", efforts))
        })
        .collect();
    // Some of the newest have a name instead of a number.
    let newest = (u32::MAX, 0);
    out.sort_by_key(|m| Reverse(version(&m.value, "gemini-").unwrap_or(newest)));
    out
}

/// The list says only that a model thinks. The levels are from
/// <https://ai.google.dev/gemini-api/docs/thinking>.
fn gemini_efforts(id: &str) -> Vec<String> {
    let version = version(id, "gemini-");
    if version.is_some_and(|v| v < (3, 0)) {
        return vec![]; // These take a number of tokens instead.
    }
    let has = |names: &[&str]| names.iter().any(|n| id.contains(n));
    let early_flash = has(&["flash"]) && version.is_some_and(|v| v < (3, 7));
    let mut efforts = levels(&["low", "medium", "high"]);
    if has(&["helium"]) || early_flash {
        efforts.insert(0, "minimal".into());
    }
    if has(&["neon", "helium", "hydrogen"]) {
        efforts.push("xhigh".into());
    }
    efforts
}

/// OpenAI reports only ids, so what a model can do is told from its name.
fn openai_models(mut models: Vec<Value>) -> Vec<OptionChoice> {
    models.sort_by_key(|m| Reverse(m["created"].as_i64()));
    let special = [
        "audio", "realtime", "image", "tts", "transcribe", "search", "instruct", "chat", "live",
        "translate", "deep-research",
    ];
    models
        .iter()
        .filter(|m| {
            let id = m["id"].as_str().unwrap_or_default();
            let usable = is_o_series(id) || version(id, "gpt-") >= Some((4, 1));
            usable && !special.iter().any(|s| id.contains(s))
        })
        .map(|m| model(&m["id"], &m["id"], "", openai_efforts(m["id"].as_str().unwrap_or_default())))
        .collect()
}

fn is_o_series(id: &str) -> bool {
    id.strip_prefix('o').is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
}

fn openai_efforts(id: &str) -> Vec<String> {
    let version = version(id, "gpt-").unwrap_or_default();
    let pro = id.contains("-pro");
    let codex = id.contains("-codex");
    levels(match version {
        _ if is_o_series(id) => &["low", "medium", "high"],
        (0..=4, _) => &[],
        (5, 0) if pro => &["high"],
        (5, 0) if codex => &["low", "medium", "high"],
        (5, 0) => &["minimal", "low", "medium", "high"],
        (5, 1) if id.contains("codex-max") => &["low", "medium", "high", "xhigh"],
        (5, 1) if codex => &["low", "medium", "high"],
        (5, 1) => &["none", "low", "medium", "high"],
        (5, 2..=5) if pro => &["medium", "high", "xhigh"],
        (5, 2..=5) if codex => &["low", "medium", "high", "xhigh"],
        (5, 2..=5) => &["none", "low", "medium", "high", "xhigh"],
        _ => &["low", "medium", "high", "xhigh", "max"],
    })
}

fn openrouter_model(m: &Value) -> Option<OptionChoice> {
    let batch_only = m["id"].as_str().is_some_and(|id| id.ends_with(":batch"));
    if batch_only || !strings(&m["supported_parameters"]).iter().any(|p| p == "tools") {
        return None;
    }
    let offered = strings(&m["reasoning"]["supported_efforts"]);
    let efforts = EFFORTS.into_iter().filter(|e| offered.iter().any(|o| o == e));
    Some(model(&m["id"], &m["name"], "", efforts.map(String::from).collect()))
}

/// `gpt-5.2-mini` is version 5.2.
fn version(id: &str, prefix: &str) -> Option<(u32, u32)> {
    let number = id.strip_prefix(prefix)?.split('-').next()?;
    let mut parts = number.split('.');
    let major = parts.next()?.parse().ok()?;
    Some((major, parts.next().and_then(|p| p.parse().ok()).unwrap_or(0)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::direct_llm::tests::Server;
    use serde_json::json;

    async fn list(provider: &str, name: &str, reply: Value) -> OptionList {
        let server = Server::start(vec![reply]).await;
        let mut secrets = HashMap::from([(format!("{name}_API_KEY"), "key".to_string())]);
        let url = if provider == "ollama" { "OLLAMA_HOST".into() } else { format!("{name}_BASE_URL") };
        secrets.insert(url, server.url.clone());
        list_direct_models(provider, &secrets).await.unwrap()
    }

    /// `id: levels` for every model but the default.
    fn summary(list: &OptionList) -> Vec<String> {
        let models = list.choices.iter().skip(1);
        models.map(|m| format!("{}: {}", m.value, m.efforts.as_ref().unwrap().join(" "))).collect()
    }

    #[tokio::test]
    async fn anthropic_reports_the_levels_of_each_model() {
        let yes = json!({ "supported": true });
        let list = list("anthropic", "ANTHROPIC", json!({ "data": [
            { "id": "claude-sonnet-5-6", "display_name": "Claude Sonnet 5.6",
              "capabilities": { "effort": { "supported": true, "low": yes, "max": yes } } },
            { "id": "claude-haiku-4-5", "display_name": "Claude Haiku 4.5",
              "capabilities": { "effort": { "supported": false, "low": { "supported": false } } } }
        ] }))
        .await;
        assert_eq!(summary(&list), ["claude-sonnet-5-6: low max", "claude-haiku-4-5: "]);
        assert_eq!(list.choices[0].label, "Claude Sonnet 5.6");
        assert_eq!(list.choices[0].efforts, list.choices[1].efforts);
    }

    #[tokio::test]
    async fn only_models_that_can_chat_with_tools_are_listed() {
        let gemini = |id: &str, method: &str| {
            json!({ "name": format!("models/{id}"), "displayName": id, "thinking": true,
                    "supportedGenerationMethods": [method] })
        };
        let listed = list("gemini", "GEMINI", json!({ "models": [
            gemini("gemini-2.5-pro", "generateContent"),
            gemini("gemini-3.8-flash", "generateContent"),
            gemini("gemini-4-neon", "generateContent"),
            gemini("gemini-helium", "generateContent"),
            gemini("gemini-3.1-flash-image", "generateContent"),
            gemini("gemini-embedding-2", "embedContent")
        ] }))
        .await;
        assert_eq!(
            summary(&listed),
            [
                "gemini-helium: minimal low medium high xhigh",
                "gemini-4-neon: low medium high xhigh",
                "gemini-3.8-flash: low medium high",
                "gemini-2.5-pro: ",
            ]
        );

        let listed = list("openai", "OPENAI", json!({ "data": [
            { "id": "gpt-4.1-mini", "created": 1 }, { "id": "o3", "created": 2 },
            { "id": "gpt-5.5-pro", "created": 3 }, { "id": "gpt-6.3-astra", "created": 4 },
            { "id": "gpt-realtime-2", "created": 5 }, { "id": "text-embedding-3-small", "created": 6 },
            { "id": "omni-moderation-latest", "created": 7 }
        ] }))
        .await;
        assert_eq!(
            summary(&listed),
            [
                "gpt-6.3-astra: low medium high xhigh max",
                "gpt-5.5-pro: medium high xhigh",
                "o3: low medium high",
                "gpt-4.1-mini: ",
            ]
        );

        let listed = list("openrouter", "OPENROUTER", json!({ "data": [
            { "id": "a/one", "name": "One", "supported_parameters": ["tools"],
              "reasoning": { "supported_efforts": ["high", "none"] } },
            { "id": "a/one:batch", "name": "One", "supported_parameters": ["tools"] },
            { "id": "a/no-tools", "name": "Two", "supported_parameters": [] }
        ] }))
        .await;
        assert_eq!(summary(&listed), ["a/one: none high"]);

        let listed = list("ollama", "OLLAMA", json!({ "models": [{ "name": "qwen3:8b" }] })).await;
        assert_eq!(summary(&listed), ["qwen3:8b: "]);
    }
}
