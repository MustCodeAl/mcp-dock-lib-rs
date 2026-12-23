# mcp-dock

All-in-one MCP installation library for Rust. Add `mcp-dock` once to your MCP server and it handles detection, installation, protocol choice, port config, backups/restore, upgrades, doctor diagnostics, repair, and an optional interactive TUI across 35 AI clients (IDEs, JetBrains, Neovim, editors, extensions, CLIs, desktop apps) plus Docker MCP Toolkit. Users never have to ask you to add support for their specific client.

## Quick start (1 line with `rmcp`)

Add `mcp-dock` from GitHub with the `rmcp` feature enabled:

```toml
[dependencies]
mcp-dock = { git = "https://github.com/MustCodeAl/mcp-dock", features = ["rmcp"] }
```

Install your `rmcp::ServerHandler` into every detected AI client on the user's machine:

```rust
// Detects installed clients, preserves Homebrew symlinks, backs up configs atomically.
let reports = mcp_dock::rmcp::install_detected(&server, ["mcp"])?;
```

Need scope, env vars, force-overwrite, dry-run, or specific clients?

```rust
let reports = mcp_dock::rmcp::for_handler(&server)
    .args(["mcp"])
    .env("MY_TOOL_MODE", "fast")
    .scope(mcp_dock::Scope::User)
    .dry_run(true)
    .install_detected()?;
```

Without `rmcp`:

```rust
let reports = mcp_dock::dock("my-tool", ["mcp"]).install_detected()?;
let detected = mcp_dock::detected_clients()?;
```

## Quick start (1 line with `rust-mcp-sdk`)

Add `mcp-dock` with the `rust-mcp-sdk` feature enabled (`rust-mcp-sdk` `2.x`):

```toml
[dependencies]
mcp-dock = { git = "https://github.com/MustCodeAl/mcp-dock", features = ["rust-mcp-sdk"] }
```

```rust
let reports = mcp_dock::rust_mcp_sdk::install_detected(&server_details, ["mcp"])?;
// Or from a running McpServer runtime:
let reports = mcp_dock::rust_mcp_sdk::install_server_detected(server.as_ref(), ["mcp"])?;
```

## Expose installer tools inside an `rmcp` server

`McpInstallerServer` implements `rmcp::ServerHandler` and exposes:

- `mcp_install_clients` (read-only): list all 28 clients, detection status, config format, and paths.
- `mcp_install_status` (read-only): report whether entries are `registered`, `drifted`, or `not-registered`.
- `mcp_install_snippet` (read-only): render copy-paste JSON, TOML, YAML, or CLI snippets.
- `mcp_install_preview` (read-only): dry-run plan showing exact files, commands, and warnings.
- `mcp_install_apply` (opt-in via `MutationPolicy::AllowMutations`): install entries.
- `mcp_install_remove` (opt-in via `MutationPolicy::AllowMutations`): remove entries.

```rust
let installer = mcp_dock::rmcp::McpInstallerServer::from_handler(&server, ["mcp"])?;
```

## Live stdio probing (`rmcp-client` feature)

Enable `features = ["rmcp-client"]` to spawn any registered `Entry` or `LaunchSpec` via `rmcp::transport::TokioChildProcess`, complete the MCP `initialize` handshake, and list advertised tools:

```rust
let outcome = mcp_dock::rmcp::probe_entry(&entry, std::time::Duration::from_secs(5)).await?;
println!("{} {} ({} tools)", outcome.server_name, outcome.server_version, outcome.tools.len());
```

## Automatic `usage-rs` -> `rmcp` wrapper (`usage-rmcp` feature)

Skip hand-writing MCP tool schemas for any `usage-rs` CLI. `UsageMcpServer` reads `MyCli::to_kdl()`, synthesizes JSON Schemas from flags/choices/args, maps `effect = read|write|destructive` directly to `ToolAnnotations`, and dispatches tool calls to your binary without a shell:

```toml
[dependencies]
mcp-dock = { git = "https://github.com/MustCodeAl/mcp-dock", features = ["usage-rmcp"] }
```

```rust
let server = mcp_dock::usage_rmcp::UsageMcpServer::from_kdl(&MyCli::to_kdl(), "/path/to/my-cli")?;
let reports = mcp_dock::rmcp::install_detected(&server, ["mcp"])?;
```

## Compose with `rmcp-router` (`rmcp-router` feature)

Nest all `mcp_install_*` tools inside any hierarchical `rmcp-router` server:

```rust
let server = rmcp_router::McpRouter::new()
    .merge(mcp_dock::rmcp_router::installer_router("dock", config))
    .try_into_server()?;
```

## Docker MCP Toolkit / Gateway

For containerized servers (`~/.docker/mcp/servers/<name>.yaml` and `docker mcp catalog add`):

```rust
let spec = mcp_dock::docker::DockerServerSpec::new("my-tool", "ghcr.io/org/my-tool:1.0.0")
    .args(["mcp"])
    .env("LOG_LEVEL", "info");
let report = mcp_dock::docker::install_docker_server(&env, "local", &spec, false)?;
```

## Doctor, install methods, protocols, and TUI

Choose **how** to install (`InstallMethod::{Auto, Cli, File, Snippet, Upgrade}`), **what kind** of server (`ServerKind::{LocalBinary, PackageRunner, RemoteUrl, Container}`), **which protocol** (`Protocol::{Stdio, StreamableHttp, Sse, Docker}`), and explicit **port** or **backup/restore** policies:

```rust
let target = mcp_dock::ServerTarget::streamable_http_port("127.0.0.1", 8931, "/mcp")
    .with_port(9000)
    .with_header("Authorization", "Bearer $TOKEN");
let report = mcp_dock::install_target(
    &env,
    mcp_dock::Client::Cursor,
    "my-tool",
    &target,
    mcp_dock::InstallOptions {
        scope: mcp_dock::Scope::User,
        method: mcp_dock::InstallMethod::File,
        ..Default::default()
    },
)?;

// Roll back or snapshot configs explicitly:
let bak = mcp_dock::backup_config(&cfg_path, mcp_dock::BackupPolicy::Timestamped)?;
mcp_dock::restore_backup(&cfg_path)?;
```

Diagnose and repair broken, missing-binary, stale Homebrew Cellar, or drifted configs:

```rust
let diag = mcp_dock::diagnose(&env, &mcp_dock::Client::ALL, mcp_dock::Scope::User, &entries);
let fixed = mcp_dock::doctor_fix(&env, &mcp_dock::Client::ALL, mcp_dock::Scope::User, &entries, false);
```

Drop-in interactive installer TUI (`features = ["tui"]`):

```rust
let target = mcp_dock::ServerTarget::local_binary("/path/to/my-mcp", ["mcp"]);
let outcome = mcp_dock::tui::run_installer_tui("my-mcp", target)?;
```

## Diagnostics, logging, and companion instruction/rule/agent files

Collect a full read-only JSON/Markdown diagnostic bundle (`OS`, arch, detected clients, config symlinks, backups, CLI probes, and doctor findings):

```rust
let bundle = mcp_dock::collect_diagnostics(&env, &mcp_dock::Client::ALL, mcp_dock::Scope::User, &entries);
println!("{}", bundle.to_markdown());
```

Record structured audit logs (zero stdout/stderr noise) via `TracingSink`, `MemorySink`, or `JsonlFileSink`:

```rust
let log = mcp_dock::JsonlFileSink::new("/path/to/mcp-dock.jsonl");
```

Generate inline or import existing instruction, rule, agent, and skill files alongside your MCP installation (shared `AGENTS.md` / `CLAUDE.md` files use `<!-- mcp-dock:<name>:begin/end -->` markers so user content is preserved):

```rust
let assets = [
    mcp_dock::CompanionAsset::from_inline(mcp_dock::CompanionKind::Instruction, "my-tool", "Use `my-tool` MCP."),
    mcp_dock::CompanionAsset::from_file(mcp_dock::CompanionKind::Rule, "my-tool", std::path::Path::new("rules/my-tool.mdc"))?,
];
mcp_dock::install_companions(&env, &detected, mcp_dock::Scope::Project, &assets, false)?;
```

Generate installable deep plugin bundles (`.antigravity-plugin`, `.claude-plugin`, `.cursor-plugin`, `.codex-plugin` + MCP config + rules/skills/agents) over `stdio`, `streamable-http`, `sse`, `websocket`, or `docker`:

```rust
let spec = mcp_dock::PluginBundleSpec {
    name: "my-tool".into(),
    version: "1.0.0".into(),
    description: "My MCP plugin".into(),
    author: Some("Acme".into()),
    server: mcp_dock::ServerTarget::websocket_port("127.0.0.1", 8931, "/ws"),
    companions: assets.to_vec(),
};
mcp_dock::generate_plugin_bundle(std::path::Path::new("./dist/plugin"), &spec, mcp_dock::PluginTarget::All, false)?;
```

## Supported clients (35 + Docker MCP Toolkit)

- **IDEs**: Antigravity, Cursor, JetBrains (Junie / AI Assistant via `~/.junie/mcp/mcp.json` and `.junie/mcp/mcp.json`), Trae, VS Code, VS Code Insiders, Windsurf (Devin, with legacy `~/.codeium/windsurf` fallback).
- **Neovim**: MCPHub (`~/.config/mcphub/servers.json` and `.mcphub/servers.json`).
- **Text editors**: Zed.
- **IDE extensions**: Augment Code, Cline, Kilo, Roo Code.
- **CLIs**: Amp (`amp.mcpServers`), Claude Code (`claude mcp` CLI), Codex (`codex mcp` CLI with comment-preserving `config.toml` fallback), Copilot CLI, Droid, Gemini CLI, Grok, Hermes (comment-preserving YAML), Kimi, Kiro, OMP, OpenClaw, OpenCode, Pi, Plank, Qwen Code, Mistral Vibe.
- **Desktop apps & launchers**: Claude Desktop, Jan, LM Studio, Raycast (macOS and Windows), Warp.
- **Containers**: Docker MCP Toolkit / Gateway (`mcp_dock::docker`).

## Safety guarantees

- Atomic writes with `.bak-mcp-install` backup copies beside each changed config.
- JSON files containing comments (JSONC) are never silently stripped; `mcp-dock` refuses to rewrite them and returns a ready-to-paste snippet.
- TOML and YAML editors preserve comments, ordering, and unrelated sections.
- No `unsafe` code (`#![forbid(unsafe_code)]` via `[lints.rust]`).
- Every filesystem lookup derives from `Env`, so tests run hermetically against `Env::rooted(temp_dir, os)`.
- `MutationPolicy::ReadOnly` is the default on `McpInstallerServer`.

## License

MIT
