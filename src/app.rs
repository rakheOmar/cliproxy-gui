//! The app: one state, one view, and a `poll` that folds worker results and server output back
//! into the state. Pages are plain functions over `&State`, rendered by [`shell`].

use rune::{Cx, El, TextEdit};

use crate::api::Target;
use crate::jobs::{Job, Jobs, Outcome, WriteOp};
use crate::profiles::{Profile, Settings};
use crate::server::{self, ServerProcess};
use crate::t;

mod poll;
mod shell;
mod tray;
mod views;

pub use shell::shell;
use poll::poll;

/// Inter for the UI and OpenMono for code, logs and IDs, for `AppSpec::fonts`.
pub(crate) const FONTS: &[&[u8]] = &[
    rune_theme_opencode::FONTS[0],
    include_bytes!("../fonts/OpenMono-Regular.ttf"),
    include_bytes!("../fonts/OpenMono-Bold.ttf"),
    include_bytes!("../fonts/OpenMono-Italic.ttf"),
];

/// Which page is showing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Overview,
    Providers,
    Keys,
    Usage,
    Credentials,
    Oauth,
    Clients,
    Mcp,
    Routing,
    Logs,
    Plugins,
    Settings,
    Wizard,
    Antigravity,
}

impl Page {
    pub const ALL: [Page; 14] = [Page::Overview, Page::Providers, Page::Keys, Page::Usage, Page::Credentials, Page::Antigravity, Page::Oauth, Page::Clients, Page::Mcp, Page::Routing, Page::Logs, Page::Plugins, Page::Settings, Page::Wizard];

    pub fn label(self) -> &'static str {
        match self {
            Page::Overview => "Overview",
            Page::Providers => "Providers",
            Page::Keys => "Client keys",
            Page::Usage => "Usage",
            Page::Credentials => "Credentials",
            Page::Antigravity => "Antigravity",
            Page::Oauth => "Sign in",
            Page::Clients => "Agent clients",
            Page::Mcp => "MCP & Skills",
            Page::Routing => "Routing",
            Page::Logs => "Logs",
            Page::Plugins => "Plugins",
            Page::Settings => "Settings",
            Page::Wizard => "Setup",
        }
    }
}

/// The connection to the server, as a small explicit machine.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Connection {
    #[default]
    NotConfigured,
    Connecting,
    Connected { version: Option<String> },
    Failed(String),
}

/// The local server process, as a small explicit machine.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ProcessState {
    #[default]
    NotLocated,
    Stopped,
    Running,
}

/// An OAuth flow in flight.
#[derive(Clone, Debug, Default)]
pub struct OAuthSession {
    pub provider: Option<String>,
    pub state: Option<String>,
    pub url: Option<String>,
    pub user_code: Option<String>,
    pub status: OAuthStatus,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum OAuthStatus {
    #[default]
    Idle,
    Waiting,
    Done,
    Failed(String),
}

/// What a page's data load is doing.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Load<T> {
    #[default]
    Idle,
    Ready(T),
    Failed(String),
}

impl<T> Load<T> {
    pub fn ready(&self) -> Option<&T> {
        match self {
            Load::Ready(v) => Some(v),
            _ => None,
        }
    }
}

/// A toast: a short message shown for a while.
#[derive(Clone, Debug)]
pub struct Toast {
    pub text: String,
    pub error: bool,
    expires: Option<f64>,
}

/// The whole app state.
pub struct State {
    pub settings: Settings,
    pub page: Page,
    pub connection: Connection,
    pub process: ProcessState,
    pub server: ServerProcess,
    pub jobs: Jobs,
    tray: Option<rune::tray::Tray>,
    /// Management endpoint that owns the current page data.
    data_target: Option<Target>,
    /// Editing away and back still invalidates the outstanding request.
    discard_remote: bool,
    /// Do not immediately reconnect from Logs or Antigravity after stopping the local server.
    polling_paused: bool,

    // Settings form fields.
    pub url_edit: TextEdit,
    pub key_edit: TextEdit,
    pub profile_name: TextEdit,
    pub binary_edit: TextEdit,
    pub port_edit: TextEdit,

    // Page data.
    pub config: Load<serde_json::Value>,
    pub config_node: Load<(String, serde_json::Value)>,
    pub credentials: Load<serde_json::Value>,
    pub credential_models: Load<(String, serde_json::Value)>,
    pub logs: Vec<String>,
    pub log_cursor: Option<String>,
    pub logs_error: Option<String>,
    pub last_log_poll: f64,
    pub log_filter: TextEdit,
    pub error_logs: Load<String>,
    pub request_id: TextEdit,
    pub request_log: Load<(String, serde_json::Value)>,
    pub vertex_json: TextEdit,
    pub model_channel: TextEdit,
    pub model_definitions: Load<(String, serde_json::Value)>,
    pub api_call_body: TextEdit,
    pub api_call_result: Load<serde_json::Value>,
    pub usage_queue: Load<serde_json::Value>,
    /// Whether the Routing page keeps the routing map refreshed.
    pub routing_live: bool,
    pub routing_last_poll: f64,
    pub usage_api_keys: Load<serde_json::Value>,
    pub usage: Load<crate::usage::Summary>,
    pub plugins: Load<serde_json::Value>,
    pub plugin_store: Load<serde_json::Value>,
    pub plugin_quota: Load<(String, serde_json::Value)>,
    pub quota_plugin: String,
    pub quota_auth_index: TextEdit,
    pub config_yaml: Load<String>,
    pub clients: Load<Vec<crate::clients::ClientStatus>>,
    pub codex_sessions: Load<Vec<crate::sessions::Session>>,
    pub mcp_servers: Load<Vec<crate::mcp::Server>>,
    pub skills: Load<Vec<crate::mcp::Skill>>,
    pub mcp_host: String,
    pub mcp_name: TextEdit,
    pub mcp_json: TextEdit,
    pub client_base: TextEdit,
    pub client_key: TextEdit,
    pub oauth: OAuthSession,
    pub next_oauth_poll: f64,
    /// The latest published app version, and whether it was checked once already.
    pub app_latest: Load<String>,
    pub app_version_checked: bool,
    pub update_release: Load<crate::update::Release>,
    pub update_download: Load<String>,
    /// The step of the setup wizard.
    pub wizard_step: usize,

    /// The path being edited on the Providers/Keys pages.
    pub edit_path: TextEdit,
    pub edit_value: TextEdit,

    pub toast: Option<Toast>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            settings: Settings::default(),
            page: Page::Overview,
            connection: Connection::NotConfigured,
            process: ProcessState::NotLocated,
            server: ServerProcess::default(),
            jobs: Jobs::default(),
            tray: None,
            data_target: None,
            discard_remote: false,
            polling_paused: false,
            url_edit: TextEdit::new("http://localhost:8317"),
            key_edit: TextEdit::default(),
            profile_name: TextEdit::new("local"),
            binary_edit: TextEdit::default(),
            port_edit: TextEdit::new("8317"),
            config: Load::Idle,
            config_node: Load::Idle,
            credentials: Load::Idle,
            credential_models: Load::Idle,
            logs: Vec::new(),
            log_cursor: None,
            logs_error: None,
            last_log_poll: 0.0,
            log_filter: TextEdit::default(),
            error_logs: Load::Idle,
            request_id: TextEdit::default(),
            request_log: Load::Idle,
            vertex_json: TextEdit::new("{\n  \"type\": \"service_account\"\n}"),
            model_channel: TextEdit::default(),
            model_definitions: Load::Idle,
            api_call_body: TextEdit::default(),
            api_call_result: Load::Idle,
            usage_queue: Load::Idle,
            routing_live: false,
            routing_last_poll: 0.0,
            usage_api_keys: Load::Idle,
            usage: Load::Idle,
            plugins: Load::Idle,
            plugin_store: Load::Idle,
            plugin_quota: Load::Idle,
            quota_plugin: String::new(),
            quota_auth_index: TextEdit::default(),
            config_yaml: Load::Idle,
            clients: Load::Idle,
            codex_sessions: Load::Idle,
            mcp_servers: Load::Idle,
            skills: Load::Idle,
            mcp_host: crate::mcp::HOSTS.first().map(|h| h.label.to_string()).unwrap_or_default(),
            mcp_name: TextEdit::default(),
            mcp_json: TextEdit::new("{\n  \"command\": \"npx\",\n  \"args\": [\"-y\", \"@modelcontextprotocol/server-filesystem\", \".\"]\n}"),
            client_base: TextEdit::new("http://localhost:8317"),
            client_key: TextEdit::default(),
            oauth: OAuthSession::default(),
            wizard_step: 0,
            next_oauth_poll: 0.0,
            app_latest: Load::Idle,
            app_version_checked: false,
            update_release: Load::Idle,
            update_download: Load::Idle,
            edit_path: TextEdit::default(),
            edit_value: TextEdit::default(),
            toast: None,
        }
    }
}

impl State {
    /// Builds the state from saved settings, locating the server binary.
    fn load(settings: Settings, tray: Option<rune::tray::Tray>) -> Self {
        let mut s = State { settings, tray, ..State::default() };
        s.port_edit = TextEdit::new(s.settings.port.to_string());
        s.client_base = TextEdit::new(s.settings.local_base());
        if let Some(p) = s.settings.active_profile() {
            s.url_edit = TextEdit::new(p.base.clone());
            s.key_edit = TextEdit::new(p.key.clone());
            s.profile_name = TextEdit::new(p.name.clone());
        } else {
            s.url_edit = TextEdit::new(s.settings.local_base());
        }
        let binary = s
            .settings
            .binary
            .clone()
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_file())
            .or_else(server::locate);
        if let Some(b) = binary {
            s.binary_edit = TextEdit::new(b.display().to_string());
            s.process = ProcessState::Stopped;
        }
        s
    }

    /// The target the current URL/key fields describe.
    pub fn target(&self) -> Target {
        Target::new(self.url_edit.text.clone(), self.key_edit.text.clone())
    }

    /// Whether a background job is in flight.
    pub fn busy(&self) -> bool {
        self.jobs.is_pending()
    }

    pub fn toast(&mut self, text: impl Into<String>, error: bool) {
        self.toast = Some(Toast { text: text.into(), error, expires: None });
    }

    /// Starts `job` against the current target, if one is configured.
    pub fn start(&mut self, job: Job, tx: &mut rune::Tx) {
        if self.busy() {
            return;
        }
        let target = self.target();
        if !job.is_local() {
            self.sync_target(&target);
            if target.base.is_empty() || target.key.is_empty() {
                self.toast(t!("overview.notConnectedDetail"), true);
                return;
            }
            self.discard_remote = false;
            self.polling_paused = false;
            if matches!(job, Job::Ping) || (!matches!(job, Job::AppVersion) && !matches!(self.connection, Connection::Connected { .. })) {
                self.connection = Connection::Connecting;
            }
            match &job {
                Job::AppVersion => self.app_version_checked = true,
                Job::OauthStart(_) => self.oauth = OAuthSession::default(),
                _ => {}
            }
        }
        self.jobs.start(target, job);
        tx.instant();
    }

    /// Starts a config write against the selected node.
    pub fn write(&mut self, path: &str, op: WriteOp, tx: &mut rune::Tx) {
        self.start(Job::ConfigWrite { path: path.to_string(), op }, tx);
    }

    fn persist(&mut self, settings: Settings) -> bool {
        if let Err(e) = settings.save() {
            self.toast(e.to_string(), true);
            return false;
        }
        if settings.port != self.settings.port && self.client_base.text == self.settings.local_base() {
            self.client_base.replace_text(settings.local_base());
        }
        self.settings = settings;
        true
    }

    /// Saves the current settings form as a profile.
    pub fn save_profile(&mut self) -> bool {
        let Some(port) = self.port_edit.text.trim().parse::<u16>().ok().filter(|p| *p != 0) else {
            self.toast(t!("settings.invalidPort"), true);
            return false;
        };
        if self.target().base.is_empty() {
            self.toast(t!("overview.notConnectedDetail"), true);
            return false;
        }
        let profile = Profile {
            name: if self.profile_name.text.trim().is_empty() { "local".into() } else { self.profile_name.text.trim().to_string() },
            base: self.url_edit.text.trim().to_string(),
            key: self.key_edit.text.trim().to_string(),
        };
        let mut settings = self.settings.clone();
        settings.upsert(profile);
        settings.binary = Some(self.binary_edit.text.trim().to_string()).filter(|s| !s.is_empty());
        settings.port = port;
        if !self.persist(settings) { return false; }
        self.toast(t!("settings.saved"), false);
        true
    }

    /// Makes a saved profile active and loads it into the connection fields.
    pub fn activate_profile(&mut self, name: &str) {
        let mut settings = self.settings.clone();
        settings.active = Some(name.into());
        if let Some(p) = settings.active_profile().cloned() && self.persist(settings) {
            self.url_edit.replace_text(p.base);
            self.key_edit.replace_text(p.key);
            self.profile_name.replace_text(p.name);
            self.sync_target(&self.target());
            self.toast(t!("settings.saved"), false);
        }
    }

    /// Deletes a saved profile; removing the active one clears the active marker.
    pub fn remove_profile(&mut self, name: &str) {
        let mut settings = self.settings.clone();
        settings.profiles.retain(|p| p.name != name);
        let active = settings.active.as_deref() == Some(name);
        if active { settings.active = None; }
        if !self.persist(settings) { return; }
        if active {
            self.url_edit = TextEdit::default();
            self.key_edit = TextEdit::default();
            self.profile_name = TextEdit::default();
            self.sync_target(&self.target());
        }
        self.toast(t!("notice.removed", name = name), false);
    }

    /// Honor the requested action even if the child has exited since the last frame.
    pub fn set_server_running(&mut self, running: bool, tx: &mut rune::Tx) {
        if !running {
            self.server.stop();
            self.server_stopped();
            self.process = ProcessState::Stopped;
            self.toast(t!("header.serverStopped"), false);
        } else {
            match self.server.start(self.binary_edit.text.trim()) {
                Ok(()) => {
                    self.polling_paused = false;
                    self.process = ProcessState::Running;
                    self.toast(t!("header.serverRunning"), false);
                }
                Err(e) => self.toast(e, true),
            }
        }
        tx.instant();
    }

    /// Folds a finished job's outcome into the state.
    pub fn apply(&mut self, outcome: Outcome, tx: &mut rune::Tx) {
        let Outcome { job, result, target } = outcome;
        if !job.is_local() && (self.discard_remote || target != self.target()) {
            // A completed queue read has already appended to local history, even after a switch.
            if result.is_ok() && matches!(job, Job::UsageQueue(_) | Job::UsageFetch(_)) { self.usage = Load::Idle; }
            return;
        }
        // Space polls from completion so slow servers still leave time for user actions.
        match &job {
            Job::Logs { .. } => self.last_log_poll = tx.clock(),
            Job::UsageQueue(_) => self.routing_last_poll = tx.clock(),
            _ => {}
        }
        let value = match result {
            Ok(v) => v,
            Err(e) => {
                let message = e.to_string();
                if !job.is_local() && (e.is_refused() || matches!(job, Job::Ping) || matches!(self.connection, Connection::Connecting)
                    || matches!(e, crate::api::ApiError::Transport(_)) && !matches!(job, Job::AppVersion)) {
                    self.connection = Connection::Failed(message.clone());
                }
                match &job {
                    Job::Config => self.config = Load::Failed(message.clone()),
                    Job::ConfigNode(_) => self.config_node = Load::Failed(message.clone()),
                    Job::ConfigYaml => self.config_yaml = Load::Failed(message.clone()),
                    Job::Logs { .. } => self.logs_error = Some(message.clone()),
                    Job::OauthStart(_) | Job::OauthPoll(_) => self.oauth.status = OAuthStatus::Failed(message.clone()),
                    Job::ErrorLogs => self.error_logs = Load::Failed(message.clone()),
                    Job::LogsClear => self.logs_error = Some(message.clone()),
                    Job::RequestLog(_) => self.request_log = Load::Failed(message.clone()),
                    Job::ModelDefinitions(_) => self.model_definitions = Load::Failed(message.clone()),
                    Job::ApiCall(_) => self.api_call_result = Load::Failed(message.clone()),
                    Job::Credentials => {
                        self.credential_models = Load::Idle;
                        self.credentials = Load::Failed(message.clone());
                    }
                    Job::CredentialModels(_) => self.credential_models = Load::Failed(message.clone()),
                    Job::UsageQueue(_) => self.usage_queue = Load::Failed(message.clone()),
                    Job::UsageApiKeys => self.usage_api_keys = Load::Failed(message.clone()),
                    Job::UsageHistory => self.usage = Load::Failed(message.clone()),
                    Job::Plugins => self.plugins = Load::Failed(message.clone()),
                    Job::PluginStore => self.plugin_store = Load::Failed(message.clone()),
                    Job::PluginQuota { .. } | Job::PluginQuotaClear { .. } => {
                        self.plugin_quota = Load::Failed(message.clone())
                    }
                    Job::ClientsDetect => self.clients = Load::Failed(message.clone()),
                    Job::SessionsDetect => self.codex_sessions = Load::Failed(message.clone()),
                    Job::McpDetect => {
                        self.mcp_servers = Load::Failed(message.clone());
                        self.skills = Load::Failed(message.clone());
                    }
                    Job::AppVersion => self.app_latest = Load::Failed(message.clone()),
                    Job::UpdateCheck => self.update_release = Load::Failed(message.clone()),
                    Job::UpdateDownload(_) => self.update_download = Load::Failed(message.clone()),
                    _ => {}
                }
                if !matches!(job, Job::AppVersion | Job::UpdateCheck | Job::UpdateDownload(_)) { self.toast(message, true); }
                tx.instant();
                return;
            }
        };
        if !job.is_local() && matches!(self.connection, Connection::Connecting) {
            self.connection = Connection::Connected { version: None };
        }
        match job {
            Job::Ping => {
                let version = value.as_str().map(str::to_string);
                self.connection = Connection::Connected { version };
                self.toast(t!("header.connected"), false);
            }
            Job::Config => self.config = Load::Ready(value),
            Job::ConfigNode(path) => self.config_node = Load::Ready((path, value)),
            Job::ConfigWrite { .. } => {
                self.config_node = Load::Idle;
                self.config_yaml = Load::Idle;
                self.toast(t!("settings.saved"), false);
                self.start(Job::Config, tx);
            }
            Job::ConfigYaml => self.config_yaml = Load::Ready(value.as_str().map(str::to_string).unwrap_or_else(|| value.to_string())),
            Job::Logs { after, .. } => {
                if after.is_none() || value["cursor-reset"] == true { self.logs.clear(); }
                self.logs_error = None;
                let lines = value.get("lines").and_then(|l| l.as_array()).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect::<Vec<_>>()).unwrap_or_default();
                self.logs.extend(lines);
                if self.logs.len() > 2000 {
                    let extra = self.logs.len() - 2000;
                    self.logs.drain(..extra);
                }
                self.log_cursor = value.get("next-cursor").and_then(|c| c.as_str()).filter(|c| !c.is_empty()).map(str::to_string);
            }
            Job::ErrorLogs => {
                let text = value.get("lines").and_then(|l| l.as_array()).map(|a| a.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>().join("\n")).unwrap_or_else(|| value.to_string());
                self.error_logs = Load::Ready(text);
            }
            Job::LogsClear => {
                self.logs.clear();
                self.log_cursor = None;
                self.logs_error = None;
                self.toast(t!("notice.cleared"), false);
            }
            Job::RequestLog(id) => self.request_log = Load::Ready((id, value)),
            Job::ModelDefinitions(channel) => self.model_definitions = Load::Ready((channel, value)),
            Job::ApiCall(_) => self.api_call_result = Load::Ready(value),
            Job::Credentials => {
                self.credential_models = Load::Idle;
                self.credentials = Load::Ready(value);
            }
            Job::CredentialStatus { .. } | Job::CredentialRefresh(_) | Job::CooldownReset(_) | Job::OauthImportVertex(_) => {
                self.credential_models = Load::Idle;
                self.toast(t!("notice.updated"), false);
                self.start(Job::Credentials, tx);
            }
            Job::CredentialModels(name) => self.credential_models = Load::Ready((name, value)),
            Job::CredentialDelete { name, all } => {
                self.credential_models = Load::Idle;
                self.toast(if all { t!("notice.cleared").to_string() } else { t!("notice.removed", name = name) }, false);
                self.start(Job::Credentials, tx);
            }
            Job::OauthStart(provider) => {
                self.oauth.provider = Some(provider);
                self.oauth.state = value.get("state").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()).map(str::to_string);
                self.oauth.url = value.get("url").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()).map(str::to_string);
                self.oauth.user_code = value.get("user_code").and_then(|v| v.as_str()).map(str::to_string);
                self.oauth.status = if self.oauth.state.is_some() && self.oauth.url.is_some() && value["status"] != "error" {
                    self.next_oauth_poll = tx.clock() + 2.0;
                    OAuthStatus::Waiting
                } else { OAuthStatus::Failed(t!("error.response").into()) };
            }
            Job::OauthPoll(_state) => {
                let status = value.get("status").and_then(|v| v.as_str()).unwrap_or_default();
                self.oauth.status = match status {
                    "ok" => OAuthStatus::Done,
                    "wait" => {
                        self.next_oauth_poll = tx.clock() + 2.0;
                        OAuthStatus::Waiting
                    }
                    _ => OAuthStatus::Failed(value.get("error").and_then(|e| e.as_str()).unwrap_or(t!("error.response")).to_string()),
                };
                if self.oauth.status == OAuthStatus::Done {
                    self.toast(t!("oauth.done"), false);
                    self.start(Job::Credentials, tx);
                }
            }
            Job::OauthCancel(_) => self.oauth = OAuthSession::default(),
            Job::UsageQueue(_) => {
                self.usage = Load::Idle;
                self.usage_queue = Load::Ready(value);
            }
            Job::UsageApiKeys => self.usage_api_keys = Load::Ready(value),
            Job::UsageFetch(_) | Job::UsageHistory | Job::UsageClear => {
                if !matches!(job, Job::UsageHistory) { self.usage_queue = Load::Idle; }
                let events: Vec<crate::usage::UsageEvent> = serde_json::from_value(value).unwrap_or_default();
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs_f64();
                self.usage = Load::Ready(crate::usage::summarize(&events, now));
            }
            Job::Plugins => self.plugins = Load::Ready(value),
            Job::PluginStore => self.plugin_store = Load::Ready(value),
            Job::PluginInstall { .. } => {
                self.plugin_store = Load::Idle;
                self.toast(t!("notice.updated"), false);
                self.start(Job::Plugins, tx);
            }
            Job::PluginRemove(id) => {
                if self.quota_plugin == id {
                    self.quota_plugin.clear();
                    self.plugin_quota = Load::Idle;
                }
                self.plugin_store = Load::Idle;
                self.toast(t!("notice.removed", name = id), false);
                self.start(Job::Plugins, tx);
            }
            Job::PluginQuota { id, auth_index } => self.plugin_quota = Load::Ready((format!("{id} · {auth_index}"), value)),
            Job::PluginQuotaClear { .. } => {
                self.plugin_quota = Load::Idle;
                self.toast(t!("notice.cleared"), false);
            }
            Job::ClientsDetect => self.clients = Load::Ready(serde_json::from_value(value).unwrap_or_default()),
            Job::SessionsDetect => self.codex_sessions = Load::Ready(serde_json::from_value(value).unwrap_or_default()),
            Job::ClientApply { .. } | Job::ClientRestore(_) => {
                self.toast(t!("notice.updated"), false);
                self.start(Job::ClientsDetect, tx);
            }
            Job::McpDetect => {
                let (servers, skills) = serde_json::from_value(value).unwrap_or_default();
                self.mcp_servers = Load::Ready(servers);
                self.skills = Load::Ready(skills);
            }
            Job::McpRemove { name, .. } => {
                self.toast(t!("notice.removed", name = name), false);
                self.start(Job::McpDetect, tx);
            }
            Job::McpAdd { host, name, .. } => {
                self.toast(t!("notice.updated"), false);
                if self.mcp_host == host && self.mcp_name.text.trim() == name {
                    self.mcp_name = TextEdit::default();
                }
                self.start(Job::McpDetect, tx);
            }
            Job::AppVersion => {
                self.app_latest = match value.get("latest-version").and_then(|v| v.as_str()).or_else(|| value.as_str()) {
                    Some(version) => Load::Ready(version.to_string()),
                    None => Load::Failed(t!("error.response").into()),
                };
            }
            Job::UpdateCheck => {
                self.update_download = Load::Idle;
                self.update_release = Load::Ready(serde_json::from_value(value).unwrap_or_default());
            }
            Job::UpdateDownload(_) => {
                let path = value.as_str().unwrap_or_default().to_string();
                self.update_download = Load::Ready(path.clone());
                self.toast(t!("update.downloaded", path = path), false);
            }
        }
        tx.instant();
    }
}

/// The view.
pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    shell(s, cx)
}

/// Builds and runs the app.
pub fn run() {
    let settings = Settings::load();
    crate::i18n::init(settings.locale.as_deref());
    let spec = rune::AppSpec::<State> {
        title: "CLIProxy",
        size: (1120.0, 760.0),
        min_size: Some((820.0, 540.0)),
        init: State::default,
        view,
        scenes: &[
            ("overview", |s| s.page = Page::Overview),
            ("providers", |s| s.page = Page::Providers),
            ("keys", |s| s.page = Page::Keys),
            ("usage", |s| s.page = Page::Usage),
            ("credentials", |s| s.page = Page::Credentials),
            ("antigravity", |s| {
                s.page = Page::Antigravity;
                s.credentials = Load::Ready(serde_json::json!({
                    "files": [
                        { "name": "antigravity-work.json", "status": "active", "disabled": false },
                        { "name": "antigravity-alt.json", "status": "cooldown", "disabled": true },
                        { "name": "claude-personal.json", "status": "active", "disabled": false }
                    ]
                }));
                s.model_definitions = Load::Ready((
                    "antigravity".into(),
                    serde_json::json!(["gemini-3-pro", "gemini-3-flash", "claude-sonnet-4.6"]),
                ));
            }),
            ("clients", |s| {
                s.page = Page::Clients;
                s.clients = Load::Ready(crate::clients::detect(&crate::clients::home()));
                s.codex_sessions = Load::Ready(crate::sessions::scan(&crate::clients::home()));
            }),
            ("mcp", |s| {
                s.page = Page::Mcp;
                s.mcp_servers = Load::Ready(crate::mcp::detect());
                s.skills = Load::Ready(crate::mcp::skills());
            }),
            ("logs", |s| {
                s.page = Page::Logs;
                s.logs = vec![
                    "[2026-12-12 22:23:23] [info ] [gin_logger.go:114] 200 | 3ms | 127.0.0.1 | POST    \"/v8/management/requests/api-call\"".to_string(),
                    "[2026-12-12 22:23:28] [info ] [gin_logger.go:114] 200 | 11ms | 127.0.0.1 | PUT     \"/v8/management/config/server\"".to_string(),
                ];
            }),
            ("wizard", |s| s.page = Page::Wizard),
            ("routing", |s| {
                s.page = Page::Routing;
                s.usage_queue = Load::Ready(serde_json::json!({ "count": 2, "items": [1, 2] }));
            }),
            ("oauth", |s| s.page = Page::Oauth),
            ("plugins", |s| s.page = Page::Plugins),
            ("settings", |s| s.page = Page::Settings),
            ("settings-pt", |s| {
                s.page = Page::Settings;
                if let Some(index) = crate::i18n::I18N.find_locale("pt-BR") {
                    crate::i18n::I18N.set_locale(index);
                }
            }),
            ("providers-pt", |s| {
                s.page = Page::Providers;
                if let Some(index) = crate::i18n::I18N.find_locale("pt-BR") {
                    crate::i18n::I18N.set_locale(index);
                }
            }),
            ("settings-zh", |s| {
                s.page = Page::Settings;
                if let Some(index) = crate::i18n::I18N.find_locale("zh-CN") {
                    crate::i18n::I18N.set_locale(index);
                }
            }),
            ("settings-ja", |s| {
                s.page = Page::Settings;
                if let Some(index) = crate::i18n::I18N.find_locale("ja") {
                    crate::i18n::I18N.set_locale(index);
                }
            }),
            ("settings-ru", |s| {
                s.page = Page::Settings;
                if let Some(index) = crate::i18n::I18N.find_locale("ru") {
                    crate::i18n::I18N.set_locale(index);
                }
            }),
            ("settings-tw", |s| {
                s.page = Page::Settings;
                if let Some(index) = crate::i18n::I18N.find_locale("zh-TW") {
                    crate::i18n::I18N.set_locale(index);
                }
            }),
            ("settings-profiles", |s| {
                s.page = Page::Settings;
                s.settings.profiles = vec![
                    crate::profiles::Profile { name: "local".into(), base: "http://127.0.0.1:8317".into(), key: "local-secret".into() },
                    crate::profiles::Profile { name: "staging".into(), base: "http://10.0.0.5:8317".into(), key: "staging-secret".into() },
                ];
                s.settings.active = Some("local".into());
            }),
            ("settings-light", |s| {
                s.page = Page::Settings;
                s.settings.appearance = Some("light".into());
            }),
            ("settings-dark", |s| {
                s.page = Page::Settings;
                s.settings.appearance = Some("dark".into());
            }),
        ],
        fonts: FONTS,
        families: ("Inter", "OpenMono"),
        setup: Some(|s, waker| s.jobs.set_waker(waker)),
        poll: Some(poll),
        on_key: None,
    };
    let app = rune::App::new(spec).color_scheme(settings.color_scheme());
    let tray = if rune::tooling::is_headless() { None } else { tray::setup(app.handle()) };
    let app = if tray.is_some() {
        app.keep_running()
    } else {
        app
    };
    app.init(move || State::load(settings, tray)).run();
}

#[cfg(test)]
mod size_probe {
    #[test]
    fn state_size() {
        println!("size_of::<State>() = {}", std::mem::size_of::<super::State>());
    }

    /// Runs one frame of every page on a 1 MB thread, like the Windows main thread.
    #[test]
    fn small_stack() {
        std::thread::Builder::new()
            .stack_size(1024 * 1024)
            .spawn(|| {
                for page in super::Page::ALL {
                    let mut state = super::State::default();
                    state.page = page;
                    let mut rt = rune::Runtime::new(state, super::view, (1120.0, 760.0), rune::Env { system_dark: true, scale: 1.0 });
                    rt.frame(1.0 / 60.0);
                    println!("rendered {page:?}");
                }
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
