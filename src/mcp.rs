//! MCP servers and agent skills found in the known client files.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::clients;

/// A JSON file that can hold MCP server entries, with the key they live under.
pub struct HostSpec {
    pub label: &'static str,
    pub key: &'static str,
    /// Relative to the home directory, or to the working directory when `from_cwd`.
    pub file: &'static str,
    pub from_cwd: bool,
}

/// The MCP hosts this app knows about.
pub const HOSTS: &[HostSpec] = &[
    HostSpec { label: "Claude Code", key: "mcpServers", file: ".claude.json", from_cwd: false },
    HostSpec { label: "Claude Code (project)", key: "mcpServers", file: ".mcp.json", from_cwd: true },
    HostSpec { label: "OpenCode", key: "mcp", file: ".config/opencode/opencode.json", from_cwd: false },
    HostSpec { label: "Crush", key: "mcp", file: ".config/crush/crush.json", from_cwd: false },
];

/// One MCP server entry in a client file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Server {
    pub host: String,
    pub config_key: String,
    pub path: PathBuf,
    pub name: String,
    pub detail: String,
}

impl Server {
    /// A stable row identity across hosts that share a server name.
    pub fn key(&self) -> String {
        format!("{}-{}", self.host, self.name)
    }
}

/// One agent skill folder with its description.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Skill {
    pub name: String,
    pub path: PathBuf,
    pub description: String,
}

/// Every MCP server in the known host files.
pub fn detect() -> Vec<Server> {
    detect_in(&clients::home(), &std::env::current_dir().unwrap_or_default())
}

/// Every MCP server found in the known host files under `home` and `cwd`.
pub fn detect_in(home: &Path, cwd: &Path) -> Vec<Server> {
    let mut all = Vec::new();
    for host in HOSTS {
        let root = if host.from_cwd { cwd } else { home };
        all.extend(servers_in(&root.join(host.file), host.key, host.label));
    }
    all
}

/// The MCP server entries of one JSON file under `key`.
pub fn servers_in(path: &Path, key: &str, host: &str) -> Vec<Server> {
    let Ok(value) = clients::read_json(path) else { return Vec::new() };
    let Some(object) = value[key].as_object() else { return Vec::new() };
    let mut servers = Vec::new();
    let mut push = |key: &str, name: &str, entry: &serde_json::Value| {
        servers.push(Server { host: host.to_string(), config_key: key.to_string(), path: path.to_path_buf(), name: name.to_string(), detail: detail(entry) });
    };
    for (name, entry) in object {
        if host == "OpenCode" && name == "servers" {
            if let Some(nested) = entry.as_object() {
                for (id, server) in nested { push("mcp.servers", id, server); }
            }
        } else if host != "OpenCode" || name != "timeout" {
            push(key, name, entry);
        }
    }
    servers
}

/// A one-line transport summary: the URL, or the command line.
fn detail(entry: &serde_json::Value) -> String {
    if let Some(url) = entry.get("url").and_then(|v| v.as_str()) {
        return url.to_string();
    }
    if let Some(command) = entry["command"].as_array() {
        return command.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>().join(" ");
    }
    let command = entry.get("command").and_then(|v| v.as_str()).unwrap_or("");
    let args = entry
        .get("args")
        .and_then(|v| v.as_array())
        .map(|args| args.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>().join(" "))
        .unwrap_or_default();
    format!("{command} {args}").trim().to_string()
}

/// Removes one MCP server entry, backing the file up first.
pub fn remove(path: &Path, key: &str, name: &str) -> std::io::Result<PathBuf> {
    let text = fs::read_to_string(path)?;
    let mut value = serde_json::from_str::<serde_json::Value>(&text).map_err(std::io::Error::other)?;
    let entries = if key == "mcp.servers" { value.pointer_mut("/mcp/servers") } else { value.get_mut(key) };
    entries.and_then(|v| v.as_object_mut()).and_then(|obj| obj.remove(name))
        .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))?;
    clients::write_json(path, &value)
}

/// The path of a host's MCP file.
pub fn host_path(host: &HostSpec) -> PathBuf {
    let root = if host.from_cwd { std::env::current_dir().unwrap_or_default() } else { clients::home() };
    root.join(host.file)
}

/// Adds or replaces one MCP server entry under `key`, backing the file up first.
/// Returns the backup path (a missing file backs up as empty JSON).
pub fn add_server(path: &Path, key: &str, name: &str, entry: &serde_json::Value) -> std::io::Result<PathBuf> {
    let name = name.trim();
    if name.is_empty() || !entry.is_object() {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, crate::t!("mcp.invalidEntry")));
    }
    let mut value = clients::read_json(path)?;
    let root = value.as_object_mut().ok_or_else(|| std::io::Error::other(crate::t!("clients.invalidConfig")))?;
    let servers = root.entry(key.to_string()).or_insert_with(|| serde_json::json!({}));
    let opencode = key == "mcp" && path.ends_with("opencode.json");
    let servers = if opencode && (servers.get("servers").is_some() || servers.get("timeout").is_some() || matches!(name, "timeout" | "servers")) {
        let mcp = servers.as_object_mut().ok_or_else(|| std::io::Error::other(crate::t!("clients.invalidConfig")))?;
        mcp.entry("servers").or_insert_with(|| serde_json::json!({}))
    } else { servers };
    let Some(servers) = servers.as_object_mut() else {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, crate::t!("clients.invalidConfig")));
    };
    servers.insert(name.to_string(), entry.clone());
    clients::write_json(path, &value)
}

/// Every agent skill under `~/.claude/skills` and the project's `.claude/skills`.
pub fn skills() -> Vec<Skill> {
    let cwd = std::env::current_dir().unwrap_or_default();
    skills_in(&[clients::home().join(".claude/skills"), cwd.join(".claude/skills")])
}

/// The skills (folders holding a `SKILL.md`) under each directory.
pub fn skills_in(dirs: &[PathBuf]) -> Vec<Skill> {
    let mut all = Vec::new();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            let file = path.join("SKILL.md");
            if !file.is_file() {
                continue;
            }
            all.push(Skill {
                name: entry.file_name().to_string_lossy().into_owned(),
                description: fs::read_to_string(&file).map(|text| describe(&text)).unwrap_or_default(),
                path,
            });
        }
    }
    all.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.path.cmp(&b.path)));
    all.dedup_by(|a, b| a.path == b.path);
    all
}

/// The description from a SKILL.md: frontmatter `description:` or the first prose line.
fn describe(text: &str) -> String {
    let mut front = false;
    for line in text.lines() {
        let line = line.trim();
        if line == "---" {
            front = !front;
            continue;
        }
        if front {
            if let Some(rest) = line.strip_prefix("description:") {
                return rest.trim().trim_matches('"').chars().take(140).collect();
            }
        } else if !line.is_empty() && !line.starts_with('#') {
            return line.chars().take(140).collect();
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cliproxy-mcp-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn servers_parse_command_and_url() {
        let dir = temp("servers");
        let file = dir.join("conf.json");
        fs::write(&file, r#"{"mcpServers":{"fs":{"command":"npx","args":["-y","mcp-fs","."]},"web":{"url":"http://localhost:7777/sse"}}}"#).unwrap();
        let servers = servers_in(&file, "mcpServers", "Test");
        assert_eq!(servers.len(), 2);
        assert!(servers.iter().any(|s| s.name == "fs" && s.detail == "npx -y mcp-fs ."));
        assert!(servers.iter().any(|s| s.name == "web" && s.detail == "http://localhost:7777/sse"));
    }

    #[test]
    fn opencode_nested_servers_leave_timeout_settings_alone() {
        let file = temp("nested").join("opencode.json");
        fs::write(&file, r#"{"mcp":{"timeout":{"startup":55},"servers":{}}}"#).unwrap();
        add_server(&file, "mcp", "local", &serde_json::json!({"type":"local", "command":["npx", "-y", "demo"]})).unwrap();
        let entries = servers_in(&file, "mcp", "OpenCode");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].detail, "npx -y demo");
        remove(&file, &entries[0].config_key, &entries[0].name).unwrap();
        assert_eq!(clients::read_json(&file).unwrap()["mcp"], serde_json::json!({"timeout":{"startup":55},"servers":{}}));
    }

    #[test]
    fn remove_backs_up_and_keeps_the_rest() {
        let dir = temp("remove");
        let file = dir.join("conf.json");
        fs::write(&file, r#"{"mcpServers":{"a":{"command":"a"},"b":{"command":"b"}}}"#).unwrap();
        let entry = servers_in(&file, "mcpServers", "Test").remove(0);
        assert!(remove(&file, &entry.key(), &entry.name).is_err());
        let backup = remove(&file, &entry.config_key, &entry.name).unwrap();
        assert!(backup.exists());
        let value: serde_json::Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert!(value["mcpServers"].get("a").is_none());
        assert!(value["mcpServers"].get("b").is_some());
    }

    #[test]
    fn add_server_creates_and_merges() {
        let dir = temp("add");
        let file = dir.join("conf.json");
        let backup = add_server(&file, "mcpServers", "fs", &serde_json::json!({ "command": "npx" })).unwrap();
        assert!(backup.exists());
        let value: serde_json::Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(value["mcpServers"]["fs"]["command"], "npx");
        add_server(&file, "mcpServers", "web", &serde_json::json!({ "url": "http://x" })).unwrap();
        add_server(&file, "mcpServers", "fs", &serde_json::json!({ "command": "uvx" })).unwrap();
        let value: serde_json::Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(value["mcpServers"]["fs"]["command"], "uvx");
        assert_eq!(value["mcpServers"]["web"]["url"], "http://x");
    }

    #[test]
    fn add_server_rejects_bad_input() {
        let dir = temp("add-bad");
        let file = dir.join("conf.json");
        assert!(add_server(&file, "mcpServers", "  ", &serde_json::json!({})).is_err());
        assert!(add_server(&file, "mcpServers", "x", &serde_json::json!("nope")).is_err());
        fs::write(&file, r#"{"mcpServers": 5}"#).unwrap();
        assert!(add_server(&file, "mcpServers", "x", &serde_json::json!({})).is_err());
        fs::write(&file, "[]").unwrap();
        assert!(add_server(&file, "mcpServers", "x", &serde_json::json!({})).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "[]");
    }

    #[test]
    fn skills_read_the_frontmatter() {
        let dir = temp("skills");
        fs::create_dir_all(dir.join("alpha")).unwrap();
        fs::write(dir.join("alpha").join("SKILL.md"), "---\nname: alpha\ndescription: Does alpha things.\n---\n# Alpha\n").unwrap();
        fs::create_dir_all(dir.join("empty")).unwrap();
        let skills = skills_in(&[dir]);
        assert_eq!(skills.len(), 1);
        assert_eq!(skills[0].name, "alpha");
        assert_eq!(skills[0].description, "Does alpha things.");
    }

    #[test]
    fn describe_falls_back_to_prose() {
        assert_eq!(describe("# Title\n\nFirst prose line.\n"), "First prose line.");
    }
}
