# CLIProxy

A native desktop frontend for [CLIProxyAPI](https://github.com/router-for-me/CLIProxyAPI), written in Rust with the [Rune](https://github.com/anomalyco/rune) UI framework.

CLIProxyAPI turns your CLI AI subscriptions (Claude Code, Codex, Gemini, Antigravity, Kimi, xAI, ...) into OpenAI / Claude / Gemini-compatible APIs. CLIProxy ships the app you actually want to run it with: connect to a server, manage accounts, sign in providers, wire your coding agents to it, and watch it work - all from one native window.

![Overview](docs/screenshots/overview.png)

## Built with SubQ Savant

I used [SubQ Savant](https://docs.subq.ai/using-the-api/models/#subq-savant-14), a model with a context window of up to 4 million tokens, through OpenCode and the SubQ API. Savant ran the main development thread: it planned the work, delegated implementation tasks, and reviewed the changes in that same thread. That kept the Rust Management API client, background jobs, and Rune desktop UI in view together during review.

Astra helped with UI layout on three occasions. Savant handled the overall implementation and review. The app itself is written in Rust with Rune; Savant was used during development, not as a runtime dependency.

## Features

**Server & connection**
- Connect to a local or remote CLIProxyAPI server through the v8 Management API (management key, saved profiles, connection status)
- Start, stop and supervise the local server process: locate the binary, port, LAN exposure, live stdout/stderr log
- Overview dashboard with endpoints, versions, model count and quick stats
- Guided setup wizard for first-time configuration
- Tray mode: keep the server running in the background

**Providers & accounts**
- Config editor: browse the live config tree, load/patch/replace/delete nodes, view raw YAML, send arbitrary Management API requests
- Credential manager: enable/disable, refresh, delete, inspect models, reset cooldowns
- OAuth sign-in for Claude, Codex, Antigravity, Kimi, Kimi AI, xAI, Devin and Meta, plus Vertex credential import
- API-key provider aggregation and client access keys
- Antigravity manager: accounts, model definitions, per-account models

**Agents & clients**
- One-click agent setup for Claude Code, OpenCode, Crush, Qwen Code, Zed and Continue - writes the right config shape for each, backs up before every change, restores on demand
- Codex session browser: scan `~/.codex/sessions`, newest first, with cwd and the first prompt
- MCP & Skills manager: detect, add and remove MCP servers across Claude Code, OpenCode and Crush, browse local Agent Skills

**Observability**
- Logs viewer: tail, filter, error logs, request lookup, model definitions per channel
- Usage analytics: local history with per-model / per-provider / per-key breakdowns and 5h / 7d quota windows
- Routing view: live usage queue of in-flight requests
- Plugins: installed list, store, install / remove, per-plugin quota

**Polish**
- OpenCode-inspired design system built on `rune-kit`: light / dark / system appearance
- Six languages: English, Português (BR), 简体中文, 繁體中文, 日本語, Русский
- Inter for UI, OpenMono for code

## Screenshots

| | |
|---|---|
| ![Clients](docs/screenshots/clients.png) | ![Settings](docs/screenshots/settings.png) |
| ![Usage](docs/screenshots/usage.png) | ![Logs](docs/screenshots/logs.png) |
| ![Providers](docs/screenshots/providers.png) | ![OAuth](docs/screenshots/oauth.png) |
| ![Routing](docs/screenshots/routing.png) | ![MCP & Skills](docs/screenshots/mcp.png) |
| ![Wizard](docs/screenshots/wizard.png) | ![Antigravity](docs/screenshots/antigravity.png) |

## Getting started

### Prerequisites

- Rust (edition 2024; the Rune checkout pins 1.99.1 via `rust-toolchain.toml`)
- Windows: the MSVC toolchain with the Visual Studio C++ build tools (GNU targets also need MinGW binutils)
- Linux: `libxkbcommon0` and `libwayland-client0`
- A [Rune](https://github.com/anomalyco/rune) checkout - this project builds against Rune through path dependencies (`../rune-ui` by default)

### Build and run

```powershell
# from the directory that contains both checkouts
git clone https://github.com/anomalyco/rune rune-ui
git clone https://github.com/rakheOmar/cliproxy-gui
cd cliproxy-gui
cargo run
```

If your Rune checkout lives elsewhere, update the `rune`, `rune-kit`, `rune-theme-opencode` and `[patch.crates-io]` paths in `Cargo.toml`.

### Headless rendering

Debug builds accept Rune's tooling flags - no window, no display server:

```powershell
cargo run -- --snap overview.png --scene overview
cargo run -- --tree tree.txt --scene clients
cargo run -- --list-scenes
```

## How it's built

- **Rune** for everything UI: a single owned `State`, pure `fn view(&State, &mut Cx<State>) -> El` functions, Taffy layout, GPU-rendered instances. No web view, no Electron.
- **Blocking HTTP on a worker lane**: every Management API call runs as a `Job` on Rune's `Latest` worker pool; `poll` drains outcomes into state, so the UI thread never blocks.
- **Test-only mock server** implementing the v8 Management API, so the client and every flow are testable without a running CLIProxyAPI.
- Unit tests per module plus headless Rune runtime tests; no test framework dependencies.

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the full module map and data flow.

## Project layout

```
src/
  main.rs          entry point (headless-safe big-stack thread)
  app.rs           State, state machines, AppSpec, poll/apply
  app/             shell, sidebar, tray, per-page views
  api.rs           CLIProxyAPI v8 Management API client
  jobs.rs          background job lane (Latest<Outcome>)
  server.rs        local server process manager
  profiles.rs      settings and saved server profiles
  clients.rs       agent-client config detection / apply / restore
  mcp.rs           MCP servers and Skills
  sessions.rs      Codex session browser
  usage.rs         usage history and quota windows
  update.rs        release lookup and download
  i18n.rs          generated locale catalog
locales/           six locale catalogs
fonts/             OpenMono (UI mono) - Inter ships with the Rune theme
```

## Development

```powershell
cargo test        # unit tests + mock-server API tests
cargo build
```

The ignored `real_server_smoke` test runs the Management API against a live server:

```powershell
$env:CLIPROXY_REAL_URL = "http://127.0.0.1:8317"
$env:CLIPROXY_REAL_KEY = "<management key>"
cargo test real_server_smoke -- --ignored
```

## License

MIT - see [LICENSE](LICENSE). The bundled OpenMono font is licensed under the SIL Open Font License (see `fonts/OpenMono-OFL.txt`).
