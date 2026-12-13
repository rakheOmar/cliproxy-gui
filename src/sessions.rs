//! Codex session browsing: list the rollout files under `~/.codex/sessions` with a short
//! preview of each session's first real user message.
//!
//! Codex stores one JSONL rollout per session at `sessions/YYYY/MM/DD/rollout-*.jsonl`.
//! The first line is `session_meta` (id, cwd, timestamp); user turns are `response_item`
//! lines whose payload is a `message` with role `user`. Unknown lines are skipped.

use std::io::{BufRead, Read};
use std::path::{Path, PathBuf};

/// How many sessions are listed (newest first).
const MAX_SESSIONS: usize = 50;
/// How many lines of a rollout file are inspected for meta and the first message.
const MAX_LINES: usize = 200;
/// A rollout can contain multi-megabyte embedded images on a single line.
const MAX_BYTES: u64 = 4 * 1024 * 1024;
/// How deep the walk descends below the sessions root.
const MAX_DEPTH: usize = 5;
/// The longest preview kept per session.
const MAX_PREVIEW: usize = 140;

/// One Codex session found on disk.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Session {
    pub id: String,
    pub cwd: String,
    /// The session's start time, from its meta line (or empty).
    pub when: String,
    /// The first user message, one line, shortened.
    pub preview: String,
    pub path: PathBuf,
}

/// The sessions root under `home`.
pub fn root(home: &Path) -> PathBuf {
    home.join(".codex").join("sessions")
}

/// Scans `home`'s Codex session storage.
pub fn scan(home: &Path) -> Vec<Session> {
    scan_in(&root(home))
}

/// Scans `root` for rollout files, newest first. A missing root is simply empty.
pub fn scan_in(root: &Path) -> Vec<Session> {
    let mut files = Vec::new();
    collect(root, 0, &mut files);
    // Rollout names start with their timestamp and sit under date directories,
    // so descending path order is newest first and deterministic.
    files.sort_by(|a, b| b.cmp(a));
    let mut ids = std::collections::HashSet::new();
    files.iter().filter_map(|path| read_session(path).ok())
        .filter(|s| !s.id.trim().is_empty() && ids.insert(s.id.clone()))
        .take(MAX_SESSIONS).collect()
}

fn collect(dir: &Path, depth: usize, files: &mut Vec<PathBuf>) {
    if depth > MAX_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            collect(&path, depth + 1, files);
        } else if kind.is_file() && path.extension().is_some_and(|e| e == "jsonl") {
            files.push(path);
        }
    }
}

/// Reads one rollout file: its meta line and its first real user message.
pub fn read_session(path: &Path) -> std::io::Result<Session> {
    let file = std::fs::File::open(path)?;
    let mut session = Session {
        id: String::new(),
        cwd: String::new(),
        when: String::new(),
        preview: String::new(),
        path: path.to_path_buf(),
    };
    for line in std::io::BufReader::new(file.take(MAX_BYTES)).split(b'\n').take(MAX_LINES) {
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(&line?) else { continue };
        match value.get("type").and_then(|t| t.as_str()) {
            Some("session_meta") => {
                let payload = value.get("payload").unwrap_or(&value);
                session.id = text_at(payload, "id").or_else(|| text_at(payload, "session_id")).unwrap_or_default();
                session.cwd = text_at(payload, "cwd").unwrap_or_default();
                session.when = text_at(&value, "timestamp").or_else(|| text_at(payload, "timestamp")).map(short_when).unwrap_or_default();
            }
            Some("response_item") if session.preview.is_empty() => {
                let Some(payload) = value.get("payload") else { continue };
                if payload.get("type").and_then(|t| t.as_str()) != Some("message") || payload.get("role").and_then(|r| r.as_str()) != Some("user") {
                    continue;
                }
                let Some(content) = payload.get("content").and_then(|c| c.as_array()) else { continue };
                for part in content {
                    let Some(text) = part.get("text").and_then(|t| t.as_str()) else { continue };
                    if text.trim().is_empty() || text.trim_start().starts_with('<') {
                        // Environment context and other injected blocks, not the user's words.
                        continue;
                    }
                    session.preview = shorten(text);
                    break;
                }
            }
            _ => {}
        }
        if !session.id.is_empty() && !session.preview.is_empty() {
            break;
        }
    }
    Ok(session)
}

fn text_at(value: &serde_json::Value, key: &str) -> Option<String> {
    value.get(key).and_then(|v| v.as_str()).map(str::to_string)
}

/// `2026-12-09T17:46:44.943Z` -> `2026-12-09 17:46`.
fn short_when(stamp: String) -> String {
    let trimmed: String = stamp.chars().take(16).collect();
    trimmed.replace('T', " ")
}

/// Collapses whitespace and caps the length.
fn shorten(text: &str) -> String {
    let mut chars = text.split_whitespace().flat_map(|word| std::iter::once(' ').chain(word.chars())).skip(1);
    let mut preview: String = chars.by_ref().take(MAX_PREVIEW).collect();
    if chars.next().is_some() {
        preview.pop();
        preview.push('…');
    }
    preview
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cliproxy-gui-sessions-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_rollout(root: &Path, date: &str, name: &str, lines: &[serde_json::Value]) -> PathBuf {
        let dir = root.join(date);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        let text = lines.iter().map(|l| l.to_string()).collect::<Vec<_>>().join("\n");
        std::fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn missing_root_is_empty() {
        let dir = temp_root("missing");
        assert!(scan_in(&dir.join("nope")).is_empty());
    }

    #[test]
    fn scan_reads_meta_and_skips_environment_context() {
        let root = temp_root("scan");
        write_rollout(
            &root,
            "2026/12/09",
            "rollout-2026-12-09T23-16-44-abc.jsonl",
            &[
                serde_json::json!({"timestamp": "2026-12-09T17:46:44.943Z", "type": "session_meta",
                    "payload": {"id": "abc", "cwd": "C:/work/project"}}),
                serde_json::json!({"type": "response_item", "payload": {"type": "message", "role": "user",
                    "content": [{"type": "input_text", "text": "<environment_context>\n  <cwd>x</cwd>\n</environment_context>"}]}}),
                serde_json::json!({"type": "response_item", "payload": {"type": "message", "role": "user",
                    "content": [{"type": "input_text", "text": "Fix the failing test\nplease"}]}}),
                serde_json::json!({"type": "response_item", "payload": {"type": "message", "role": "assistant",
                    "content": [{"type": "output_text", "text": "Sure."}]}}),
            ],
        );
        let found = scan_in(&root);
        assert_eq!(found.len(), 1);
        let session = &found[0];
        assert_eq!(session.id, "abc");
        assert_eq!(session.cwd, "C:/work/project");
        assert_eq!(session.when, "2026-12-09 17:46");
        assert_eq!(session.preview, "Fix the failing test please");
    }

    #[test]
    fn scan_lists_newest_first() {
        let root = temp_root("order");
        for (date, name) in [
            ("2026/12/08", "rollout-2026-12-08T10-00-00-a.jsonl"),
            ("2026/12/10", "rollout-2026-12-10T10-00-00-c.jsonl"),
            ("2026/12/09", "rollout-2026-12-09T10-00-00-b.jsonl"),
        ] {
            write_rollout(&root, date, name, &[serde_json::json!({"type": "session_meta", "payload": {"id": name}})]);
        }
        let ids: Vec<String> = scan_in(&root).into_iter().map(|s| s.id).collect();
        assert_eq!(ids, vec!["rollout-2026-12-10T10-00-00-c.jsonl", "rollout-2026-12-09T10-00-00-b.jsonl", "rollout-2026-12-08T10-00-00-a.jsonl"]);
    }

    #[test]
    fn scan_skips_invalid_bytes_and_blank_content() {
        let root = temp_root("invalid");
        let path = root.join("rollout-demo.jsonl");
        let mut bytes = b"\xff\n".to_vec();
        bytes.extend_from_slice(br#"{"type":"session_meta","payload":{"id":"demo"}}
{"type":"response_item","payload":{"type":"message","role":"user","content":[{"text":"  "},{"text":"hello"}]}}"#);
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(scan_in(&root)[0].preview, "hello");
    }

    #[test]
    fn previews_are_capped() {
        assert_eq!(shorten("a  b\n c"), "a b c");
        let long = "x".repeat(500);
        let cut = shorten(&long);
        assert_eq!(cut.chars().count(), MAX_PREVIEW);
        assert!(cut.ends_with('…'));
    }
}
