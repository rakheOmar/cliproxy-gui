//! The CLIProxyAPI Management API (v8) over HTTP: a small typed client for the routes the app
//! uses. Requests are blocking and are meant to run on Rune's worker pool (see `jobs`).

use serde_json::Value;

/// Where a server lives and how to authenticate to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub base: String,
    pub key: String,
}

impl Target {
    pub fn new(base: impl Into<String>, key: impl Into<String>) -> Self {
        let base = base.into().trim().trim_end_matches('/').to_string();
        let key = key.into().trim().to_string();
        Self { base, key }
    }

    /// The management root, e.g. `http://localhost:8317/v8/management`.
    fn root(&self) -> String {
        format!("{}/v8/management", self.base)
    }

    fn send(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, ApiError> {
        let url = format!("{}{}", self.root(), path);
        // Never follow redirects with the management credential.
        static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
        let agent = AGENT.get_or_init(|| ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_global(Some(std::time::Duration::from_secs(15)))
            .build().into());
        let empty = Value::Object(Default::default());
        fn auth<B>(req: ureq::RequestBuilder<B>, key: &str) -> ureq::RequestBuilder<B> {
            req.header("Authorization", format!("Bearer {key}"))
        }
        fn json<B>(req: ureq::RequestBuilder<B>) -> ureq::RequestBuilder<B> {
            req.header("Content-Type", "application/json")
        }
        let sent = match (method, body) {
            ("GET", _) => auth(agent.get(&url), &self.key).call(),
            ("POST", Some(credential)) if path == "/oauth/import?provider=vertex" => {
                // Compact JSON cannot contain a literal CRLF boundary line.
                let boundary = "cliproxy-gui-vertex";
                let file = format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"vertex.json\"\r\nContent-Type: application/json\r\n\r\n{credential}\r\n--{boundary}--\r\n");
                auth(agent.post(&url), &self.key)
                    .header("Content-Type", format!("multipart/form-data; boundary={boundary}"))
                    .send(file)
            }
            ("DELETE", None) => auth(agent.delete(&url), &self.key).call(),
            ("DELETE", Some(b)) => json(auth(agent.delete(&url).force_send_body(), &self.key)).send(b.to_string()),
            ("PATCH", b) => json(auth(agent.patch(&url), &self.key)).send(b.unwrap_or(&empty).to_string()),
            ("PUT", b) => json(auth(agent.put(&url), &self.key)).send(b.unwrap_or(&empty).to_string()),
            (_, b) => json(auth(agent.post(&url), &self.key)).send(b.unwrap_or(&empty).to_string()),
        };
        let mut resp = match sent {
            Ok(r) => r,
            Err(e) => return Err(ApiError::Transport(e.to_string())),
        };
        let status = resp.status().as_u16();
        let body = resp.body_mut().read_to_string().map_err(|e| ApiError::Transport(e.to_string()))?;
        let value = if status == 200 && (path == "/config.yaml" || path.starts_with("/observability/logs/requests/")) {
            Value::String(body)
        } else if matches!(status, 204 | 205) {
            Value::Null
        } else {
            match serde_json::from_str(&body) {
                Ok(v) => v,
                Err(e) if (200..=299).contains(&status) => {
                    return Err(ApiError::Invalid(e.to_string()));
                }
                Err(_) => Value::String(body),
            }
        };
        match status {
            200..=299 if path == "/server/server-id" => {
                if value.get("server-id").and_then(Value::as_str).is_none_or(|id| id.trim().is_empty()) {
                    return Err(ApiError::Invalid(crate::t!("error.response").into()));
                }
                Ok(resp.headers().get("X-CPA-VERSION").and_then(|v| v.to_str().ok()).map_or(Value::Null, |v| Value::String(v.into())))
            }
            200..=299 => Ok(value),
            401 => Err(ApiError::Status { status, code: "unauthorized".into(), message: crate::t!("error.unauthorized").into() }),
            403 => Err(ApiError::Status { status, code: "forbidden".into(), message: crate::t!("error.forbidden").into() }),
            _ => {
                let (code, message) = explain(&value);
                Err(ApiError::Status { status, code, message })
            }
        }
    }

    fn get(&self, path: &str) -> Result<Value, ApiError> {
        self.send("GET", path, None)
    }
}

/// The server's whole config document.
pub fn config(t: &Target) -> Result<Value, ApiError> {
    t.get("/config")
}

fn node_path(path: &str) -> Result<String, ApiError> {
    let mut url = String::from("/config");
    for segment in path.trim_matches('/').split('/') {
        if matches!(segment, "" | "." | "..") {
            return Err(ApiError::Invalid(crate::t!("error.path").into()));
        }
        url.push('/');
        url.push_str(&encode(segment));
    }
    Ok(url)
}

/// One node of the config, by its path (`/config/<path>`).
pub fn config_path(t: &Target, path: &str) -> Result<Value, ApiError> {
    t.get(&node_path(path)?)
}

/// Replaces the config node at `path` with `value` (`PUT`).
pub fn config_put(t: &Target, path: &str, value: &Value) -> Result<Value, ApiError> {
    t.send("PUT", &node_path(path)?, Some(value))
}

/// Deep-merges `value` into the config node at `path` (`PATCH`).
pub fn config_patch(t: &Target, path: &str, value: &Value) -> Result<Value, ApiError> {
    t.send("PATCH", &node_path(path)?, Some(value))
}

/// Removes the config field at `path` (`DELETE`).
pub fn config_delete(t: &Target, path: &str) -> Result<Value, ApiError> {
    t.send("DELETE", &node_path(path)?, None)
}

/// The whole config file as YAML.
pub fn config_yaml(t: &Target) -> Result<String, ApiError> {
    let v = t.get("/config.yaml")?;
    Ok(match v {
        Value::String(s) => s,
        other => other.to_string(),
    })
}

/// Check the management connection without requiring access to the release feed.
pub fn ping(t: &Target) -> Result<Value, ApiError> {
    t.get("/server/server-id")
}

/// Latest published version.
pub fn latest_version(t: &Target) -> Result<Value, ApiError> {
    t.get("/server/latest-version")
}

/// Recent log lines, newest window first; pass the previous `next-cursor` to continue.
pub fn logs(t: &Target, after: Option<&str>, limit: Option<u32>) -> Result<Value, ApiError> {
    let mut q = Vec::new();
    if let Some(a) = after {
        q.push(format!("cursor={}", encode(a)));
    }
    if let Some(l) = limit {
        q.push(format!("limit={l}"));
    }
    let q = if q.is_empty() { String::new() } else { format!("?{}", q.join("&")) };
    t.get(&format!("/observability/logs{q}"))
}

/// Metadata for the available request error log files.
pub fn error_logs(t: &Target) -> Result<Value, ApiError> {
    t.get("/observability/logs/errors")
}

/// Clears the server's buffered log lines.
pub fn logs_clear(t: &Target) -> Result<Value, ApiError> {
    t.send("DELETE", "/observability/logs", None)
}

/// One request record by id.
pub fn request(t: &Target, id: &str) -> Result<Value, ApiError> {
    t.get(&format!("/observability/logs/requests/{}", encode(id)))
}

/// Sends one API call through the server's own request pipeline.
pub fn request_api_call(t: &Target, body: &Value) -> Result<Value, ApiError> {
    t.send("POST", "/requests/api-call", Some(body))
}

/// The queued usage records (routing view), up to `count`.
pub fn usage_queue(t: &Target, count: u32) -> Result<Value, ApiError> {
    t.get(&format!("/observability/usage/queue?count={count}"))
}

/// Per client API key usage totals.
pub fn usage_api_keys(t: &Target) -> Result<Value, ApiError> {
    t.get("/observability/usage/api-keys")
}

/// Every configured credential.
pub fn credentials(t: &Target) -> Result<Value, ApiError> {
    t.get("/credentials")
}

/// Enables or disables a credential by name.
pub fn credential_status(t: &Target, name: &str, disabled: bool) -> Result<Value, ApiError> {
    t.send("PATCH", "/credentials/status", Some(&serde_json::json!({ "name": name, "disabled": disabled })))
}

/// Deletes one credential, or every credential with `all`.
pub fn credential_delete(t: &Target, name: &str, all: bool) -> Result<Value, ApiError> {
    if all {
        t.send("DELETE", "/credentials?all=true", None)
    } else {
        t.send("DELETE", &format!("/credentials?name={}", encode(name)), None)
    }
}

/// The models one credential offers.
pub fn credential_models(t: &Target, name: &str) -> Result<Value, ApiError> {
    t.get(&format!("/credentials/models?name={}", encode(name)))
}

/// Refreshes one credential's token.
pub fn credential_refresh(t: &Target, name: &str) -> Result<Value, ApiError> {
    t.send("POST", "/credentials/refresh", Some(&serde_json::json!({ "name": name })))
}

/// Starts an OAuth flow for `provider`; returns `{ status, url, state, ... }`.
pub fn oauth_auth_url(t: &Target, provider: &str) -> Result<Value, ApiError> {
    t.get(&format!("/oauth/auth-url?provider={}&is_webui=true", encode(provider)))
}

/// Polls an OAuth flow by state; `{ status: wait|ok|error }`.
pub fn oauth_status(t: &Target, state: &str) -> Result<Value, ApiError> {
    t.get(&format!("/oauth/status?state={}", encode(state)))
}

/// Cancels an OAuth session.
pub fn oauth_cancel(t: &Target, state: &str) -> Result<Value, ApiError> {
    t.send("DELETE", &format!("/oauth/session?state={}", encode(state)), None)
}

/// Imports a Vertex service-account credential from its JSON.
pub fn oauth_import_vertex(t: &Target, credential: &Value) -> Result<Value, ApiError> {
    t.send("POST", "/oauth/import?provider=vertex", Some(credential))
}

/// Resets a credential's routing cooldown.
pub fn cooldown_reset(t: &Target, index: &str) -> Result<Value, ApiError> {
    t.send("POST", "/routing/cooldown/reset", Some(&serde_json::json!({"auth_index": index})))
}

/// The model definitions a channel exposes.
pub fn model_definitions(t: &Target, channel: &str) -> Result<Value, ApiError> {
    t.get(&format!("/routing/model-definitions/{}", encode(channel)))
}

/// Installed plugins.
pub fn plugins(t: &Target) -> Result<Value, ApiError> {
    t.get("/plugins")
}

/// The plugin store catalog.
pub fn plugin_store(t: &Target) -> Result<Value, ApiError> {
    t.get("/plugins/store")
}

/// Installs a store plugin.
pub fn plugin_install(t: &Target, id: &str, source: &str) -> Result<Value, ApiError> {
    let mut path = format!("/plugins/store/{}/install", encode(id));
    if !source.is_empty() { path.push_str(&format!("?source={}", encode(source))); }
    t.send("POST", &path, None)
}

/// Removes a plugin.
pub fn plugin_remove(t: &Target, id: &str) -> Result<Value, ApiError> {
    t.send("DELETE", &format!("/plugins/{}", encode(id)), None)
}

/// A plugin's quota for one auth index.
pub fn plugin_quota(t: &Target, id: &str, auth_index: &str) -> Result<Value, ApiError> {
    t.get(&quota_path(id, auth_index))
}

/// Clears a plugin's quota.
pub fn plugin_quota_clear(t: &Target, id: &str, auth_index: &str) -> Result<Value, ApiError> {
    t.send("DELETE", &quota_path(id, auth_index), None)
}

fn quota_path(id: &str, auth_index: &str) -> String {
    format!("/plugins/{}/quota?auth_index={}", encode(id), encode(auth_index))
}

/// What a failed request was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApiError {
    /// The server could not be reached at all.
    Transport(String),
    Invalid(String),
    Local(String),
    /// It answered with a refusal.
    Status { status: u16, code: String, message: String },
}

impl ApiError {
    pub fn is_refused(&self) -> bool {
        matches!(self, ApiError::Status { status: 401 | 403, .. })
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Transport(e) => f.write_str(&crate::t!("error.transport", error = e)),
            ApiError::Invalid(e) | ApiError::Local(e) => f.write_str(e),
            ApiError::Status { status, code, message } => write!(f, "{status} {code}: {message}"),
        }
    }
}

/// The Management API's error bodies: `{ "error": "<code>", ... }` with an optional message.
fn explain(v: &Value) -> (String, String) {
    let code = v
        .get("error")
        .or_else(|| v.get("code"))
        .and_then(Value::as_str)
        .unwrap_or("request_failed")
        .to_string();
    let message = v
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_else(|| match code.as_str() {
            "not_found" => crate::t!("error.notFound"),
            "invalid_path" => crate::t!("error.path"),
            _ => crate::t!("error.refused"),
        })
        .to_string();
    (code, message)
}

/// Fetches any public JSON document (no management key), e.g. a release listing.
pub fn public_json(url: &str) -> Result<Value, ApiError> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(std::time::Duration::from_secs(15)))
        .build().into();
    let mut resp = agent
        .get(url)
        .header("Accept", "application/json")
        .header("User-Agent", format!("cliproxy-gui/{}", env!("CARGO_PKG_VERSION")))
        .call()
        .map_err(|e| ApiError::Transport(e.to_string()))?;
    let status = resp.status().as_u16();
    let body = resp.body_mut().read_to_string().map_err(|e| ApiError::Transport(e.to_string()))?;
    if !(200..=299).contains(&status) {
        return Err(ApiError::Status { status, code: "http".into(), message: body.chars().take(300).collect() });
    }
    serde_json::from_str(&body).map_err(|e| ApiError::Invalid(e.to_string()))
}

/// Downloads a public file (no management key) to `path`, streaming it instead of
/// buffering, with a timeout sized for large binaries. Returns the written path.
pub fn public_download(url: &str, path: &std::path::Path) -> Result<std::path::PathBuf, ApiError> {
    use std::io::{ErrorKind, Read};
    const LIMIT: u64 = 1024 * 1024 * 1024;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(std::time::Duration::from_secs(600)))
        .build()
        .into();
    let mut resp = agent
        .get(url)
        .header("User-Agent", format!("cliproxy-gui/{}", env!("CARGO_PKG_VERSION")))
        .call()
        .map_err(|e| ApiError::Transport(e.to_string()))?;
    let status = resp.status().as_u16();
    if status != 200 {
        let body = resp.body_mut().read_to_string().unwrap_or_default();
        return Err(ApiError::Status { status, code: "http".into(), message: body.chars().take(300).collect() });
    }
    let length = resp.headers().get("content-length").and_then(|h| h.to_str().ok()).and_then(|s| s.parse::<u64>().ok());
    if length.is_some_and(|size| size > LIMIT) {
        return Err(ApiError::Invalid(std::io::Error::from(ErrorKind::FileTooLarge).to_string()));
    }
    crate::profiles::replace_file(path, |file| {
        let written = std::io::copy(&mut resp.body_mut().as_reader().take(LIMIT + 1), file)?;
        if written > LIMIT { return Err(ErrorKind::FileTooLarge.into()); }
        if written == 0 || length.is_some_and(|size| size != written) { return Err(ErrorKind::UnexpectedEof.into()); }
        Ok(())
    }).map_err(|e| ApiError::Local(e.to_string()))?;
    Ok(path.to_path_buf())
}

/// Percent-encodes a query value (RFC 3986 unreserved characters stay).
fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::Mock;

    /// A running mock server and a target pointed at it; keep both alive for the test.
    fn mock() -> (Mock, Target) {
        let mock = Mock::start();
        let target = mock.target();
        (mock, target)
    }

    #[test]
    fn target_normalizes_url_and_key() {
        let t = Target::new(" http://localhost:8317/ ", " secret ");
        assert_eq!(t.base, "http://localhost:8317");
        assert_eq!(t.key, "secret");
    }

    #[test]
    fn encode_escapes_specials() {
        assert_eq!(encode("a b/c?d"), "a%20b%2Fc%3Fd");
    }

    #[test]
    fn explain_reads_error_bodies() {
        let (code, message) = explain(&serde_json::json!({ "error": "not_found" }));
        assert_eq!(code, "not_found");
        assert_eq!(message, crate::t!("error.notFound"));
        let (_, detail) = explain(&serde_json::json!({"error":"not_found", "message":"missing plugin"}));
        assert_eq!(detail, "missing plugin");
    }

    #[test]
    fn config_routes() {
        let (_mock, t) = mock();
        let whole = config(&t).unwrap();
        assert_eq!(whole["config-version"], 8);
        assert_eq!(whole["server"]["port"], 8317);
        assert_eq!(whole["access"]["api-keys"][0], "k1");

        let node = config_path(&t, "/access/").unwrap();
        assert_eq!(node, whole["access"]);
        assert_eq!(config_path(&t, "server/port").unwrap(), 8317);

        let put = config_put(&t, "server", &serde_json::json!({ "port": 9000 })).unwrap();
        assert_eq!(put["path"], "server");
        assert_eq!(put["put"]["port"], 9000);

        let patch = config_patch(&t, "server", &serde_json::json!({ "debug": true })).unwrap();
        assert_eq!(patch["path"], "server");
        assert_eq!(patch["patch"]["debug"], true);

        let deleted = config_delete(&t, "server/debug").unwrap();
        assert_eq!(deleted["path"], "server/debug");
        assert_eq!(deleted["deleted"], true);

        let yaml = config_yaml(&t).unwrap();
        assert!(yaml.contains("port: 8317"), "{yaml}");

        assert_eq!(ping(&t).unwrap(), "v8.0.0");
        assert_eq!(latest_version(&t).unwrap()["latest-version"], "v8.1.0");
        assert_eq!(node_path("a/?x#y").unwrap(), "/config/a/%3Fx%23y");
        assert!(config_path(&t, "missing").is_err());
        assert!(config_delete(&t, "../credentials").is_err());
    }

    #[test]
    fn observability_routes() {
        let (_mock, t) = mock();
        let page = logs(&t, Some("c5"), Some(3)).unwrap();
        assert_eq!(page["lines"], serde_json::json!(["line 6", "line 7", "line 8"]));
        assert_eq!(page["line-count"], 3);
        assert_eq!(page["next-cursor"], "c8");

        let errors = error_logs(&t).unwrap();
        assert_eq!(errors["files"][0]["name"], "error-r1.log");
        let last = logs(&t, Some("c4294967295"), Some(1)).unwrap();
        assert_eq!(last["next-cursor"], "c4294967296");

        assert_eq!(logs_clear(&t).unwrap()["status"], "ok");

        let record = request(&t, "r1").unwrap();
        assert_eq!(record, "request: r1");

        let queue = usage_queue(&t, 4).unwrap();
        assert_eq!(queue.as_array().unwrap().len(), 4);

        let keys = usage_api_keys(&t).unwrap();
        let sent = request_api_call(&t, &serde_json::json!({ "model": "gemini-3-pro" })).unwrap();
        assert_eq!(sent["body"]["model"], "gemini-3-pro");
        assert_eq!(keys["demo"]["https://example.com|k1"]["success"], 3);
    }

    #[test]
    fn credential_routes() {
        let (_mock, t) = mock();
        let files = credentials(&t).unwrap();
        assert_eq!(files["files"][0]["name"], "alpha");

        let status = credential_status(&t, "alpha", true).unwrap();
        assert_eq!(status["name"], "alpha");
        assert_eq!(status["disabled"], true);

        let one = credential_delete(&t, "alpha", false).unwrap();
        assert_eq!(one["deleted"], "alpha");
        let all = credential_delete(&t, "", true).unwrap();
        assert_eq!(all["deleted"], "all");

        let models = credential_models(&t, "alpha").unwrap();
        assert_eq!(models["name"], "alpha");
        assert_eq!(models["models"], serde_json::json!(["m1", "m2"]));

        let refreshed = credential_refresh(&t, "alpha").unwrap();
        assert_eq!(refreshed["refreshed"], "alpha");
    }

    #[test]
    fn oauth_and_routing_routes() {
        let (_mock, t) = mock();
        let auth = oauth_auth_url(&t, "claude").unwrap();
        assert_eq!(auth["url"], "https://example.com/auth");
        assert_eq!(auth["state"], "s1");

        assert_eq!(oauth_status(&t, "s1").unwrap()["status"], "ok");
        assert_eq!(oauth_cancel(&t, "s1").unwrap()["cancelled"], true);
        let imported = oauth_import_vertex(&t, &serde_json::json!({ "type": "service_account" })).unwrap();
        assert_eq!(imported["provider"], "vertex");
        assert_eq!(imported["imported"]["type"], "service_account");
        assert_eq!(cooldown_reset(&t, "acc1").unwrap()["auth_index"], "acc1");

        let defs = model_definitions(&t, "codex").unwrap();
        assert_eq!(defs["channel"], "codex");
    }

    #[test]
    fn plugin_routes() {
        let (_mock, t) = mock();
        let installed = plugins(&t).unwrap();
        assert_eq!(installed["plugins"][0]["id"], "p1");

        let store = plugin_store(&t).unwrap();
        assert_eq!(store["plugins"][0]["name"], "Demo");

        let result = plugin_install(&t, "p1", "demo source").unwrap();
        assert_eq!(result["installed"], "p1");
        assert_eq!(result["source"], "demo source");
        assert_eq!(plugin_remove(&t, "p2").unwrap()["removed"], "p2");

        let quota = plugin_quota(&t, "p1", "acc 1").unwrap();
        assert_eq!(quota["auth_index"], "acc 1");
        assert_eq!(quota["quota"], 10);

        assert_eq!(plugin_quota_clear(&t, "p1", "acc 1").unwrap()["cleared"], true);
    }

    #[test]
    fn invalid_success_response_does_not_count_as_json() {
        let (_mock, t) = mock();
        assert!(matches!(t.get("/test/invalid-json"), Err(ApiError::Invalid(_))));
    }

    #[test]
    fn incomplete_update_keeps_the_previous_download() {
        let server = Mock::start();
        let path = std::env::temp_dir().join(format!("cliproxy-gui-download-{}", std::process::id()));
        std::fs::write(&path, "complete").unwrap();
        assert!(public_download(&format!("{}/test/truncated", server.base()), &path).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "complete");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn wrong_key_is_refused() {
        let mock = Mock::start();
        let t = Target::new(mock.base(), "wrong-key");
        let err = config(&t).unwrap_err();
        assert!(err.is_refused(), "{err:?}");
        match err {
            ApiError::Status { status: 401, code, .. } => assert_eq!(code, "unauthorized"),
            other => panic!("expected a 401 status error, got {other:?}"),
        }
    }

    #[test]
    fn unknown_path_is_404() {
        let (_mock, t) = mock();
        let err = t.get("/no-such-route").unwrap_err();
        match err {
            ApiError::Status { status, code, .. } => {
                assert_eq!(status, 404);
                assert_eq!(code, "not_found");
            }
            other => panic!("expected a 404 status error, got {other:?}"),
        }
    }

    /// Smoke test against a real CLIProxyAPI instance.
    /// Run with `CLIPROXY_REAL_URL` and `CLIPROXY_REAL_KEY` set:
    /// `cargo test real_server_smoke -- --ignored`
    #[test]
    #[ignore = "needs a running CLIProxyAPI instance"]
    fn real_server_smoke() {
        let base = std::env::var("CLIPROXY_REAL_URL").expect("CLIPROXY_REAL_URL");
        let key = std::env::var("CLIPROXY_REAL_KEY").expect("CLIPROXY_REAL_KEY");
        let t = Target::new(&base, &key);
        let whole = config(&t).unwrap();
        assert_eq!(whole["config-version"], 8, "{whole}");
        assert!(config_path(&t, "server").unwrap().get("port").is_some());
        assert!(latest_version(&t).is_ok());
        assert!(config_yaml(&t).is_ok());
        assert!(credentials(&t).unwrap().get("files").is_some());
        assert!(logs(&t, None, Some(5)).is_ok());
        let queue = usage_queue(&t, 5).unwrap();
        assert!(queue.is_array() || queue.get("count").is_some() || queue.get("items").is_some(), "{queue}");
        assert!(usage_api_keys(&t).is_ok());
        assert!(plugins(&t).is_ok());
        assert!(plugin_store(&t).is_ok());
        let call = request_api_call(&t, &serde_json::json!({ "method": "GET", "url": "http://127.0.0.1:18317/v1/models" }));
        eprintln!("api-call response: {call:?}");
        let call = call.unwrap();
        assert!(call.get("status_code").is_some(), "{call}");
        assert!(call.get("body").is_some(), "{call}");
        let wrong = Target::new(&t.base, "wrong-key");
        assert!(config(&wrong).unwrap_err().is_refused());
    }
}
