//! A test-only mock of CLIProxyAPI's Management API: a tiny HTTP server on a free local port
//! that answers the routes `api` calls with deterministic JSON, so client tests need no real
//! server. Dropping the [`Mock`] stops the accept thread.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use serde_json::{Value, json};

use crate::api::Target;

/// The key a default mock accepts.
pub const KEY: &str = "test-key";

/// A running mock server. Drop it to stop the background thread.
pub struct Mock {
    base: String,
    addr: SocketAddr,
    key: String,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Mock {
    /// Starts a mock that accepts [`KEY`].
    pub fn start() -> Mock {
        Mock::with_key(KEY)
    }

    /// Starts a mock that accepts only `key`.
    pub fn with_key(key: &str) -> Mock {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind the mock server");
        let addr = listener.local_addr().expect("the mock server's address");
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let key = key.to_string();
        let serving_key = key.clone();
        let thread = std::thread::spawn(move || {
            while !flag.load(Ordering::SeqCst) {
                let Ok((stream, _)) = listener.accept() else { break };
                if flag.load(Ordering::SeqCst) {
                    break;
                }
                let _ = serve(stream, &serving_key);
            }
        });
        Mock { base: format!("http://{addr}"), addr, key, stop, thread: Some(thread) }
    }

    /// The server's base URL, e.g. `http://127.0.0.1:54321`.
    pub fn base(&self) -> &str {
        &self.base
    }

    /// A [`Target`] pointing at this mock and authenticated with its key.
    pub fn target(&self) -> Target {
        Target::new(self.base.as_str(), self.key.as_str())
    }
}

impl Drop for Mock {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the accept loop so it sees the flag and exits.
        let _ = TcpStream::connect(self.addr);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// One reply: status, content type and body.
struct Reply {
    status: u16,
    content_type: &'static str,
    body: String,
}

fn json_reply(status: u16, value: Value) -> Reply {
    Reply { status, content_type: "application/json", body: value.to_string() }
}

fn ok(value: Value) -> Reply {
    json_reply(200, value)
}

fn not_found() -> Reply {
    json_reply(404, json!({ "error": "not_found", "message": "No such endpoint." }))
}

/// Reads one request, routes it, and writes the reply.
fn serve(stream: TcpStream, key: &str) -> std::io::Result<()> {
    let timeout = Some(std::time::Duration::from_secs(2));
    stream.set_read_timeout(timeout)?;
    stream.set_write_timeout(timeout)?;
    let mut reader = BufReader::new(stream).take(64 * 1024);
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Ok(());
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let target = parts.next().unwrap_or("/").to_string();

    let mut headers: Vec<(String, String)> = Vec::new();
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header)? == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
        }
    }
    let length: usize = headers
        .iter()
        .find(|(name, _)| name == "content-length")
        .and_then(|(_, value)| value.parse().ok())
        .unwrap_or(0);
    if length > 1024 * 1024 { return Err(std::io::ErrorKind::InvalidData.into()); }
    let mut reader = reader.into_inner();
    let mut body = vec![0u8; length];
    if length > 0 {
        reader.read_exact(&mut body)?;
    }
    let body = String::from_utf8_lossy(&body).to_string();

    let header = |wanted: &str| {
        headers.iter().find(|(name, _)| name == wanted).map(|(_, value)| value.as_str())
    };
    let authorized = header("authorization").and_then(|v| v.strip_prefix("Bearer ")).map(str::trim) == Some(key)
        || header("x-management-key") == Some(key);

    if target == "/test/truncated" && !authorized {
        return reader.get_mut().write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\npartial");
    }
    let reply = if authorized && target.contains("/oauth/import") && header("content-type") != Some("multipart/form-data; boundary=cliproxy-gui-vertex") {
        json_reply(400, json!({"error": "file required"}))
    } else if authorized {
        route(&method, &target, &body)
    } else {
        json_reply(401, json!({ "error": "unauthorized", "message": "Invalid management key." }))
    };
    write_reply(reader.get_mut(), &reply)
}

fn write_reply(stream: &mut TcpStream, reply: &Reply) -> std::io::Result<()> {
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nX-CPA-VERSION: v8.0.0\r\nConnection: close\r\n\r\n",
        reply.status,
        reason(reply.status),
        reply.content_type,
        reply.body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(reply.body.as_bytes())?;
    stream.flush()
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        401 => "Unauthorized",
        404 => "Not Found",
        _ => "Unknown",
    }
}

/// Answers one Management API request.
fn route(method: &str, target: &str, body: &str) -> Reply {
    let (path, query) = match target.split_once('?') {
        Some((path, query)) => (path, parse_query(query)),
        None => (target, HashMap::new()),
    };
    let segments: Vec<&str> = path.trim_matches('/').split('/').collect();
    let rest = match segments.as_slice() {
        ["v8", "management", rest @ ..] => rest,
        _ => return not_found(),
    };
    let param = |name: &str| query.get(name).cloned().unwrap_or_default();
    match (method, rest) {
        ("GET", ["test", "invalid-json"]) => Reply { status: 200, content_type: "text/html", body: "<html>Login</html>".into() },
        ("GET", ["config", tail @ ..]) => {
            let config = json!({"config-version":8, "server":{"port":8317}, "access":{"api-keys":["k1"]}});
            tail.iter().try_fold(&config, |v, key| v.get(decode(key))).cloned().map_or_else(not_found, ok)
        }
        ("GET", ["config.yaml"]) => Reply {
            status: 200,
            content_type: "text/yaml",
            body: "config-version: 8\nserver:\n  port: 8317\naccess:\n  api-keys:\n    - k1\n".to_string(),
        },
        // Echo write arguments so tests can assert the method, encoded path and body.
        ("PUT", ["config", tail @ ..]) if !tail.is_empty() => {
            ok(json!({ "path": join(tail), "put": parse_body(body) }))
        }
        ("PATCH", ["config", tail @ ..]) if !tail.is_empty() => {
            ok(json!({ "path": join(tail), "patch": parse_body(body) }))
        }
        ("DELETE", ["config", tail @ ..]) if !tail.is_empty() => {
            ok(json!({ "path": join(tail), "deleted": true }))
        }
        ("GET", ["server", "server-id"]) => ok(json!({"server-id": "mock"})),
        ("GET", ["server", "latest-version"]) => ok(json!({"latest-version": "v8.1.0"})),
        ("GET", ["observability", "logs"]) => {
            let start: u64 = param("cursor").strip_prefix('c').and_then(|n| n.parse().ok()).unwrap_or(0);
            let limit = param("limit").parse::<u64>().unwrap_or(10).min(2000);
            let end = start.saturating_add(limit);
            let lines: Vec<String> = (start..end).map(|i| format!("line {}", i + 1)).collect();
            ok(json!({
                "lines": lines,
                "line-count": lines.len(),
                "next-cursor": format!("c{end}"),
            }))
        }
        ("GET", ["observability", "logs", "errors"]) => ok(json!({ "files": [{"name":"error-r1.log","size":12,"modified":1234}] })),
        ("DELETE", ["observability", "logs"]) => ok(json!({ "status": "ok" })),
        ("GET", ["observability", "logs", "requests", id]) => {
            Reply { status: 200, content_type: "text/plain", body: format!("request: {}", decode(id)) }
        }
        ("GET", ["observability", "usage", "queue"]) => {
            let count = match query.get("count").map(|v| v.parse::<u32>()) {
                None => 1,
                Some(Ok(count)) if count > 0 => count.min(5000),
                _ => return json_reply(400, json!({"error":"count must be a positive integer"})),
            };
            ok(json!((1..=count).map(|id| json!({"model": "demo", "id": id})).collect::<Vec<_>>()))
        }
        ("GET", ["observability", "usage", "api-keys"]) => {
            ok(json!({"demo":{"https://example.com|k1":{"success":3,"failed":0,"recent_requests":[]}}}))
        }
        ("GET", ["credentials"]) => ok(json!({ "files": [{ "name": "alpha", "disabled": false }] })),
        ("PATCH", ["credentials", "status"]) => {
            let value = parse_body(body);
            ok(json!({
                "name": value.get("name").cloned().unwrap_or(Value::Null),
                "disabled": value.get("disabled").cloned().unwrap_or(Value::Null),
            }))
        }
        ("DELETE", ["credentials"]) => {
            if param("all") == "true" {
                ok(json!({ "deleted": "all" }))
            } else {
                ok(json!({ "deleted": param("name") }))
            }
        }
        ("GET", ["credentials", "models"]) => {
            ok(json!({ "name": param("name"), "models": ["m1", "m2"] }))
        }
        ("POST", ["credentials", "refresh"]) => {
            ok(json!({ "refreshed": parse_body(body).get("name").cloned().unwrap_or(Value::Null) }))
        }
        ("GET", ["oauth", "auth-url"]) => {
            ok(json!({ "status": "ok", "url": "https://example.com/auth", "state": "s1" }))
        }
        ("GET", ["oauth", "status"]) => ok(json!({ "status": "ok" })),
        ("DELETE", ["oauth", "session"]) => ok(json!({ "status": "ok", "cancelled": param("state") == "s1" })),
        ("POST", ["oauth", "import"]) if body.contains("name=\"file\"; filename=") => {
            let file = body.split_once("\r\n\r\n").and_then(|(_, data)| data.strip_suffix("\r\n--cliproxy-gui-vertex--\r\n"));
            ok(json!({"provider": param("provider"), "imported": file.map(parse_body)}))
        }
        ("POST", ["requests", "api-call"]) => ok(json!({ "sent": true, "body": parse_body(body) })),
        ("POST", ["routing", "cooldown", "reset"]) => ok(parse_body(body)),
        ("GET", ["routing", "model-definitions", channel]) => {
            ok(json!({ "channel": decode(channel), "models": ["m1"] }))
        }
        ("GET", ["plugins"]) => ok(json!({ "plugins": [{ "id": "p1" }] })),
        ("GET", ["plugins", "store"]) => ok(json!({ "plugins": [{ "id": "p1", "name": "Demo" }] })),
        ("POST", ["plugins", "store", id, "install"]) => ok(json!({ "installed": decode(id), "source": param("source") })),
        ("DELETE", ["plugins", id]) => ok(json!({ "removed": decode(id) })),
        ("GET", ["plugins", id, "quota"]) => {
            ok(json!({ "plugin": decode(id), "auth_index": param("auth_index"), "quota": 10 }))
        }
        ("DELETE", ["plugins", id, "quota"]) => {
            ok(json!({ "plugin": decode(id), "auth_index": param("auth_index"), "cleared": true }))
        }
        _ => not_found(),
    }
}

/// A config path from its (percent-encoded) URL segments.
fn join(segments: &[&str]) -> String {
    segments.iter().map(|s| decode(s)).collect::<Vec<_>>().join("/")
}

fn parse_body(body: &str) -> Value {
    serde_json::from_str(body).unwrap_or(Value::Null)
}

fn parse_query(query: &str) -> HashMap<String, String> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (decode(key), decode(value))
        })
        .collect()
}

/// Percent-decodes a query key or value (`+` is a space).
fn decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
                match hex {
                    Some(byte) => {
                        out.push(byte);
                        i += 3;
                    }
                    None => {
                        out.push(b'%');
                        i += 1;
                    }
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
