//! Builds the context a handoff carries over from the source session's history.

use prabu_core::{CanonicalEvent, CanonicalEventKind};
use serde_json::Value;

const PACKET_HEADING: &str = "# Prabu Code — Session Handoff Context Packet";
const ORIGINAL_REQUEST: &str = "**Original request:** ";

/// Shortens `text` to at most `max_bytes` without splitting a character.
pub fn truncate_text(text: &mut String, max_bytes: usize) {
    if text.len() <= max_bytes {
        return;
    }
    let mut end = max_bytes;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    text.push_str("\n... [truncated]");
}

fn one_line(text: &str, max_chars: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(max_chars) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line,
    }
}

fn user_messages(events: &[CanonicalEvent]) -> impl DoubleEndedIterator<Item = &str> {
    events.iter().filter_map(|ev| match &ev.payload {
        CanonicalEventKind::UserMessage { text } if !text.trim().is_empty() => Some(text.trim()),
        _ => None,
    })
}

/// The request that started the work. When the session itself began with a handoff,
/// this is the request carried by that packet, so it survives a chain of handoffs.
pub fn original_request(opening: &[CanonicalEvent]) -> Option<String> {
    let first = user_messages(opening).next()?;
    if !first.starts_with(PACKET_HEADING) {
        return Some(one_line(first, 600));
    }
    first
        .lines()
        .find_map(|line| line.strip_prefix(ORIGINAL_REQUEST))
        .or_else(|| {
            first
                .lines()
                .find_map(|line| line.strip_prefix("- **Goal:** "))
        })
        .map(|request| one_line(request, 600))
}

/// Condenses the session into the original request, the latest user messages and the
/// agent's last reply.
pub fn digest_session(original_request: Option<&str>, recent: &[CanonicalEvent]) -> String {
    let mut out = String::new();
    if let Some(request) = original_request {
        out.push_str(&format!("{ORIGINAL_REQUEST}{request}\n"));
    }

    let mut latest: Vec<&str> = user_messages(recent)
        .rev()
        .filter(|text| !text.starts_with(PACKET_HEADING))
        .take(6)
        .collect();
    latest.reverse();
    if !latest.is_empty() {
        out.push_str("\n**Latest user messages (oldest first):**\n");
        for text in latest {
            out.push_str(&format!("- {}\n", one_line(text, 300)));
        }
    }

    let last_reply = recent.iter().rev().find_map(|ev| match &ev.payload {
        CanonicalEventKind::AssistantMessage { text } if !text.trim().is_empty() => {
            Some(text.trim().to_string())
        }
        _ => None,
    });
    if let Some(mut reply) = last_reply {
        truncate_text(&mut reply, 2000);
        out.push_str("\n**Last reply from the previous agent:**\n");
        for line in reply.lines() {
            out.push_str(&format!("> {line}\n"));
        }
    }
    out.trim().to_string()
}

/// Files written by tool calls. Every engine names its tools differently, so a call
/// counts as a write when its arguments carry both a path and new content.
pub fn written_files(events: &[CanonicalEvent], worktree: &str) -> Vec<String> {
    const PATH_KEYS: [&str; 4] = ["file_path", "filePath", "notebook_path", "path"];
    const CONTENT_KEYS: [&str; 8] = [
        "content",
        "new_string",
        "newString",
        "new_text",
        "newText",
        "new_source",
        "edits",
        "diff",
    ];
    let root = format!("{}/", worktree.trim_end_matches('/'));
    let mut files: Vec<String> = Vec::new();
    for ev in events {
        let CanonicalEventKind::ToolCall { tool_name, args, .. } = &ev.payload else {
            continue;
        };
        let writes = matches!(tool_name.as_str(), "write_file" | "edit_file")
            || CONTENT_KEYS.iter().any(|key| args.get(key).is_some());
        let path = PATH_KEYS
            .iter()
            .find_map(|key| args.get(key).and_then(Value::as_str));
        if let (true, Some(path)) = (writes, path) {
            let path = path.strip_prefix(&root).unwrap_or(path).to_string();
            if !files.contains(&path) {
                files.push(path);
            }
        }
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use serde_json::json;

    fn events(payloads: Vec<CanonicalEventKind>) -> Vec<CanonicalEvent> {
        payloads
            .into_iter()
            .enumerate()
            .map(|(i, payload)| CanonicalEvent {
                id: format!("e{i}"),
                session_id: "s".into(),
                seq: i as i64 + 1,
                payload,
                created_at: Utc::now(),
            })
            .collect()
    }
    fn user(text: &str) -> CanonicalEventKind {
        CanonicalEventKind::UserMessage { text: text.into() }
    }
    fn agent(text: &str) -> CanonicalEventKind {
        CanonicalEventKind::AssistantMessage { text: text.into() }
    }
    fn tool(name: &str, args: Value) -> CanonicalEventKind {
        CanonicalEventKind::ToolCall {
            call_id: "c".into(),
            tool_name: name.into(),
            args,
        }
    }

    #[test]
    fn truncates_between_characters() {
        let mut text = "ab—cd".to_string();
        truncate_text(&mut text, 3);
        assert_eq!(text, "ab\n... [truncated]");

        let mut short = "—".to_string();
        truncate_text(&mut short, 3);
        assert_eq!(short, "—");
    }

    #[test]
    fn digest_covers_the_request_latest_messages_and_last_reply() {
        let evs = events(vec![
            user("Buat aplikasi\ncatatan keuangan"),
            agent("Rancangan awal"),
            user("Gas"),
            agent("Backend selesai.\nTinggal halaman laporan."),
        ]);
        let request = original_request(&evs);
        assert_eq!(request.as_deref(), Some("Buat aplikasi catatan keuangan"));
        let digest = digest_session(request.as_deref(), &evs);
        assert!(digest.contains("**Original request:** Buat aplikasi catatan keuangan"));
        assert!(digest.contains("- Gas"));
        assert!(digest.contains("> Backend selesai.\n> Tinggal halaman laporan."));
        assert!(!digest.contains("Rancangan awal"));
        assert_eq!(digest_session(None, &[]), "");
    }

    #[test]
    fn original_request_survives_a_chain_of_handoffs() {
        let packet = format!(
            "{PACKET_HEADING}\n\n- **Goal:** Lanjutkan\n\n{ORIGINAL_REQUEST}Buat aplikasi keuangan\n"
        );
        let evs = events(vec![user(&packet), user("Perbaiki grafik")]);
        assert_eq!(original_request(&evs).as_deref(), Some("Buat aplikasi keuangan"));
        let digest = digest_session(None, &evs);
        assert!(digest.contains("- Perbaiki grafik"));
        assert!(!digest.contains("Context Packet"));

        let old_packet = format!("{PACKET_HEADING}\n\n- **Goal:** Review auth\n");
        assert_eq!(
            original_request(&events(vec![user(&old_packet)])).as_deref(),
            Some("Review auth")
        );
    }

    #[test]
    fn finds_written_files_from_every_engine() {
        let evs = events(vec![
            tool("Read", json!({ "file_path": "/repo/README.md" })),
            tool("Write", json!({ "file_path": "/repo/a.go", "content": "x" })),
            tool("Edit", json!({ "file_path": "/repo/a.go", "new_string": "y" })),
            tool("edit", json!({ "filePath": "/repo/b.go", "newString": "z" })),
            tool("write_file", json!({ "path": "c.go" })),
            tool("Write", json!({ "file_path": "/elsewhere/d.go", "content": "" })),
        ]);
        assert_eq!(
            written_files(&evs, "/repo"),
            ["a.go", "b.go", "c.go", "/elsewhere/d.go"]
        );
    }
}
