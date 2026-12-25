# mcp-dock-lib-rs

[![crates.io](https://img.shields.io/crates/v/mcp-dock-lib-rs.svg)](https://crates.io/crates/mcp-dock-lib-rs)
[![docs.rs](https://docs.rs/mcp-dock-lib-rs/badge.svg)](https://docs.rs/mcp-dock-lib-rs)
[![license](https://img.shields.io/badge/license-MIT-blue.svg)](https://github.com/MustCodeAl/mcp-dock-lib-rs/blob/main/LICENSE)

Install, verify, sync, audit, and repair Model Context Protocol (MCP) server configs across 46 AI clients from your Rust binary.

Every editor and CLI stores MCP servers in a different path, schema, or CLI subcommand. Add `mcp-dock-lib-rs` to your server or CLI so users can register it once without editing JSON, TOML, or YAML files by hand.

## Install

```toml
[dependencies]
mcp-dock-lib-rs = "0.4"
```

Requires Rust `1.100` (edition `2024`). Core functionality has no async runtime dependency.

Register your server in every detected client and verify each written config:

```rust
use mcp_dock_lib_rs::{detected_clients, dock};

let (reports, checks) = dock("my-tool", ["mcp"])
    .install_and_verify_detected()?;

let clients = detected_clients()?;
```

## What it handles

- Detects 46 editors, CLIs, terminals, and desktop apps on macOS, Linux, and Windows, and translates entries into each client's JSON, TOML, YAML, or CLI schema.
- Syncs registered servers from one client to others, installs skills into the `.agents/skills/` standard, and saves timestamped config snapshots for rollback.
- Audits installed configs without needing an expected server list, catching missing binaries, broken symlinks, syntax errors (`file:line:col`), wrong root keys, plaintext secrets, retired services, and cross-client skew.
- Keeps credentials out of config files with OS keychain and `${ENV_VAR}` references (`SecretRef`), blocks plaintext secrets in project-scoped configs, preserves Homebrew symlinks, and backs up files before writing.
- Generates setup outputs for Docker MCP Toolkit, 18 web/workflow/SDK platforms, Windows `odr.exe`, macOS `launchd` and Xcode, Linux `systemd --user`, and 19 terminal or reverse-engineering bridges.

## Common recipes

### Install with options and dry-run

```rust
use mcp_dock_lib_rs::{Scope, dock};

let reports = dock("my-tool", ["mcp"])
    .env("MY_TOOL_MODE", "fast")
    .scope(Scope::User)
    .dry_run(true)
    .install_detected()?;
```

Or use the built-in declarative macros (`dock_install!`, `dock_audit!`, `dock_entry!`, `dock_targets!`):

```rust
let reports = mcp_dock_lib_rs::dock_install!("my-tool", ["mcp"], { "LOG_LEVEL" => "info" })?;
let audit = mcp_dock_lib_rs::dock_audit!()?;
```

### Audit and repair existing configs

```rust
use mcp_dock_lib_rs::{Client, Env, Scope, audit_detected, diagnose, doctor_fix};

let audit = audit_detected()?;
println!("{}", audit.format_human());

let env = Env::detect()?;
let diag = diagnose(&env, &Client::ALL, Scope::User, &entries);
let repaired = doctor_fix(&env, &Client::ALL, Scope::User, &entries, false);
```

### Sync clients, install Agent Skills, and roll back

```rust
use mcp_dock_lib_rs::{
    Client, Env, Scope, install_agent_skill, rollback_to_snapshot,
    save_history_snapshot, sync_clients,
};

let env = Env::detect()?;

// Copy registered servers from Claude Code into Cursor and Antigravity.
let synced = sync_clients(
    &env,
    Client::ClaudeCode,
    &[Client::Cursor, Client::Antigravity],
    Scope::User,
    false,
    false,
)?;

// Save a named snapshot before changes, then roll back if needed.
if let Some(snap) = save_history_snapshot(&env, Client::Cursor, Scope::User, "pre-upgrade")? {
    rollback_to_snapshot(&env, Client::Cursor, Scope::User, &snap.id)?;
}

// Write a skill to ~/.agents/skills/my-tool/SKILL.md and mirror to selected clients.
install_agent_skill(
    &env,
    Scope::User,
    "my-tool",
    "# My Tool\nUse the my-tool MCP server for workspace tasks.\n",
    &[Client::Antigravity, Client::Cursor],
    false,
)?;
```

### Remote HTTP servers and explicit install options

```rust
use mcp_dock_lib_rs::{
    Client, Env, InstallMethod, InstallOptions, Scope, ServerTarget, install_target,
};

let env = Env::detect()?;
let target = ServerTarget::streamable_http_port("127.0.0.1", 8931, "/mcp")
    .with_port(9000)
    .with_header("Authorization", "Bearer ${MY_TOOL_TOKEN}");

let report = install_target(
    &env,
    Client::Cursor,
    "my-tool",
    &target,
    InstallOptions {
        scope: Scope::User,
        method: InstallMethod::File,
        ..Default::default()
    },
)?;
```

## Optional features

All framework integrations and the interactive TUI are opt-in:

| Feature | Adds |
| --- | --- |
| `rmcp` | One-line `rmcp::ServerHandler` install and embeddable `McpInstallerServer` (`MutationPolicy::ReadOnly` default) |
| `rmcp-client` | Live stdio probing (`initialize` + `tools/list`) and tool calls via `TokioChildProcess` |
| `rmcp-router` | Composable router adapter (`installer_router`) for `rmcp-router` |
| `openapi` | Wrap an OpenAPI 3.x spec as an `rmcp` server via `rmcp-openapi` and install it |
| `rust-mcp-sdk` | One-line install for `rust-mcp-sdk` (`2.x`) `ServerDetails` and running servers |
| `usage-rmcp` | Generate an `rmcp` server directly from a `usage-rs` KDL CLI spec without a shell |
| `tui` | Drop-in `ratatui` + `crossterm` interactive installer TUI (plus headless `TuiState`) |

### `rmcp` server install and live probing

```toml
[dependencies]
mcp-dock-lib-rs = { version = "0.4", features = ["rmcp", "rmcp-client"] }
```

```rust
use std::time::Duration;

// Install from an rmcp::ServerHandler
let reports = mcp_dock_lib_rs::rmcp::install_detected(&server, ["mcp"])?;

// Expose read-only installer tools inside your MCP server
let installer = mcp_dock_lib_rs::rmcp::McpInstallerServer::from_handler(&server, ["mcp"])?;

// Probe a registered stdio server live
let outcome = mcp_dock_lib_rs::rmcp::probe_entry(&entry, Duration::from_secs(5)).await?;
println!("{} {} ({} tools)", outcome.server_name, outcome.server_version, outcome.tools.len());
```

### `rust-mcp-sdk` and interactive TUI

```rust
// features = ["rust-mcp-sdk"]
let reports = mcp_dock_lib_rs::rust_mcp_sdk::install_detected(&server_details, ["mcp"])?;

// features = ["tui"]
let target = mcp_dock_lib_rs::ServerTarget::local_binary("/path/to/my-mcp", ["mcp"]);
let outcome = mcp_dock_lib_rs::tui::run_installer_tui("my-mcp", target)?;
```

See the [Getting Started guide](https://github.com/MustCodeAl/mcp-dock-lib-rs/blob/main/docs/getting-started.md) for `rmcp-router`, `openapi`, `usage-rmcp`, and companion bundle examples.

## Supported targets

| Category | Targets |
| --- | --- |
| **IDEs** | Android Studio, Cursor, Google Antigravity, JetBrains (Junie / AI Assistant), Trae, Trae CN, Visual Studio, VS Code, VS Code Insiders, Windsurf |
| **Editors and extensions** | Augment Code, Cline, Kilo, MCPHub (Neovim), Roo Code, Zed |
| **CLIs** | Amazon Q Developer, Amp, Atlassian Rovo Dev, Charmbracelet Crush, Claude Code, Codex, Copilot CLI, Droid, Gemini CLI, Goose, Grok, Hermes, Kimi, Kiro, Mistral Vibe, OMP, OpenClaw, OpenCode, oterm, Pi, Plank, Qwen Code |
| **Desktop and terminals** | 5ire, AnythingLLM Desktop, Chatbox, Claude Desktop, Jan, LM Studio, Raycast, Warp |
| **Containers and OS** | Docker MCP Toolkit, Windows `odr.exe`, macOS `launchd` and Xcode `xcrun mcpbridge`, Linux `systemd --user` |
| **Web and bridges** | 18 web/workflow/SDK clients (Claude.ai, ChatGPT, Open WebUI, LibreChat, n8n, Dify, Vercel AI SDK, Cloudflare Agents, and more) plus 19 bridges (iTerm2, Zellij, Tabby, Windows Terminal, tmux, Continue.dev, Xcode, Emacs, Cherry Studio, Msty, Ghidra, IDA, Binary Ninja, Radare2, iaito, Rizin, Cutter, JADX, Frida) |

Full path tables and format details live in [docs/clients.md](https://github.com/MustCodeAl/mcp-dock-lib-rs/blob/main/docs/clients.md) and [docs/os-and-bridges.md](https://github.com/MustCodeAl/mcp-dock-lib-rs/blob/main/docs/os-and-bridges.md).

## Safety defaults

- Atomic file writes (`fsync` + rename) with `.bak-mcp-install` backups beside every modified config, created with mode `0o600` on Unix.
- JSONC files with comments are never stripped silently; `mcp-dock-lib-rs` refuses to rewrite them and returns a copy-paste snippet instead.
- TOML and YAML edits preserve existing comments, key order, and unrelated sections.
- No `unsafe` code (`unsafe_code = "forbid"`), and `unwrap`/`expect`/`panic` are denied in library code.
- All path resolution goes through `Env`, so tests run hermetically against `Env::rooted(temp_dir, os)` without touching real user configs.
- `McpInstallerServer` defaults to `MutationPolicy::ReadOnly`.

## Guides

- [Documentation index](https://github.com/MustCodeAl/mcp-dock-lib-rs/blob/main/docs/README.md)
- [Getting started and feature flags](https://github.com/MustCodeAl/mcp-dock-lib-rs/blob/main/docs/getting-started.md)
- [Supported clients, custom paths, Docker, and web clients](https://github.com/MustCodeAl/mcp-dock-lib-rs/blob/main/docs/clients.md)
- [Verification, secrets, auditing, errors, and tool integrity](https://github.com/MustCodeAl/mcp-dock-lib-rs/blob/main/docs/audit-errors-and-security.md)
- [OS integrations and terminal / reverse-engineering bridges](https://github.com/MustCodeAl/mcp-dock-lib-rs/blob/main/docs/os-and-bridges.md)
- [Harnesses, plugin bundles, companions, and cross-agent hub](https://github.com/MustCodeAl/mcp-dock-lib-rs/blob/main/docs/harnesses-and-coop.md)
- [API documentation on docs.rs](https://docs.rs/mcp-dock-lib-rs)

## License

MIT. See [LICENSE](https://github.com/MustCodeAl/mcp-dock-lib-rs/blob/main/LICENSE).
