# Architecture

## 1. Overview

CLIProxy (`cliproxy-gui`) is a native desktop frontend for the CLIProxyAPI server, written in
Rust with the Rune UI framework. It talks to a CLIProxyAPI instance over the v8 Management API
(HTTP + a bearer management key), and it can also start, stop and supervise a local server
process. Around that connection it manages credentials and OAuth sign-ins, edits the server
config, browses logs, usage history and routing state, installs plugins, and wires local coding
agents (Claude Code, OpenCode, Crush, Qwen, Zed, Continue) and MCP servers to the proxy. All
persistence is local files: `settings.json`, `usage.jsonl` and per-client config backups.

```text
                    ┌──────────────────────────────────────┐
                    │        CLIProxyAPI server            │
                    │  local child process or remote host  │
                    └───────────────▲──────────────────────┘
                                    │  v8 Management API (HTTP, bearer key)
                                    │  blocking ureq calls on worker threads
┌───────────────────────────────────┴────────────────────────────────────┐
│ cliproxy-gui (Rust + Rune)                                              │
│                                                                        │
│   State ──▶ view(&State) → El ──▶ shell: sidebar | header | page | toast│
│     ▲                                      │                           │
│     │ apply(Outcome)                       │ on_press / on_edit        │
│     │                                      ▼                           │
│   poll(now, tx) ◀──── waker ───── Jobs (Latest<Outcome>) ──▶ Rune worker│
│     │        │                                               pool       │
│     └─ next_job → start (one job at a time)                             │
│                                                                        │
│   side files: settings.json, usage.jsonl, <client config>.bak-<millis> │
└────────────────────────────────────────────────────────────────────────┘
```

## 2. Runtime model

### One owned state, pure views

`State` (`src/app.rs:136`) is the whole app state: saved settings, the current page, the
connection and process machines, the server process, the job lane, form fields, one
`Load<T>` per page dataset and the toast. Rune owns it; every page is a plain function
`fn(&State, &Kit) -> El` and the root view is

```rust
pub fn view(s: &State, cx: &mut Cx<State>) -> El { shell(s, cx) }
```

`shell` (`src/app/shell.rs:15`) builds the sidebar, header, active page and toast. Nothing
in a view mutates state; all mutation happens in event handlers (`s.start(...)`,
`s.page = ...`, text-field `on_edit`) or in `poll`.

### The poll scheduler

Rune calls `poll(s: &mut State, now: f64, tx: &mut Tx) -> bool` (`src/app/poll.rs:90`) each
frame, and again when something asks for a wakeup. It runs four phases in order:

1. **Target sync** – `sync_target(&s.target())` compares the URL/key fields with the endpoint
   the page data came from. On a change it clears all remote data, cancels page subscriptions,
   resets edit fields, and sets `discard_remote` if a job was in flight.
2. **Drain results** – `s.jobs.take()` yields at most one finished `Outcome`, folded into the
   state by `apply(outcome, tx)`.
3. **Housekeeping** – on the Logs page, drain the local server's piped stdout/stderr
   (`server.drain()`); re-check the child process (`is_running`, waking every 0.5 s while it
   runs) and move `ProcessState` to `Running` / `Stopped` / `NotLocated`; expire the toast
   (5 s) or wake at its deadline.
4. **Schedule** – if the lane is free, `next_job(now, tx, remote)` picks the next job and
   `start` launches it.

`next_job` (`src/app/poll.rs:61`) is a strict priority list:

| Priority | Condition | Job |
|---|---|---|
| 1 | OAuth waiting and `now >= next_oauth_poll` | `OauthPoll(state)` (else `wake_at`) |
| 2 | Usage page, `usage` idle | `UsageHistory` |
| 3 | MCP page, servers idle | `McpDetect` |
| 4 | Clients page, clients idle | `ClientsDetect` |
| 5 | Clients page, sessions idle | `SessionsDetect` |
| 6 | Antigravity page, remote, credentials idle | `Credentials` |
| 7 | Logs page, remote, 5 s since last poll (or the first poll) | `Logs { after: cursor, limit: 200 }` |
| 8 | Routing page, remote, live switch on, 3 s since last poll (or empty queue) | `UsageQueue(50)` |
| 9 | Remote, connected, version never checked | `AppVersion` |

OAuth polling is checked before the page switch: when due it returns the poll job
immediately, so a waiting sign-in keeps polling even while another page is open; when not
due it only requests a wakeup and the page jobs still run. Only one job ever runs: `State::start`
returns immediately when `jobs.is_pending()`, and `Jobs::start` has the same guard.

### The single job lane

`Jobs` (`src/jobs.rs:86`) wraps Rune's `Latest<Outcome>` plus a `busy` flag. `Latest` is a
one-slot lane: a new request supersedes an untaken answer, and its `is_pending` flips
before `take`, so `busy` tracks the lane explicitly. `start` calls `Latest::request(job,
closure)`; the closure runs on Rune's worker pool, wraps the blocking `execute` in
`catch_unwind`, and always lands an `Outcome` (a panic becomes `ApiError::Local`).

### Wakeups

`AppSpec::setup` installs the runtime waker into the lane (`jobs.set_waker`), so a worker
completion wakes `poll`. Deadlines are requested with `tx.wake_at(due)` on Rune's logical
clock (`Tx::clock`). `tx.instant()` does not wake anything: it marks the current commit to
be applied without animation (layout snaps, elements mount/unmount at once), and it is
called whenever a job starts or an outcome lands so results appear immediately.

### App wiring

`app::run` (`src/app.rs:666`) loads settings, initializes i18n, then builds
`rune::AppSpec<State>`: title `CLIProxy`, 1120×760 (min 820×540), `init: State::default`,
`view`, a list of named scenes (one per page plus locale/appearance variants used by
`--scene`), the font list `FONTS` (Inter from the OpenCode theme plus OpenMono), family
names `("Inter", "OpenMono")`, `setup` (waker), `poll`, and `on_key: None`. It applies the
saved color scheme, installs the tray unless headless, and calls `.keep_running()` when a
tray exists so the server can outlive the window. `State::load` then merges saved settings:
profile fields, port, client base URL and the located server binary.

## 3. Module map

| File | Responsibility | Depends on |
|---|---|---|
| `src/main.rs` | Entry point; declares modules; on Windows debug builds runs the app on a 64 MiB thread when headless | all modules, `rune::tooling` |
| `src/app.rs` | `State`, `Page`, `Connection`, `ProcessState`, `OAuthSession`, `Load<T>`, `Toast`; `start`/`write`/`apply`/`persist`/profile actions; `AppSpec` and `run` | `api::Target`, `jobs`, `profiles`, `server`, `i18n`, `poll`, `shell`, `tray`, `views` |
| `src/app/poll.rs` | The poll scheduler, target sync/reset, server-stopped handling, `next_job` | app state, `jobs` |
| `src/app/shell.rs` | Window shell: sidebar navigation, header (connection badge, server start/stop, connect, settings), toast | app state, `i18n`, `jobs`, `views`, `rune-kit`, theme |
| `src/app/tray.rs` | System tray: menu (open/hide/start/stop/quit), generated ring-and-dot icon | app state, `i18n`, `rune::tray` |
| `src/app/views/mod.rs` | Page dispatch plus shared builders (`Section`, `field`, `hint`, `text_row`, `json_editor`, `object_rows`, `list_rows`, `error_line`) | app state, `rune-kit` |
| `src/app/views/*.rs` | One file per page body (see §5) | app state, `jobs`, `i18n`, domain modules |
| `src/api.rs` | Typed v8 Management API client over `ureq`; `Target`, route functions, `ApiError`, public JSON/download helpers | `ureq`, `serde_json`, `i18n` |
| `src/jobs.rs` | `Job` enum, `WriteOp`, `Outcome`, `Jobs` lane, `execute` dispatch from job to blocking call | `rune::Latest`, `api`, `clients`, `mcp`, `sessions`, `update`, `usage` |
| `src/server.rs` | Local CLIProxyAPI child process: locate binary, start with `--config`, pipe stdout/stderr, stop, bounded history | `i18n` |
| `src/profiles.rs` | `Profile`, `Settings` (load/save), settings path, private file creation and atomic `replace_file` | `rune` (`ColorScheme`), serde |
| `src/clients.rs` | Agent-client specs, detection, config merge per client shape, backup/restore | `profiles` (file helpers), `i18n` |
| `src/mcp.rs` | MCP server discovery/add/remove across host files; agent skill discovery | `clients` (home, JSON helpers) |
| `src/sessions.rs` | Codex session browser over `~/.codex/sessions` JSONL rollouts | std only |
| `src/usage.rs` | Usage events, history store (`usage.jsonl`), 5 h/7 d window rollup and breakdowns | `profiles` (path, `replace_file`), `i18n` |
| `src/update.rs` | App release lookup from a feed, semver comparison, platform asset picking, staged download | `api` (public JSON/download), `i18n` |
| `src/i18n.rs` | Generated catalog, process-wide `I18N`, `t!`/`key!` macros, page labels, locale init | `rune-i18n`, `app::Page` |
| `src/mock.rs` | Test-only HTTP mock of the Management API | `api::Target` |
| `src/fonts.rs` | Test-only check that OpenMono resolves to the mono slot | `app::FONTS`, `rune` text |

## 4. Data flow

### A UI action to a re-render

```text
on_press(|s, tx| s.start(Job::Ping, tx))
  State::start                      src/app.rs:325
    busy?            → return
    remote job?      → sync_target, require base+key, set Connection::Connecting
                       (or reset OAuth / mark version-checked for those jobs)
    Jobs::start(target, job)        src/jobs.rs:109
      Latest::request(job, |job| {
        catch_unwind(|| execute(&target, &job))   ← Rune worker thread
          api::ping / clients::apply / mcp::… / usage::… / update::…   (blocking)
        → Outcome { target, job, result }
      })
    tx.instant()
  … worker finishes → waker → poll
  poll: jobs.take() → apply(outcome, tx)        src/app.rs:442
    stale (target switched / discard_remote)? → drop
    error?  → map to Load::Failed / logs_error / oauth.status, maybe Connection::Failed
    success → map job to state (e.g. Ping → Connected { version })
    tx.instant()
  view(&State) re-renders
```

Writes use the same path: `State::write(path, op, tx)` is `start(Job::ConfigWrite{..})`, and a
successful write reloads `/config` (`Job::Config`) so the config tree stays live. Several
successful mutations chain another job (credentials refresh, clients re-detect, MCP re-scan,
plugin reload) inside `apply`.

Local-only jobs (`Job::is_local`, `src/jobs.rs:61`) never touch the network: usage history,
client/MCP/session detection and mutation, and update check/download. They still run through
the same lane, so they serialize with remote calls.

### State machines

| Machine | Variants | Transitions |
|---|---|---|
| `Connection` (`app.rs:73`) | `NotConfigured` (default), `Connecting`, `Connected { version }`, `Failed(String)` | `start` sets `Connecting` for remote jobs (always for Ping); a successful remote outcome turns `Connecting` into `Connected`; `Ping` fills `version` from the `X-CPA-VERSION` header. Errors set `Failed` when refused, a Ping, while connecting, or a transport error (except `AppVersion`). `sync_target` resets to `NotConfigured`. |
| `ProcessState` (`app.rs:83`) | `NotLocated` (default), `Stopped`, `Running` | Recomputed every poll from `ServerProcess::is_running` and whether a binary path is set; `set_server_running` starts/stops the child and sets it directly. Leaving `Running` calls `server_stopped`. |
| `OAuthSession` / `OAuthStatus` (`app.rs:92`, `:101`) | status `Idle` (default), `Waiting`, `Done`, `Failed(String)` | `OauthStart` fills provider/state/url/user-code and sets `Waiting` (with a 2 s poll deadline) or `Failed` if malformed; `OauthPoll` maps server `ok`/`wait`/other to `Done`/`Waiting`/`Failed`; `Done` toasts and reloads credentials; `OauthCancel` resets the session. |
| `Load<T>` (`app.rs:111`) | `Idle` (default), `Ready(T)`, `Failed(String)` | Per-dataset tri-state: set `Ready`/`Failed` by `apply`, reset to `Idle` on target change or when a dependent dataset is invalidated. `ready()` returns the value. |

`State::apply` also resets dependent loads: a new credentials list drops per-credential
models, a usage queue outcome drops the old queue, and a target switch clears every remote
load, log buffer and cursor.

## 5. Pages

`Page` (`src/app.rs:30`) has 14 variants; `Page::ALL` fixes the sidebar order and
`Page::label` gives the English element name (UI text uses `i18n::page_label`).

| Page | What it does |
|---|---|
| `Overview` | Connection badge, server/process/endpoint fields, quick usage stats. |
| `Providers` | The live config tree, path editor (load/patch/replace/delete), raw YAML, arbitrary API call. |
| `Keys` | Client API keys from `access.api-keys` and per-key usage totals. |
| `Usage` | Local usage summary: 5 h/7 d windows and per-model/provider/key breakdowns. |
| `Credentials` | Account list with enable/disable, models, refresh, cooldown reset and delete. |
| `Antigravity` | Antigravity-filtered accounts, model definitions and per-account models. |
| `Oauth` | Provider sign-in buttons, the current OAuth session, Vertex JSON import. |
| `Clients` | Agent-client cards (configure/restore) plus Codex session browsing. |
| `Mcp` | MCP server list, add form, and local agent skills. |
| `Routing` | Usage queue as a routing map with a live-refresh switch. |
| `Logs` | Server log tail + filter, error log, request lookup, model definitions. |
| `Plugins` | Installed plugins, store catalog, quota read/clear. |
| `Settings` | Management URL/key, language, appearance, profiles, binary/port, update check. |
| `Wizard` | Four-step setup: connect, server, profile, finish. |

The shell wraps every page: sidebar (256 pt), header (44 pt) and the page column capped at
728 pt inside the main panel.

## 6. Persistence

### `settings.json`

`Settings` (`src/profiles.rs:22`) holds `profiles` (name/base/key), `active` profile name,
`binary`, `port` (default 8317), `locale` and `appearance` ("light"/"dark"/none = system).
It lives at `<platform config dir>/cliproxy-gui/settings.json`: `%APPDATA%` on Windows,
`~/Library/Application Support` on macOS, `$XDG_CONFIG_HOME` or `~/.config` elsewhere.

- `load` falls back to defaults when the file is missing or unparseable, and repairs port 0.
- `save_to` first re-parses an existing file and refuses to overwrite it if it is corrupt, so
  a bad read can never erase saved profiles.
- `replace_file` writes to a same-directory `.cliproxy-<pid>-<n>.tmp` (0600 on Unix), syncs,
  then renames; it refuses symlinks, non-files and read-only destinations.
- Profiles are upserted by name and the upserted one becomes active; deleting the active
  profile clears the active marker and the connection fields.

### `usage.jsonl`

`usage::store_path` is `settings.json`'s directory with the file name `usage.jsonl`. Each
line is one raw server usage event. The store keeps at most `MAX_EVENTS = 5000` lines and
32 MiB; reads start from the recent tail of an oversized file, appends skip exact duplicate
lines, and rewrites go through `replace_file`. `load` parses lines tolerantly
(`from_value` accepts several field names, nested `usage`/`tokens`, epoch seconds/millis/
micros and RFC 3339 times) into `UsageEvent`s, which `summarize` rolls up as of "now".

### Client config backups

Before any client or MCP write, `clients::backup` copies the file to
`<name>.bak-<unix millis>` next to the original (a missing file backs up as `{}`). Timestamps
collide-resolve by incrementing the stamp. `newest_backup` picks the highest stamp; the
Clients page offers restore, which re-backs up the current file and writes the backup back.

## 7. HTTP / Management API

`Target` (`src/api.rs:8`) is a trimmed base URL plus key; every request goes to
`{base}/v8/management{path}` with `Authorization: Bearer <key>`. The shared `ureq` agent
never follows redirects (so the key cannot leak to another host), treats non-2xx as normal
responses, and has a 15 s global timeout. JSON is sent with `Content-Type: application/json`;
the Vertex import is the one multipart request (`/oauth/import?provider=vertex`).

Routes used (all exercised by the mock):

| Area | Route |
|---|---|
| Config | `GET /config`; `GET/PUT/PATCH/DELETE /config/<path>`; `GET /config.yaml` |
| Server | `GET /server/server-id` (ping; returns `X-CPA-VERSION`); `GET /server/latest-version` |
| Logs | `GET /observability/logs?cursor=&limit=`; `GET /observability/logs/errors`; `DELETE /observability/logs`; `GET /observability/logs/requests/<id>` |
| Requests | `POST /requests/api-call` |
| Usage | `GET /observability/usage/queue?count=`; `GET /observability/usage/api-keys` |
| Credentials | `GET /credentials`; `PATCH /credentials/status`; `DELETE /credentials?name=` / `?all=true`; `GET /credentials/models?name=`; `POST /credentials/refresh` |
| OAuth | `GET /oauth/auth-url?provider=&is_webui=true`; `GET /oauth/status?state=`; `DELETE /oauth/session?state=`; `POST /oauth/import?provider=vertex` |
| Routing | `POST /routing/cooldown/reset`; `GET /routing/model-definitions/<channel>` |
| Plugins | `GET /plugins`; `GET /plugins/store`; `POST /plugins/store/<id>/install?source=`; `DELETE /plugins/<id>`; `GET/DELETE /plugins/<id>/quota?auth_index=` |

Response handling: `/config.yaml` and request-record routes are kept as text; 204/205 become
`null`; `/server/server-id` is validated and reduced to the version header. Errors map to
`ApiError` (`src/api.rs:294`):

| Status | Result |
|---|---|
| 2xx with invalid JSON | `Invalid` |
| 401 | `Status { status: 401, code: "unauthorized", .. }` |
| 403 | `Status { status: 403, code: "forbidden", .. }` |
| other non-2xx | `Status` with `code` from the body's `error`/`code` and a message from `message` or a code-specific fallback (`not_found`, `invalid_path`, generic refused) |
| no response | `Transport` |

`is_refused()` is true for 401/403 and drives the connection's `Failed` state. The mock
server (`src/mock.rs`, compiled only for tests) binds `127.0.0.1:0`, accepts the key
`test-key`, routes every path above, echoes write arguments, simulates a wrong-key 401, an
unknown-route 404, invalid JSON on a 200, and a truncated download.

## 8. i18n

`build.rs` calls `rune_i18n::codegen::generate("locales", OUT_DIR)`, and `src/i18n.rs`
includes the generated file as module `catalog` (`KEYS`, `PLURALS`, `CATALOG`). Source
catalogs are flat JSON per locale under `locales/app/` plus `locales/locales.json`, which
declares the layer `app` and six locales: `en`, `pt-BR`, `zh-CN`, `zh-TW`, `ja`, `ru`.
Missing keys fall back through the catalog.

- `I18N` is the process-wide `I18n` over `CATALOG`.
- `t!("key")` returns the current locale's `&'static str`; `t!("key", name = value, ...)`
  formats `{{name}}` placeholders and returns a `String`. Keys are checked at compile time.
- `key!("key")` yields a `Key` constant for tables of keys.
- `init(locale)` selects the saved locale or negotiates the system languages; the Settings
  language picker persists a choice and rebuilds the tray menu.

## 9. Testing

Everything uses the standard Rust test harness; `Cargo.toml` has no dev-dependencies and no
external test framework.

- **Unit tests per module** – `#[cfg(test)] mod tests` in `api`, `clients`, `mcp`,
  `profiles`, `server`, `sessions`, `usage`, `update`, `jobs`, `poll`, `shell` and `fonts`,
  covering parsing, path safety, backup/restore, bounds, error mapping and state transitions.
- **Mock v8 server** – `api`'s tests run against `mock::Mock`, so every route, the 401/404
  paths and an incomplete download are tested without a CLIProxyAPI instance. The ignored
  `real_server_smoke` test hits a real server from `CLIPROXY_REAL_URL`/`CLIPROXY_REAL_KEY`.
- **Rune Runtime headless tests** – `shell_renders_every_page` renders every page with
  `Runtime::new(state, view, size, Env{..}).frame(..)` and asserts the sidebar/header exist;
  `nav_press_switches_page` drives pointer events through `find`/`pointer_down`/`pointer_up`.
  `app.rs`'s `size_probe` tests print the `State` size and render every page on a 1 MB
  thread, mimicking the Windows main thread.
- **CLI tooling** – debug builds accept Rune's headless flags, e.g. `--snap out.png`,
  `--tree out.txt`, `--scene <name>`, `--script <json>`, `--list-scenes`. The named scenes
  are declared in the `AppSpec` (`src/app.rs:675`): one per page plus `settings-pt`,
  `providers-pt`, `settings-zh`, `settings-ja`, `settings-ru`, `settings-tw`,
  `settings-profiles`, `settings-light` and `settings-dark`.

## 10. Build and platform notes

- **Edition 2024**, MSVC toolchain on Windows (README; the Rune checkout pins the toolchain).
- **Path dependencies into `../rune-ui`**: `rune`, `rune-kit`, `rune-theme-opencode` and
  `rune-i18n` (also a build-dependency with the `codegen` feature).
- **`[patch.crates-io]`**: Rune's winit/wgpu stack is patched to vendored forks
  (`wgpu-hal`, `naga`, `winit`, `sctk-adwaita`, `parley_engine`). Cargo does not inherit a
  dependency's patch table, so this crate repeats it.
- **Features/profiles**: `hot = ["rune/hot"]`; `rune.toml` configures dev hot-patching for
  the view files; `profile.rune-hot` inherits dev with `debug = 0` and optimizes `png` and
  `fdeflate`.
- **Windows headless stack**: a debug build moves large values through deep frames and
  overflows the 1 MB main-thread stack, but winit needs the event loop on the main thread
  for a windowed run. `main` therefore spawns the app on a named 64 MiB thread only when
  `#[cfg(all(windows, debug_assertions))]` and `rune::tooling::is_headless()`; otherwise it
  calls `app::run()` directly.
- **Platform-specific code** guarded in source: Windows `CREATE_NO_WINDOW` for the server
  child, Windows/MSVC vs. Unix private file modes, `USERPROFILE` vs. `HOME`, and per-OS
  settings directories and binary candidate names.
