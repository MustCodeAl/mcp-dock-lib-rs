# mcp-dock-lib-rs

[![crates.io](https://img.shields.io/crates/v/mcp-dock-lib-rs.svg)](https://crates.io/crates/mcp-dock-lib-rs)
[![docs.rs](https://docs.rs/mcp-dock-lib-rs/badge.svg)](https://docs.rs/mcp-dock-lib-rs)
[![Rust 2024](https://img.shields.io/badge/rust-2024%20stable-lightgray.svg)](https://github.com/MustCodeAl/mcp-dock-lib-rs)
[![MIT License](https://img.shields.io/badge/license-MIT-blue.svg)](https://github.com/MustCodeAl/mcp-dock-lib-rs/blob/main/LICENSE)

Let your Rust MCP server (built with `rmcp`, `rust-mcp-sdk`, or any standalone binary) install, verify, sync, audit, and repair itself across 46 AI clients with one call.

Every AI editor and CLI stores MCP servers differently: different JSON root keys, TOML tables, YAML blocks, OS paths, or native `mcp add` subcommands. Instead of asking users to hand-edit config files for Cursor, Claude Code, VS Code, Codex, Antigravity, Windsurf, or Zed, call `mcp-dock-lib-rs` from your binary.

## Quick start

Add the crate to `Cargo.toml` (core has no async runtime dependency and targets latest stable Rust, edition `2024`):

```toml
[dependencies]
mcp-dock-lib-rs = "0.5"
```

Install your binary into every detected client and verify each written config:

```rust
use mcp_dock_lib_rs::prelude::*;

let (summary, checks) = dock("my-tool", ["mcp"]).install_and_verify()?;
assert!(summary.is_ok());
```

If you build your server with `rmcp` (`features = ["rmcp"]`) or `rust-mcp-sdk` (`features = ["rust-mcp-sdk"]`), pass your server metadata or handler through `Dock::from_server` or the adapter helpers:

```rust
use mcp_dock_lib_rs::prelude::*;

// Uniform Dockable trait across &str, ServerEntry, rmcp::model::ServerConfig,
// and rust_mcp_sdk::ServerDetails / dyn McpServer:
let summary = Dock::from_server(&server_details)
    .args(["mcp"])
    .clients(ClientSet::detected())
    .install()?;

// Or 1-line adapter helpers:
let reports = mcp_dock_lib_rs::rmcp::install_detected(&rmcp_handler, ["mcp"])?;
let reports = mcp_dock_lib_rs::rust_mcp_sdk::install_detected(&server_details, ["mcp"])?;
```

## Core workflows

### Fluent builder, `ClientSet`, and declarative macros

```rust
use mcp_dock_lib_rs::prelude::*;

// Target specific categories, exclude individual clients, and reference secrets via ${ENV_VAR}:
let preview = dock("my-tool", ["mcp"])
    .clients(ClientSet::editors().except([Client::Zed]))
    .env("MY_TOOL_MODE", "fast")
    .env_ref("MY_TOOL_API_KEY")
    .user_scope()
    .overwrite(OverwriteMode::Preserve)
    .preview()?;
println!("{}", preview.format_human());

// Zero-proc-macro declarative macros:
let summary = dock_install!("my-tool", args: ["mcp"], env: { "LOG_LEVEL" => "info" })?;
let entries = dock_servers![
    "my-tool" => ("/opt/bin/my-tool", ["mcp"]),
    "my-tool-dev" => ("/opt/bin/my-tool", ["mcp", "--dev"]),
];

// Add, update, or remove env vars on already-installed configs without replacing command/args:
let _merged = Dock::new("my-tool")
    .env("EXTRA_FLAG", "1")
    .env_ref("NEW_TOKEN")
    .only([Client::Cursor, Client::Codex])
    .add_env_to_installed()?;
let _trimmed = Dock::new("my-tool")
    .only([Client::Cursor])
    .remove_env_from_installed(["EXTRA_FLAG"])?;
```

### Audit installed clients with zero setup

Scan every user and project config for missing binaries, broken symlinks, syntax errors (`file:line:col`), wrong JSON root keys, hardcoded secrets, retired services, and cross-client drift:

```rust
use mcp_dock_lib_rs::prelude::*;

let audit = dock_audit!()?;
println!("{}", audit.format_human());
```

To diagnose or repair entries against a builder's expected configuration, call `builder.diagnose()?` or `builder.repair()?`.

### Sync across clients and roll back safely

```rust
use mcp_dock_lib_rs::prelude::*;
use mcp_dock_lib_rs::{rollback_to_snapshot, save_history_snapshot, sync_clients};

let env = Env::detect()?;

if let Some(snap) = save_history_snapshot(&env, Client::Cursor, Scope::User, "before-sync")? {
    let _synced = sync_clients(
        &env,
        Client::ClaudeCode,
        &[Client::Cursor, Client::Antigravity],
        Scope::User,
        OverwriteMode::Preserve,
        DryRunMode::Apply,
    )?;
    // Restore the exact previous config file at any time:
    rollback_to_snapshot(&env, Client::Cursor, Scope::User, &snap.id)?;
}
```

### Remote HTTP servers and Agent Skills

```rust
use mcp_dock_lib_rs::prelude::*;
use mcp_dock_lib_rs::install_agent_skill;

let summary = Dock::new("my-tool")
    .remote_http("https://mcp.example.com/mcp")
    .header("Authorization", "Bearer ${MY_TOOL_TOKEN}")
    .only([Client::Cursor, Client::Antigravity])
    .install()?;
assert!(summary.is_ok());

// Writes ~/.agents/skills/my-tool/SKILL.md and mirrors to selected clients:
let env = Env::detect()?;
install_agent_skill(
    &env,
    Scope::User,
    "my-tool",
    "# My Tool\nUse my-tool MCP.\n",
    &[Client::Antigravity, Client::Cursor],
    DryRunMode::Apply,
)?;
```

## Optional features

Every framework adapter and UI component is opt-in so your binary only compiles what it uses:

| Feature | Purpose |
| --- | --- |
| `rmcp` | `Dockable` impls, one-line `rmcp::ServerHandler` installer, and embeddable `McpInstallerServer` (`MutationPolicy::ReadOnly` default) |
| `rmcp-client` | Live stdio probing and inspection (`initialize`, `tools/list`, `resources/list`, `prompts/list`) via `TokioChildProcess` |
| `rmcp-router` | Composable router adapter (`installer_router`) for `rmcp-router` |
| `openapi` | Wrap an OpenAPI 3.x spec as an `rmcp` server via `rmcp-openapi` and install it |
| `rust-mcp-sdk` | `Dockable` impls and one-line install for `rust-mcp-sdk` (`2.x`) `ServerDetails` and running servers |
| `tui` | Drop-in `ratatui` + `crossterm` interactive installer TUI (plus headless `TuiState`) |

`mcp-dock-lib-rs` focuses strictly on installing, verifying, auditing, repairing, and syncing MCP client configurations. To generate an MCP server from a `usage-rs` CLI specification, use the standalone companion crate [`usage-mcp-bridge`](https://github.com/MustCodeAl/usage-mcp-bridge) and dock the resulting server with `mcp-dock-lib-rs`.

Example with `rmcp` + `rmcp-client` probing:

```toml
[dependencies]
mcp-dock-lib-rs = { version = "0.5", features = ["rmcp", "rmcp-client"] }
```

```rust
use std::time::Duration;

let installer = mcp_dock_lib_rs::rmcp::McpInstallerServer::from_handler(&server, ["mcp"])?;
let outcome = mcp_dock_lib_rs::rmcp::probe_entry(&entry, Duration::from_secs(5)).await?;
println!("{} {} ({} tools)", outcome.server_name, outcome.server_version, outcome.tools.len());
```

## Architecture & supported ecosystem

Modules follow a strict five-layer hierarchy (`storage` -> `core` -> `health` -> `ecosystem` -> `dock` / `adapters`), with daily-driver items re-exported in `mcp_dock_lib_rs::prelude`.

| Surface | Coverage |
| --- | --- |
| **Native AI clients** | 46 editors, CLIs, terminals, and desktop apps across macOS, Linux, and Windows |
| **Agent Skills** | Unified `.agents/skills/` standard plus client mirroring |
| **Containers and OS** | Docker MCP Toolkit, Windows `odr.exe`, macOS `launchd` and Xcode `xcrun mcpbridge`, Linux `systemd --user` |
| **Web and workflows** | 18 remote platforms and SDKs (Claude.ai, ChatGPT, Open WebUI, LibreChat, n8n, Dify, Vercel AI SDK, Cloudflare Agents, and more) |
| **External bridges** | 19 terminal, IDE, and reverse-engineering bridges (iTerm2, Zellij, Tabby, tmux, Emacs, Ghidra, IDA, Binary Ninja, Radare2, Frida, and more) |

<details>
<summary>View all 46 native clients</summary>

- **IDEs (10):** Android Studio, Cursor, Google Antigravity, JetBrains (Junie / AI Assistant), Trae, Trae CN, Visual Studio, VS Code, VS Code Insiders, Windsurf
- **Editors and extensions (6):** Augment Code, Cline, Kilo, MCPHub (Neovim), Roo Code, Zed
- **CLIs (22):** Amazon Q Developer, Amp, Atlassian Rovo Dev, Charmbracelet Crush, Claude Code, Codex, Copilot CLI, Droid, Gemini CLI, Goose, Grok, Hermes, Kimi, Kiro, Mistral Vibe, OMP, OpenClaw, OpenCode, oterm, Pi, Plank, Qwen Code
- **Desktop apps and terminals (8):** 5ire, AnythingLLM Desktop, Chatbox, Claude Desktop, Jan, LM Studio, Raycast, Warp

</details>

## Safety guarantees

- Existing configs are backed up to `.bak-mcp-install` before replacement; new files are fsynced, renamed atomically, and created with Unix mode `0o600`.
- JSONC files with comments are never stripped; `mcp-dock-lib-rs` refuses to rewrite them and returns a ready-to-paste snippet instead, while TOML and YAML editors keep existing comments and ordering.
- Credentials stay in OS keychains or `${ENV_VAR}` references (`SecretRef`), project-scoped writes and syncs reject hardcoded plaintext secrets, and error excerpts redact secret values.
- Homebrew and dotfile-manager symlinks are kept intact instead of resolving to versioned Cellar paths.
- Library code forbids `unsafe` (`unsafe_code = "forbid"`), denies `unwrap`/`expect`/`panic`, defaults `McpInstallerServer` to `MutationPolicy::ReadOnly`, and runs all tests hermetically against `Env::rooted(temp_dir, os)`.

## Documentation

- [API reference on docs.rs](https://docs.rs/mcp-dock-lib-rs)
- [Documentation index](https://github.com/MustCodeAl/mcp-dock-lib-rs/blob/main/docs/README.md)
- [Getting started and feature adapters](https://github.com/MustCodeAl/mcp-dock-lib-rs/blob/main/docs/getting-started.md)
- [Supported clients, paths, Docker, and web setups](https://github.com/MustCodeAl/mcp-dock-lib-rs/blob/main/docs/clients.md)
- [Verification, secrets, auditing, errors, and integrity](https://github.com/MustCodeAl/mcp-dock-lib-rs/blob/main/docs/audit-errors-and-security.md)
- [OS integrations and external bridges](https://github.com/MustCodeAl/mcp-dock-lib-rs/blob/main/docs/os-and-bridges.md)
- [Harnesses, plugin bundles, companions, and cross-agent hub](https://github.com/MustCodeAl/mcp-dock-lib-rs/blob/main/docs/harnesses-and-coop.md)

## License

MIT. See [LICENSE](https://github.com/MustCodeAl/mcp-dock-lib-rs/blob/main/LICENSE).
