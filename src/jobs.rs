//! Background requests: each job runs its blocking API call on Rune's worker pool through
//! [`Latest`], and the app's `poll` drains finished results and folds them into the state.

use rune::Latest;

use crate::api::{self, ApiError, Target};
use crate::clients;
use crate::mcp;
use crate::sessions;
use crate::update;
use crate::usage;

/// What a finished job was for.
#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    Ping,
    AppVersion,
    Config,
    ConfigNode(String),
    ConfigWrite { path: String, op: WriteOp },
    ConfigYaml,
    Logs { after: Option<String>, limit: Option<u32> },
    ErrorLogs,
    LogsClear,
    RequestLog(String),
    ModelDefinitions(String),
    Credentials,
    CredentialStatus { name: String, disabled: bool },
    CredentialRefresh(String),
    CredentialModels(String),
    CredentialDelete { name: String, all: bool },
    OauthStart(String),
    OauthPoll(String),
    OauthCancel(String),
    OauthImportVertex(serde_json::Value),
    CooldownReset(String),
    UsageQueue(u32),
    UsageApiKeys,
    UsageFetch(u32),
    UsageHistory,
    UsageClear,
    Plugins,
    PluginStore,
    PluginInstall { id: String, source: String },
    PluginRemove(String),
    PluginQuota { id: String, auth_index: String },
    PluginQuotaClear { id: String, auth_index: String },
    ApiCall(serde_json::Value),
    ClientsDetect,
    ClientApply { kind: String, base: String, key: String },
    ClientRestore(String),
    McpDetect,
    McpRemove { path: String, key: String, name: String },
    McpAdd { host: String, name: String, entry: serde_json::Value },
    SessionsDetect,
    UpdateCheck,
    UpdateDownload(String),
}

impl Job {
    pub fn is_local(&self) -> bool {
        matches!(self, Job::UsageHistory | Job::UsageClear | Job::ClientsDetect | Job::ClientApply { .. }
            | Job::ClientRestore(_) | Job::McpDetect | Job::McpRemove { .. } | Job::McpAdd { .. } | Job::SessionsDetect
            | Job::UpdateCheck | Job::UpdateDownload(_))
    }
}

/// Which write to apply to a config node.
#[derive(Clone, Debug, PartialEq)]
pub enum WriteOp {
    Put(serde_json::Value),
    Patch(serde_json::Value),
    Delete,
}

/// What a finished job carries back.
#[derive(Clone, Debug)]
pub struct Outcome {
    pub target: Target,
    pub job: Job,
    pub result: Result<serde_json::Value, ApiError>,
}

/// The single in-flight lane of background work.
#[derive(Default)]
pub struct Jobs {
    latest: Latest<Outcome>,
    // Latest::is_pending becomes false before `take`, when a new request would drop the answer.
    busy: bool,
}

impl Jobs {
    pub fn set_waker(&self, waker: rune::Waker) {
        self.latest.set_waker(waker);
    }

    pub fn is_pending(&self) -> bool {
        self.busy
    }

    /// Takes a finished outcome, if one is ready.
    pub fn take(&mut self) -> Option<Outcome> {
        let outcome = self.latest.take()?;
        self.busy = false;
        Some(outcome)
    }

    /// Runs `job` against `target` on the worker pool.
    pub fn start(&mut self, target: Target, job: Job) {
        self.start_with(target, job, execute);
    }

    fn start_with(&mut self, target: Target, job: Job, run: fn(&Target, &Job) -> Result<serde_json::Value, ApiError>) {
        if self.busy { return; }
        self.busy = true;
        self.latest.request(job, move |job| {
            // Rune settles a panicked request without an answer or wake. Always land an
            // outcome so the app can drain the lane and report the failed operation.
            let result = std::panic::catch_unwind(|| run(&target, &job))
                .unwrap_or_else(|_| Err(ApiError::Local(crate::t!("error.jobFailed").into())));
            Outcome { result, job, target }
        });
    }
}

fn execute(t: &Target, job: &Job) -> Result<serde_json::Value, ApiError> {
    match job {
        Job::Ping => api::ping(t),
        Job::AppVersion => api::latest_version(t),
        Job::Config => api::config(t),
        Job::ConfigNode(path) => api::config_path(t, path),
        Job::ConfigWrite { path, op } => match op {
            WriteOp::Put(v) => api::config_put(t, path, v),
            WriteOp::Patch(v) => api::config_patch(t, path, v),
            WriteOp::Delete => api::config_delete(t, path),
        },
        Job::ConfigYaml => api::config_yaml(t).map(serde_json::Value::String),
        Job::Logs { after, limit } => api::logs(t, after.as_deref(), *limit),
        Job::ErrorLogs => api::error_logs(t),
        Job::LogsClear => api::logs_clear(t),
        Job::RequestLog(id) => api::request(t, id),
        Job::ModelDefinitions(channel) => api::model_definitions(t, channel),
        Job::Credentials => api::credentials(t),
        Job::CredentialStatus { name, disabled } => api::credential_status(t, name, *disabled),
        Job::CredentialRefresh(name) => api::credential_refresh(t, name),
        Job::CredentialModels(name) => api::credential_models(t, name),
        Job::CredentialDelete { name, all } => api::credential_delete(t, name, *all),
        Job::OauthStart(provider) => api::oauth_auth_url(t, provider),
        Job::OauthPoll(state) => api::oauth_status(t, state),
        Job::OauthCancel(state) => api::oauth_cancel(t, state),
        Job::OauthImportVertex(credential) => api::oauth_import_vertex(t, credential),
        Job::CooldownReset(index) => api::cooldown_reset(t, index),
        Job::UsageApiKeys => api::usage_api_keys(t),
        Job::UsageQueue(count) | Job::UsageFetch(count) => {
            let value = api::usage_queue(t, *count)?;
            let items = value
                .get("data")
                .or_else(|| value.get("lines"))
                .or_else(|| value.get("events"))
                .or_else(|| value.get("items"))
                .and_then(|v| v.as_array())
                .or_else(|| value.as_array())
                .ok_or_else(|| ApiError::Invalid(crate::t!("error.response").into()))?;
            // The queue is destructive, including reads from Routing and Overview.
            if !items.is_empty() {
                usage::append(items).map_err(|e| ApiError::Local(e.to_string()))?;
            }
            if matches!(job, Job::UsageQueue(_)) { Ok(value) } else { events_value() }
        }
        Job::UsageHistory => events_value(),
        Job::UsageClear => {
            usage::clear().map_err(|e| ApiError::Local(e.to_string()))?;
            Ok(serde_json::json!([]))
        }
        Job::Plugins => api::plugins(t),
        Job::PluginStore => api::plugin_store(t),
        Job::PluginInstall { id, source } => api::plugin_install(t, id, source),
        Job::PluginRemove(id) => api::plugin_remove(t, id),
        Job::PluginQuota { id, auth_index } => api::plugin_quota(t, id, auth_index),
        Job::PluginQuotaClear { id, auth_index } => api::plugin_quota_clear(t, id, auth_index),
        Job::ApiCall(body) => api::request_api_call(t, body),
        Job::ClientsDetect => clients_result(Ok(clients::detect(&clients::home()))),
        Job::ClientApply { kind, base, key } => {
            let home = clients::home();
            let status = clients::detect(&home).into_iter().find(|c| &c.kind == kind);
            match status {
                Some(status) => clients_result(clients::apply(&status, base, key).map(|(backup, path)| {
                    serde_json::json!({ "backup": backup.display().to_string(), "path": path.display().to_string() })
                })),
                None => Err(ApiError::Local(crate::t!("clients.notFound").into())),
            }
        }
        Job::ClientRestore(kind) => {
            let home = clients::home();
            let status = clients::detect(&home).into_iter().find(|c| &c.kind == kind);
            match status {
                Some(status) => clients_result(
                    clients::restore(&status).map(|backup| serde_json::json!({ "restored": backup.display().to_string() })),
                ),
                None => Err(ApiError::Local(crate::t!("clients.notFound").into())),
            }
        }
        Job::McpDetect => clients_result(Ok((mcp::detect(), mcp::skills()))),
        Job::McpRemove { path, key, name } => clients_result(
            mcp::remove(std::path::Path::new(path), key, name)
                .map(|backup| serde_json::json!({ "backup": backup.display().to_string() })),
        ),
        Job::McpAdd { host, name, entry } => match mcp::HOSTS.iter().find(|h| h.label == host) {
            Some(spec) => clients_result(mcp::add_server(&mcp::host_path(spec), spec.key, name, entry).map(|backup| {
                serde_json::json!({ "backup": backup.display().to_string(), "name": name })
            })),
            None => Err(ApiError::Local(crate::t!("clients.notFound").into())),
        },
        Job::SessionsDetect => clients_result(Ok(sessions::scan(&clients::home()))),
        Job::UpdateCheck => update::latest().map(|r| serde_json::to_value(r).unwrap_or_default()),
        Job::UpdateDownload(url) => update::download(url).map(|p| serde_json::json!(p.to_string_lossy())),
    }
}

/// Turns local file work into the job result type.
fn clients_result<T: serde::Serialize>(result: std::io::Result<T>) -> Result<serde_json::Value, ApiError> {
    result.and_then(|v| serde_json::to_value(v).map_err(std::io::Error::other)).map_err(|e| ApiError::Local(e.to_string()))
}

/// The stored usage history as a JSON array of events.
fn events_value() -> Result<serde_json::Value, ApiError> {
    clients_result(usage::load())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panic_wakes_the_lane_and_untaken_results_are_not_superseded() {
        let mut jobs = Jobs::default();
        let (wake, ready) = std::sync::mpsc::channel();
        jobs.set_waker(std::sync::Arc::new(move || { let _ = wake.send(()); }));
        let target = Target::new("", "");
        jobs.start_with(target.clone(), Job::Ping, |_, _| panic!("worker failed"));
        ready.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        assert!(jobs.is_pending());
        jobs.start(target, Job::Config);
        let outcome = jobs.take().unwrap();
        assert_eq!(outcome.job, Job::Ping);
        assert!(matches!(outcome.result, Err(ApiError::Local(_))));
        assert!(!jobs.is_pending());
    }
}
