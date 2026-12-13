//! The local CLIProxyAPI server process: locate the binary, start it, stop it, and keep its
//! output. The child's stdout/stderr are piped into reader threads that append to a shared
//! buffer; the app drains the buffer in `poll`.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

/// Everything the app keeps about the server process.
#[derive(Default)]
pub struct ServerProcess {
    child: Option<Child>,
    /// stdout/stderr lines not yet shown.
    lines: Arc<Mutex<VecDeque<String>>>,
    /// Every line this run produced, for the log view.
    pub history: Vec<String>,
}

impl ServerProcess {
    pub fn is_running(&mut self) -> bool {
        match self.child.as_mut() {
            Some(c) => match c.try_wait() {
                Ok(None) | Err(_) => true,
                Ok(Some(_)) => {
                    self.child = None;
                    false
                }
            },
            None => false,
        }
    }

    /// CLIProxyAPI v8 reads host and port from config.yaml, not command-line flags.
    pub fn start(&mut self, binary: &str) -> Result<(), String> {
        if self.is_running() {
            return Ok(());
        }
        let path = PathBuf::from(binary);
        if !path.is_file() {
            return Err(crate::t!("settings.notFound").into());
        }
        let config = PathBuf::from("config.yaml");
        let config = if config.is_file() { config } else { path.with_file_name("config.yaml") };
        if !config.is_file() { return Err(crate::t!("server.noConfig").into()); }
        // A bare relative filename otherwise uses PATH instead of the file just checked.
        let mut cmd = Command::new(path.canonicalize().map_err(|e| e.to_string())?);
        cmd.arg("--config").arg(config).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = cmd.spawn().map_err(|e| e.to_string())?;
        self.lines = Arc::default();
        self.history.clear();
        if let Some(out) = child.stdout.take() {
            self.pipe(out);
        }
        if let Some(err) = child.stderr.take() {
            self.pipe(err);
        }
        self.child = Some(child);
        Ok(())
    }

    fn pipe<R: std::io::Read + Send + 'static>(&self, stream: R) {
        let lines = Arc::clone(&self.lines);
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stream);
            while let Ok(Some(line)) = read_log_line(&mut reader) {
                if let Ok(mut l) = lines.lock() {
                    // The tray may keep the process alive with no window to drain it.
                    if l.len() == 2000 { l.pop_front(); }
                    l.push_back(line);
                }
            }
        });
    }

    /// Stops the process (kills it if it does not exit on its own).
    pub fn stop(&mut self) {
        if let Some(c) = self.child.as_mut() {
            // A failed kill can leave a live process; never block the UI waiting for it.
            if c.kill().is_ok() {
                let _ = c.wait();
                self.child = None;
            } else if matches!(c.try_wait(), Ok(Some(_))) {
                self.child = None;
            }
        }
    }

    /// Move new lines into the visible log and report whether it changed.
    pub fn drain(&mut self) -> bool {
        let Ok(mut lines) = self.lines.lock() else { return false };
        if lines.is_empty() { return false; }
        self.history.extend(lines.drain(..));
        if self.history.len() > 2000 {
            let extra = self.history.len() - 2000;
            self.history.drain(..extra);
        }
        true
    }
}

/// A binary byte or a very long line must not stop the reader draining the child pipe.
fn read_log_line(reader: &mut impl BufRead) -> std::io::Result<Option<String>> {
    const LIMIT: u64 = 16 * 1024;
    let mut bytes = Vec::new();
    let n = reader.by_ref().take(LIMIT).read_until(b'\n', &mut bytes)?;
    if n == 0 { return Ok(None); }
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
        if bytes.last() == Some(&b'\r') { bytes.pop(); }
    } else if n as u64 == LIMIT {
        reader.skip_until(b'\n')?;
    }
    Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
}

impl Drop for ServerProcess {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Well-known places the binary may live, most specific first.
pub fn candidates() -> Vec<PathBuf> {
    let names: &[&str] = if cfg!(windows) { &["cli-proxy-api.exe", "CLIProxyAPI.exe"] } else { &["cli-proxy-api", "CLIProxyAPI"] };
    let mut dirs = vec![PathBuf::from("."), PathBuf::from("bin")];
    if let Some(h) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let home = PathBuf::from(h);
        dirs.push(home.join(".cli-proxy-api"));
        dirs.push(home.join(".local/bin"));
        dirs.push(home.join("bin"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(local).join("Programs").join("CLIProxyAPI"));
    }
    if let Some(app) = std::env::var_os("APPDATA") {
        dirs.push(PathBuf::from(app).join("cliproxy-gui"));
    }
    let mut out = Vec::new();
    for d in dirs {
        for n in names {
            out.push(d.join(n));
        }
    }
    out
}

/// The first candidate that exists.
pub fn locate() -> Option<PathBuf> {
    candidates().into_iter().find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipe_continues_after_binary_and_oversized_lines() {
        let mut input = vec![b'x'; 100_000];
        input.extend_from_slice(b"\n\xff\r\nnext");
        let mut reader = input.as_slice();
        assert!(read_log_line(&mut reader).unwrap().unwrap().len() < 100_000);
        assert_eq!(read_log_line(&mut reader).unwrap().unwrap(), "�");
        assert_eq!(read_log_line(&mut reader).unwrap().unwrap(), "next");
        assert!(read_log_line(&mut reader).unwrap().is_none());
    }

    #[test]
    fn drain_keeps_only_recent_output() {
        let mut p = ServerProcess::default();
        p.lines.lock().unwrap().extend((0..2001).map(|i| i.to_string()));
        assert!(p.drain());
        assert_eq!(p.history.len(), 2000);
        assert_eq!(p.history[0], "1");
        assert!(!p.drain());
    }

    #[test]
    fn start_rejects_a_missing_binary() {
        let mut p = ServerProcess::default();
        assert!(p.start("definitely-not-here").is_err());
    }
}
