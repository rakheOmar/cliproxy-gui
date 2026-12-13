//! Agent-client setup: detect installed coding agents and point their config at this proxy.
//!
//! Every write is backed up first (a timestamped copy next to the original), and a managed
//! entry is tagged with [`MANAGED`] so it can be replaced or removed without touching the
//! rest of the user's config.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::profiles::{create_private, replace_file};

/// How a client's config is shaped, so a write lands where that client actually reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// An `env` object of environment variables (Claude Code, Crush, Qwen).
    Env,
    /// A provider entry under `language_models.openai_compatible` (Zed).
    ZedProvider,
    /// A provider entry under `provider` (OpenCode).
    OpenCodeProvider,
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
    /// The config file on Windows when it differs from [`Self::file`], relative to home.
    pub windows_file: Option<&'static str>,
    pub shape: Shape,
}

/// The clients we know how to configure. Each entry's file and shape were checked
/// against that client's own configuration docs. Codex is not listed: its config is
/// TOML (`~/.codex/config.toml`), which this JSON-only writer cannot merge safely.
pub const CLIENTS: &[ClientSpec] = &[
    ClientSpec { name: "Claude Code", kind: "claude-code", file: ".claude/settings.json", windows_file: None, shape: Shape::Env },
    ClientSpec { name: "OpenCode", kind: "opencode", file: ".config/opencode/opencode.json", windows_file: None, shape: Shape::OpenCodeProvider },
    ClientSpec { name: "Crush", kind: "crush", file: ".config/crush/crush.json", windows_file: None, shape: Shape::Env },
    ClientSpec { name: "Qwen Code", kind: "qwen-code", file: ".qwen/settings.json", windows_file: None, shape: Shape::Env },
    ClientSpec { name: "Zed", kind: "zed", file: ".config/zed/settings.json", windows_file: Some("AppData/Roaming/Zed/settings.json"), shape: Shape::ZedProvider },
    ClientSpec { name: "Continue", kind: "continue", file: ".continue/config.json", windows_file: None, shape: Shape::ContinueModel },
];

/// The name of this app's provider entry in multi-provider client configs.
pub const PROVIDER: &str = "cliproxy-gui";

/// Marks an entry as written by this app (a string, since client `env` blocks are string-valued).
pub const MANAGED: &str = "cliproxy-gui";

/// The value [`MANAGED`] carries in a managed entry.
pub const MANAGED_VALUE: &str = "1";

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
    match spec.windows_file {
        Some(file) if cfg!(windows) => home.join(file),
        _ => home.join(spec.file),
    }
}

/// The `env` block a managed client entry sets.
pub fn managed_env(base: &str, key: &str) -> serde_json::Value {
    serde_json::json!({
        "ANTHROPIC_BASE_URL": base,
        "ANTHROPIC_API_KEY": key,
        "OPENAI_BASE_URL": openai_base(base),
        "OPENAI_API_KEY": key,
        MANAGED: MANAGED_VALUE,
    })
}

/// OpenAI-compatible SDKs append `/chat/completions` to the supplied base URL.
fn openai_base(base: &str) -> String {
    let base = base.trim_end_matches('/');
    if base.ends_with("/v1") { base.to_string() } else { format!("{base}/v1") }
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
            if best.as_ref().is_none_or(|(b, _)| stamp > *b) && entry.file_type().is_ok_and(|t| t.is_file()) {
                best = Some((stamp, entry.path()));
            }
        }
    }
    best.map(|(_, p)| p)
}

/// Copies `path` to a fresh backup, returning it. A missing file backs up as empty JSON.
pub fn backup(path: &Path) -> io::Result<PathBuf> {
    let data = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if let Some(dir) = path.parent() { std::fs::create_dir_all(dir)?; }
            b"{}".to_vec()
        }
        Err(e) => return Err(e),
    };
    let mut stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    loop {
        let candidate = path.with_file_name(format!("{name}.bak-{stamp}"));
        match create_private(&candidate) {
            Ok(mut file) => {
                if let Err(e) = file.write_all(&data).and_then(|_| file.sync_all()) {
                    drop(file);
                    let _ = std::fs::remove_file(candidate);
                    return Err(e);
                }
                return Ok(candidate);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => stamp += 1,
            Err(e) => return Err(e),
        }
    }
}

pub(crate) fn write_json(path: &Path, value: &serde_json::Value) -> io::Result<PathBuf> {
    let mut out = serde_json::to_string_pretty(value).map_err(io::Error::other)?;
    out.push('\n');
    let backup = backup(path)?;
    replace_file(path, |f| f.write_all(out.as_bytes()))?;
    Ok(backup)
}

/// Whether `value` carries this app's managed entry for `spec`'s shape.
fn is_configured(spec: &ClientSpec, value: &serde_json::Value) -> bool {
    match spec.shape {
        Shape::Env => owned(&value["env"]),
        Shape::ZedProvider => owned(&value["language_models"]["openai_compatible"][PROVIDER]),
        Shape::OpenCodeProvider => owned_opencode(&value["provider"][PROVIDER]),
        Shape::ContinueModel => models(value).is_some_and(|models| {
            models.iter().any(|m| m["title"] == PROVIDER && owned(m))
        }),
    }
}

/// Whether `entry` was written by this app (it carries the managed marker).
fn owned(entry: &serde_json::Value) -> bool {
    entry.get(MANAGED).and_then(|m| m.as_str()) == Some(MANAGED_VALUE)
}

// OpenCode rejects unknown top-level provider fields. Accept the old marker for migration.
fn owned_opencode(entry: &serde_json::Value) -> bool {
    owned(entry) || owned(&entry["options"])
}

/// The `models` array of a Continue config.
fn models(value: &serde_json::Value) -> Option<&Vec<serde_json::Value>> {
    value.get("models").and_then(|m| m.as_array())
}

/// Merges the managed entry into the client's config, backing the file up first.
/// Returns the backup path and the written config path.
pub fn apply(status: &ClientStatus, base: &str, key: &str) -> std::io::Result<(PathBuf, PathBuf)> {
    let path = &status.path;
    let shape = CLIENTS.iter().find(|c| c.kind == status.kind).ok_or_else(|| io::Error::other(crate::t!("clients.notFound")))?.shape;
    let base = base.trim().trim_end_matches('/');
    let key = key.trim();
    if base.is_empty() || key.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, crate::t!("error.baseUrlRequired")));
    }
    let mut value = read_json(path)?;
    let obj = value.as_object_mut().ok_or_else(|| std::io::Error::other(crate::t!("clients.invalidConfig")))?;
    match shape {
        Shape::Env => {
            let env = obj.entry("env").or_insert_with(|| serde_json::json!({}));
            let env = env.as_object_mut().ok_or_else(|| std::io::Error::other(crate::t!("clients.invalidConfig")))?;
            for (k, v) in managed_env(base.strip_suffix("/v1").unwrap_or(base), key).as_object().into_iter().flatten() {
                env.insert(k.clone(), v.clone());
            }
        }
        Shape::ZedProvider => {
            let language_models = obj
                .entry("language_models")
                .or_insert_with(|| serde_json::json!({}));
            let language_models = language_models.as_object_mut().ok_or_else(|| std::io::Error::other(crate::t!("clients.invalidConfig")))?;
            let compatible = language_models
                .entry("openai_compatible")
                .or_insert_with(|| serde_json::json!({}));
            let compatible = compatible.as_object_mut().ok_or_else(|| std::io::Error::other(crate::t!("clients.invalidConfig")))?;
            if compatible.get(PROVIDER).is_some_and(|entry| !owned(entry)) {
                return Err(std::io::Error::other(crate::t!("clients.providerExists")));
            }
            let provider = compatible.entry(PROVIDER).or_insert_with(|| serde_json::json!({"available_models": []}));
            provider["api_url"] = openai_base(base).into();
            provider["api_key"] = key.into();
            provider[MANAGED] = MANAGED_VALUE.into();
        }
        Shape::OpenCodeProvider => {
            let providers = obj.entry("provider").or_insert_with(|| serde_json::json!({}));
            let providers = providers.as_object_mut().ok_or_else(|| std::io::Error::other(crate::t!("clients.invalidConfig")))?;
            if providers.get(PROVIDER).is_some_and(|entry| !owned_opencode(entry)) {
                return Err(std::io::Error::other(crate::t!("clients.providerExists")));
            }
            let provider = providers.entry(PROVIDER).or_insert_with(|| serde_json::json!({
                "npm": "@ai-sdk/openai-compatible", "name": "CLIProxy", "models": {},
            }));
            let provider = provider.as_object_mut().ok_or_else(|| io::Error::other(crate::t!("clients.invalidConfig")))?;
            provider.remove(MANAGED);
            let options = provider.entry("options").or_insert_with(|| serde_json::json!({}));
            if !options.is_object() { return Err(io::Error::other(crate::t!("clients.invalidConfig"))); }
            options["baseURL"] = openai_base(base).into();
            options["apiKey"] = key.into();
            options[MANAGED] = MANAGED_VALUE.into();
        }
        Shape::ContinueModel => {
            // The legacy Continue format takes one model id per entry; AUTODETECT
            // asks Continue to list what the endpoint serves.
            let models = obj
                .entry("models")
                .or_insert_with(|| serde_json::json!([]));
            let models = models.as_array_mut().ok_or_else(|| std::io::Error::other(crate::t!("clients.invalidConfig")))?;
            if models.iter().any(|m| m.get("title").and_then(|t| t.as_str()) == Some(PROVIDER) && !owned(m)) {
                return Err(std::io::Error::other(crate::t!("clients.providerExists")));
            }
            if let Some(entry) = models.iter_mut().find(|m| m["title"] == PROVIDER) {
                entry["apiBase"] = openai_base(base).into();
                entry["apiKey"] = key.into();
            } else {
                models.push(serde_json::json!({
                    "title": PROVIDER, "provider": "openai", "model": "AUTODETECT",
                    "apiBase": openai_base(base), "apiKey": key, MANAGED: MANAGED_VALUE,
                }));
            }
        }
    }
    let backup = write_json(path, &value)?;
    Ok((backup, path.clone()))
}

/// Restores the newest backup over the client's config.
/// Returns the backup path that was restored.
pub fn restore(status: &ClientStatus) -> std::io::Result<PathBuf> {
    let source = status.backup.clone().ok_or_else(|| {
        std::io::Error::from(std::io::ErrorKind::NotFound)
    })?;
    let data = std::fs::read_to_string(&source)?;
    if !data.trim().is_empty() && !serde_json::from_str::<serde_json::Value>(&data).is_ok_and(|v| v.is_object()) {
        return Err(io::Error::other(crate::t!("clients.invalidConfig")));
    }
    if status.path.try_exists()? { backup(&status.path)?; }
    replace_file(&status.path, |f| f.write_all(data.as_bytes()))?;
    Ok(source)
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
        for kind in ["zed", "opencode", "continue"] {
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
                "opencode" => {
                    assert_eq!(value["provider"][PROVIDER]["options"]["baseURL"], "http://localhost:8317/v1");
                    assert_eq!(value["provider"][PROVIDER]["options"]["apiKey"], "sk-test");
                }
                _ => {
                    let entry = models(&value).unwrap().iter().find(|m| m["title"] == PROVIDER).unwrap().clone();
                    assert_eq!(entry["apiBase"], "http://localhost:8317/v1");
                    assert_eq!(entry["apiKey"], "sk-test");
                    assert_eq!(entry["model"], "AUTODETECT");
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
        assert_eq!(value["env"][MANAGED], "1");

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
    fn reapply_keeps_custom_models_and_migrates_provider_marker() {
        let home = temp_home("reapply");
        let status = detect(&home).into_iter().find(|c| c.kind == "opencode").unwrap();
        std::fs::create_dir_all(status.path.parent().unwrap()).unwrap();
        let original = serde_json::json!({"provider":{PROVIDER:{MANAGED:"1","models":{"x":{}},"options":{"timeout":500}}}});
        std::fs::write(&status.path, original.to_string()).unwrap();
        assert!(apply(&status, "http://localhost:8317", " ").is_err());
        apply(&status, "http://localhost:8317/", "new").unwrap();
        let value = read_json(&status.path).unwrap();
        let provider = &value["provider"][PROVIDER];
        assert!(provider.get(MANAGED).is_none());
        assert_eq!(provider["models"], original["provider"][PROVIDER]["models"]);
        assert_eq!(provider["options"]["timeout"], 500);
        assert_eq!(provider["options"]["baseURL"], "http://localhost:8317/v1");
        assert_eq!(provider["options"]["apiKey"], "new");
    }

    #[test]
    fn corrupt_backup_does_not_replace_config() {
        let home = temp_home("bad-backup");
        let mut status = detect(&home).remove(0);
        std::fs::create_dir_all(status.path.parent().unwrap()).unwrap();
        std::fs::write(&status.path, "{}").unwrap();
        status.backup = Some(backup(&status.path).unwrap());
        std::fs::write(status.backup.as_ref().unwrap(), "{").unwrap();
        assert!(restore(&status).is_err());
        assert_eq!(std::fs::read_to_string(&status.path).unwrap(), "{}");
    }

    #[test]
    fn apply_refuses_to_replace_unowned_entries() {
        let home = temp_home("owned");
        for kind in ["zed", "opencode"] {
            let spec = CLIENTS.iter().find(|c| c.kind == kind).unwrap();
            let path = config_path(&home, spec);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let original = match kind {
                "zed" => format!(
                    r#"{{"language_models":{{"openai_compatible":{{"{PROVIDER}":{{"api_url":"https://mine.example"}}}}}}}}"#
                ),
                _ => format!(r#"{{"provider":{{"{PROVIDER}":{{"name":"Mine"}}}}}}"#),
            };
            std::fs::write(&path, &original).unwrap();
            let status = detect(&home).into_iter().find(|c| c.kind == kind).unwrap();
            assert!(!status.configured);
            assert!(apply(&status, "http://localhost:8317/v1", "sk-test").is_err(), "{kind} overwrote a user entry");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        }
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
