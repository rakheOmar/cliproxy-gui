//! Background work and timer scheduling on Rune's logical clock.

use super::{Connection, Job, Load, OAuthSession, OAuthStatus, Page, ProcessState, State, Target};

impl State {
    /// Cancel page subscriptions and discard server data as soon as the endpoint or key changes.
    pub(super) fn sync_target(&mut self, target: &Target) -> bool {
        if self.data_target.as_ref() == Some(target) { return false; }
        if self.data_target.replace(target.clone()).is_none() { return false; }
        self.clear_remote();
        self.polling_paused = false;
        self.edit_path = rune::TextEdit::default();
        self.edit_value = rune::TextEdit::default();
        self.api_call_body = rune::TextEdit::default();
        self.vertex_json = rune::TextEdit::default();
        self.request_id = rune::TextEdit::default();
        true
    }

    fn clear_remote(&mut self) {
        self.discard_remote = self.busy();
        self.connection = Connection::NotConfigured;
        self.config = Load::Idle;
        self.config_node = Load::Idle;
        self.config_yaml = Load::Idle;
        self.credentials = Load::Idle;
        self.credential_models = Load::Idle;
        self.oauth = OAuthSession::default();
        self.logs.clear();
        self.log_cursor = None;
        self.logs_error = None;
        self.last_log_poll = 0.0;
        self.error_logs = Load::Idle;
        self.request_log = Load::Idle;
        self.model_definitions = Load::Idle;
        self.api_call_result = Load::Idle;
        self.usage_queue = Load::Idle;
        self.routing_live = false;
        self.usage_api_keys = Load::Idle;
        self.plugins = Load::Idle;
        self.plugin_store = Load::Idle;
        self.plugin_quota = Load::Idle;
        self.quota_plugin.clear();
        self.quota_auth_index = rune::TextEdit::default();
        self.app_version_checked = false;
        self.app_latest = Load::Idle;
        self.toast = None;
    }

    /// A remote management connection is independent of the local child process.
    pub(super) fn server_stopped(&mut self) {
        let target = self.target();
        if ["localhost", "127.0.0.1", "[::1]"].iter().any(|host| {
            target.base.eq_ignore_ascii_case(&format!("http://{host}:{}", self.settings.port))
        }) {
            self.clear_remote();
            self.polling_paused = true;
        }
    }

    fn next_job(&self, now: f64, tx: &mut rune::Tx, remote: bool) -> Option<Job> {
        if remote && self.oauth.status == OAuthStatus::Waiting && let Some(state) = &self.oauth.state {
            if now >= self.next_oauth_poll { return Some(Job::OauthPoll(state.clone())); }
            tx.wake_at(self.next_oauth_poll);
        }
        match self.page {
            Page::Usage if matches!(self.usage, Load::Idle) => return Some(Job::UsageHistory),
            Page::Mcp if matches!(self.mcp_servers, Load::Idle) => return Some(Job::McpDetect),
            Page::Clients if matches!(self.clients, Load::Idle) => return Some(Job::ClientsDetect),
            Page::Clients if matches!(self.codex_sessions, Load::Idle) => return Some(Job::SessionsDetect),
            Page::Antigravity if remote && matches!(self.credentials, Load::Idle) => return Some(Job::Credentials),
            Page::Logs if remote => {
                let due = self.last_log_poll + 5.0;
                if now >= due || (self.logs.is_empty() && self.log_cursor.is_none() && self.logs_error.is_none() && self.last_log_poll == 0.0) {
                    return Some(Job::Logs { after: self.log_cursor.clone(), limit: Some(200) });
                }
                tx.wake_at(due);
            }
            Page::Routing if remote && self.routing_live => {
                let due = self.routing_last_poll + 3.0;
                if now >= due || matches!(self.usage_queue, Load::Idle) { return Some(Job::UsageQueue(50)); }
                tx.wake_at(due);
            }
            _ => {}
        }
        (remote && !self.app_version_checked && matches!(self.connection, Connection::Connected { .. })).then_some(Job::AppVersion)
    }
}

pub(super) fn poll(s: &mut State, now: f64, tx: &mut rune::Tx) -> bool {
    let target = s.target();
    let mut changed = s.sync_target(&target);
    if let Some(outcome) = s.jobs.take() {
        s.apply(outcome, tx);
        changed = true;
    }
    if s.page == Page::Logs && s.server.drain() { changed = true; }
    let process = if s.server.is_running() {
        tx.wake_at(now + 0.5);
        ProcessState::Running
    } else if s.binary_edit.text.trim().is_empty() {
        ProcessState::NotLocated
    } else {
        ProcessState::Stopped
    };
    if s.process != process {
        if s.process == ProcessState::Running { s.server_stopped(); }
        s.process = process;
        changed = true;
    }
    if let Some(toast) = &mut s.toast {
        let due = *toast.expires.get_or_insert(now + 5.0);
        if now >= due {
            s.toast = None;
            changed = true;
        } else {
            tx.wake_at(due);
        }
    }
    // A worker completion wakes poll again. Never advance another job's timer while busy.
    let remote = !s.polling_paused && !target.base.is_empty() && !target.key.is_empty();
    if !s.busy() && let Some(job) = s.next_job(now, tx, remote) {
        s.start(job, tx);
        changed = true;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs::Outcome;
    use serde_json::json;

    #[test]
    fn edited_target_discards_old_results_and_followups() {
        let mut s = State::default();
        let old = s.target();
        s.sync_target(&old);
        s.logs.push("private".into());
        s.credentials = Load::Ready(json!(["old"]));
        s.api_call_body.replace_text("private");
        s.key_edit.replace_text("new".to_string());
        let mut tx = rune::Tx::default();
        assert!(poll(&mut s, 1.0, &mut tx));
        s.apply(Outcome { target: old, job: Job::CredentialRefresh("old".into()), result: Ok(json!({})) }, &mut tx);
        assert!(!s.busy() && s.logs.is_empty() && matches!(s.credentials, Load::Idle));
        assert!(s.api_call_body.text.is_empty());
        assert_eq!(s.connection, Connection::NotConfigured);
    }

    #[test]
    fn stopping_local_server_preserves_remote_connection() {
        let mut s = State::default();
        s.connection = Connection::Connected { version: None };
        s.url_edit.replace_text("https://example.org");
        s.server_stopped();
        assert!(matches!(s.connection, Connection::Connected { .. }));
        s.url_edit.replace_text(s.settings.local_base());
        s.key_edit.replace_text("local-key");
        s.page = Page::Logs;
        s.server_stopped();
        poll(&mut s, 10.0, &mut rune::Tx::default());
        assert!(!s.busy());
        assert_eq!(s.connection, Connection::NotConfigured);
    }

    #[test]
    fn refreshed_accounts_and_cleared_history_drop_old_details() {
        let mut s = State::default();
        let mut tx = rune::Tx::default();
        s.credential_models = Load::Ready(("removed".into(), json!(["old"])));
        s.usage_queue = Load::Ready(json!(["old"]));
        for job in [Job::Credentials, Job::UsageClear] {
            s.apply(Outcome { target: s.target(), job, result: Ok(json!([])) }, &mut tx);
        }
        assert!(matches!(s.credential_models, Load::Idle));
        assert!(matches!(s.usage_queue, Load::Idle));
    }

    #[test]
    fn oauth_has_priority_and_malformed_sessions_stop_polling() {
        let mut s = State::default();
        let mut tx = rune::Tx::default();
        s.page = Page::Logs;
        s.apply(Outcome { target: s.target(), job: Job::OauthStart("demo".into()), result: Ok(json!({"url":"url"})) }, &mut tx);
        assert!(matches!(s.oauth.status, OAuthStatus::Failed(_)));
        s.apply(Outcome { target: s.target(), job: Job::OauthStart("demo".into()), result: Ok(json!({"url":"url", "state":"a"})) }, &mut tx);
        assert_eq!(s.next_job(10.0, &mut tx, true), Some(Job::OauthPoll("a".into())));
        assert!(!s.app_version_checked);
    }

    #[test]
    fn local_history_uses_epoch_time_and_needs_no_url() {
        let mut s = State::default();
        let mut tx = rune::Tx::default();
        s.page = Page::Usage;
        assert_eq!(s.next_job(1.0, &mut tx, false), Some(Job::UsageHistory));
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        s.apply(Outcome { target: s.target(), job: Job::UsageHistory, result: Ok(json!([{"at": at}])) }, &mut tx);
        assert_eq!(s.usage.ready().unwrap().last5h.requests, 1);
        assert_eq!(s.connection, Connection::NotConfigured);
    }
}
