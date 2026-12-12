//! Agent-client setup: detect installed coding agents and point their config at this proxy.
//!
//! Every write is backed up first (a timestamped copy next to the original), and a managed
//! entry is tagged with [`MANAGED`] so it can be replaced or removed without touching the
//! rest of the user's config.

use std::path::{Path, PathBuf};

/// How a client's config is shaped, so a write lands where that client actually reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// An `env` object of environment variables (Claude Code, Codex, OpenCode, Crush, Qwen).
    Env,
    /// A provider entry under `language_models.openai_compatible` (Zed).
    ZedProvider,
    /// A model entry in the `models` array (Continue).
    ContinueModel,
}

/// A client's config is JSON with a nested settings tree.
#[derive(Clone, Copy, Debug)]
pub struct ClientSpec {
    pub name: &'static str,
    pub kind: &'static str,
    /// The config file, relative to the home directory.
    pub file: &'static str,
    pub shape: Shape,
}

/// The clients we know how to configure. Each entry's file and shape were checked
/// against that client's own configuration docs.
pub const CLIENTS: &[ClientSpec] = &[
    ClientSpec { name: "Claude Code", kind: "claude-code", file: ".claude/settings.json", shape: Shape::Env },
    ClientSpec { name: "Codex", kind: "codex", file: ".codex/config.json", shape: Shape::Env },
    ClientSpec { name: "OpenCode", kind: "opencode", file: ".config/opencode/opencode.json", shape: Shape::Env },
    ClientSpec { name: "Crush", kind: "crush", file: ".config/crush/crush.json", shape: Shape::Env },
    ClientSpec { name: "Qwen Code", kind: "qwen-code", file: ".qwen/settings.json", shape: Shape::Env },
    ClientSpec { name: "Zed", kind: "zed", file: ".config/zed/settings.json", shape: Shape::ZedProvider },
    ClientSpec { name: "Continue", kind: "continue", file: ".continue/config.json", shape: Shape::ContinueModel },
];

/// The name of this app's provider entry in multi-provider client configs.
pub const PROVIDER: &str = "cliproxy-gui";

/// Marks an entry as written by this app.
pub const MANAGED: &str = "cliproxy-gui";

/// What a client looks like on this machine.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ClientStatus {
    pub name: String,
    pub kind: String,
    pub path: PathBuf,
    pub installed: bool,
    pub configured: bool,
    pub backup: Option<PathBuf>,
}

/// The home directory used for detection, honoring the platform's environment.
pub fn home() -> PathBuf {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The config path of `spec` under `home`.
pub fn config_path(home: &Path, spec: &ClientSpec) -> PathBuf {
    home.join(spec.file)
}

/// The `env` block a managed client entry sets.
pub fn managed_env(base: &str, key: &str) -> serde_json::Value {
    serde_json::json!({
        "ANTHROPIC_BASE_URL": base,
        "ANTHROPIC_API_KEY": key,
        "OPENAI_BASE_URL": base,
        "OPENAI_API_KEY": key,
        MANAGED: true,
    })
}

/// Detects every known client under `home`.
pub fn detect(home: &Path) -> Vec<ClientStatus> {
    CLIENTS
        .iter()
        .map(|spec| {
            let path = config_path(home, spec);
            let dir = path.parent().map(Path::exists).unwrap_or(false);
            let configured = is_configured(spec, &read_json(&path).unwrap_or_default());
            ClientStatus {
                name: spec.name.to_string(),
                kind: spec.kind.to_string(),
                backup: newest_backup(&path),
                installed: dir || path.exists(),
                configured,
                path,
            }
        })
        .collect()
}

pub(crate) fn read_json(path: &Path) -> std::io::Result<serde_json::Value> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(serde_json::json!({})),
        Err(e) => return Err(e),
    };
    if text.trim().is_empty() {
        return Ok(serde_json::json!({}));
    }
    serde_json::from_str(&text).map_err(std::io::Error::other)
}

/// The newest `.bak-*` sibling of `path`, if any.
pub fn newest_backup(path: &Path) -> Option<PathBuf> {
    let dir = path.parent()?;
    let prefix = format!("{}.bak-", path.file_name()?.to_string_lossy());
    let mut best: Option<(u128, PathBuf)> = None;
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(stamp) = name.strip_prefix(&prefix).and_then(|s| s.parse().ok()) {
            if best.as_ref().is_none_or(|(b, _)| stamp > *b) && entry.path().is_file() {
                best = Some((stamp, entry.path()));
            }
        }
    }
    best.map(|(_, p)| p)
}

/// A unique backup path for `path` right now.
pub fn backup_path(path: &Path) -> PathBuf {
    let mut stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    loop {
        let candidate = path.with_file_name(format!("{name}.bak-{stamp}"));
        if !candidate.exists() {
            return candidate;
        }
        stamp += 1;
    }
}

/// Copies `path` to a fresh backup, returning it. A missing file backs up as empty JSON.
pub fn backup(path: &Path) -> std::io::Result<PathBuf> {
    let target = backup_path(path);
    if path.exists() {
        std::fs::copy(path, &target)?;
    } else if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
        std::fs::write(&target, "{}")?;
    }
    Ok(target)
}

/// Whether `value` carries this app's managed entry for `spec`'s shape.
fn is_configured(spec: &ClientSpec, value: &serde_json::Value) -> bool {
    match spec.shape {
        Shape::Env => value.get("env").and_then(|e| e.get(MANAGED)).and_then(|m| m.as_bool()) == Some(true),
        Shape::ZedProvider => value
            .pointer(&format!("/language_models/openai_compatible/{PROVIDER}/api_url"))
            .is_some(),
        Shape::ContinueModel => models(value).is_some_and(|models| {
            models.iter().any(|m| m.get("title").and_then(|t| t.as_str()) == Some(PROVIDER))
        }),
    }
}

/// The `models` array of a Continue config.
fn models(value: &serde_json::Value) -> Option<&Vec<serde_json::Value>> {
    value.get("models").and_then(|m| m.as_array())
}

/// Merges the managed entry into the client's config, backing the file up first.
/// Returns the backup path and the written config path.
pub fn apply(status: &ClientStatus, base: &str, key: &str) -> std::io::Result<(PathBuf, PathBuf)> {
    let path = &status.path;
    let spec = CLIENTS.iter().find(|c| c.kind == status.kind).copied();
    let shape = spec.map(|s| s.shape).unwrap_or(Shape::Env);
    let mut value = read_json(path)?;
    let obj = value.as_object_mut().ok_or_else(|| std::io::Error::other(crate::t!("clients.invalidConfig")))?;
    match shape {
        Shape::Env => {
            let env = obj.entry("env").or_insert_with(|| serde_json::json!({}));
            let env = env.as_object_mut().ok_or_else(|| std::io::Error::other(crate::t!("clients.invalidConfig")))?;
            for (k, v) in managed_env(base, key).as_object().into_iter().flatten() {
                env.insert(k.clone(), v.clone());
            }
        }
        Shape::ZedProvider => {
            let provider = serde_json::json!({
                "api_url": base,
                "api_key": key,
                "available_models": [],
                MANAGED: true,
            });
            let language_models = obj
                .entry("language_models")
                .or_insert_with(|| serde_json::json!({}));
            let language_models = language_models.as_object_mut().ok_or_else(|| std::io::Error::other(crate::t!("clients.invalidConfig")))?;
            let compatible = language_models
                .entry("openai_compatible")
                .or_insert_with(|| serde_json::json!({}));
            let compatible = compatible.as_object_mut().ok_or_else(|| std::io::Error::other(crate::t!("clients.invalidConfig")))?;
            compatible.insert(PROVIDER.to_string(), provider);
        }
        Shape::ContinueModel => {
            let entry = serde_json::json!({
                "title": PROVIDER,
                "provider": "openai",
                "apiBase": base,
                "apiKey": key,
                "models": [],
            });
            let models = obj
                .entry("models")
                .or_insert_with(|| serde_json::json!([]));
            let models = models.as_array_mut().ok_or_else(|| std::io::Error::other(crate::t!("clients.invalidConfig")))?;
            models.retain(|m| m.get("title").and_then(|t| t.as_str()) != Some(PROVIDER));
            models.push(entry);
        }
    }
    let text = serde_json::to_string_pretty(&value).map_err(std::io::Error::other)?;
    let backup = backup(path)?;
    std::fs::write(path, text)?;
    Ok((backup, path.clone()))
}

/// Restores the newest backup over the client's config.
/// Returns the backup path that was restored.
pub fn restore(status: &ClientStatus) -> std::io::Result<PathBuf> {
    let backup = status.backup.clone().ok_or_else(|| {
        std::io::Error::from(std::io::ErrorKind::NotFound)
    })?;
    std::fs::copy(&backup, &status.path)?;
    Ok(backup)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_home(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cliproxy-gui-clients-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn apply_writes_each_shape_where_the_client_reads_it() {
        let home = temp_home("shapes");
        for kind in ["zed", "continue"] {
            let spec = CLIENTS.iter().find(|c| c.kind == kind).unwrap();
            let path = config_path(&home, spec);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, r#"{"theme":"One Dark"}"#).unwrap();
            let status = detect(&home).into_iter().find(|c| c.kind == kind).unwrap();
            assert!(status.installed && !status.configured);
            apply(&status, "http://localhost:8317/v1", "sk-test").unwrap();
            let after = detect(&home).into_iter().find(|c| c.kind == kind).unwrap();
            assert!(after.configured, "{kind} not configured");
            let value = read_json(&path).unwrap();
            assert_eq!(value["theme"], "One Dark");
            match kind {
                "zed" => {
                    assert_eq!(value["language_models"]["openai_compatible"][PROVIDER]["api_url"], "http://localhost:8317/v1");
                    assert_eq!(value["language_models"]["openai_compatible"][PROVIDER]["api_key"], "sk-test");
                }
                _ => {
                    let entry = models(&value).unwrap().iter().find(|m| m["title"] == PROVIDER).unwrap().clone();
                    assert_eq!(entry["apiBase"], "http://localhost:8317/v1");
                    assert_eq!(entry["apiKey"], "sk-test");
                    // Re-applying replaces the entry instead of duplicating it.
                    apply(&after, "http://localhost:8317/v1", "sk-test").unwrap();
                    let count = models(&read_json(&path).unwrap()).unwrap().iter().filter(|m| m["title"] == PROVIDER).count();
                    assert_eq!(count, 1);
                }
            }
            restore(&after).unwrap();
            assert_eq!(read_json(&path).unwrap()["theme"], "One Dark");
        }
    }

    #[test]
    fn detect_marks_missing_clients() {
        let home = temp_home("detect");
        let found = detect(&home);
        assert_eq!(found.len(), CLIENTS.len());
        assert!(found.iter().all(|c| !c.installed && !c.configured && c.backup.is_none()));
    }

    #[test]
    fn apply_merges_env_and_restore_reverts() {
        let home = temp_home("apply");
        let claude = &CLIENTS[0];
        let path = config_path(&home, claude);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"model":"opus","env":{"KEEP":"1"}}"#).unwrap();

        let status = detect(&home).into_iter().find(|c| c.kind == claude.kind).unwrap();
        assert!(status.installed && !status.configured);

        let (backup, written) = apply(&status, "http://localhost:8317", "sk-test").unwrap();
        assert_eq!(written, path);
        assert!(backup.exists());

        let after = detect(&home).into_iter().find(|c| c.kind == claude.kind).unwrap();
        assert!(after.configured);
        assert_eq!(after.backup.as_ref(), Some(&backup));

        let value = read_json(&path).unwrap();
        assert_eq!(value["model"], "opus");
        assert_eq!(value["env"]["KEEP"], "1");
        assert_eq!(value["env"]["ANTHROPIC_BASE_URL"], "http://localhost:8317");
        assert_eq!(value["env"]["OPENAI_API_KEY"], "sk-test");

        restore(&after).unwrap();
        let reverted = read_json(&path).unwrap();
        assert_eq!(reverted["env"]["KEEP"], "1");
        assert!(reverted["env"].get(MANAGED).is_none());
    }

    #[test]
    fn apply_preserves_malformed_files_and_previous_backups() {
        let home = temp_home("malformed");
        let status = detect(&home).remove(0);
        std::fs::create_dir_all(status.path.parent().unwrap()).unwrap();
        for original in ["{", "[]", r#"{"env":42}"#] {
            std::fs::write(&status.path, original).unwrap();
            assert!(apply(&status, "url", "key").is_err());
            assert_eq!(std::fs::read_to_string(&status.path).unwrap(), original);
            assert!(newest_backup(&status.path).is_none());
        }
    }

    #[test]
    fn restore_without_backup_fails() {
        let home = temp_home("nobackup");
        let status = detect(&home).into_iter().next().unwrap();
        assert!(restore(&status).is_err());
    }

    #[test]
    fn backups_are_ordered_by_stamp() {
        let home = temp_home("stamps");
        let path = home.join("settings.json");
        std::fs::write(&path, "{}").unwrap();
        std::fs::write(home.join("settings.json.bak-1"), "{}").unwrap();
        std::fs::write(home.join("settings.json.bak-2"), "{}").unwrap();
        assert_eq!(newest_backup(&path).unwrap(), home.join("settings.json.bak-2"));
    }
}
