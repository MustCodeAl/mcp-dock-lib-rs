# mcp-dock

Dock, inspect, preview, and probe stdio MCP servers across 33 AI clients (IDEs, JetBrains, Neovim, editors, extensions, CLIs, desktop apps) plus Docker MCP Toolkit, with a few lines of Rust. Think `npx skills`, built as a reusable Rust library with `rmcp`, `rust-mcp-sdk`, and `usage-rs` integrations.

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

## Supported clients (33 + Docker MCP Toolkit)

- **IDEs**: Antigravity, Cursor, JetBrains (Junie / AI Assistant via `~/.junie/mcp/mcp.json` and `.junie/mcp/mcp.json`), Trae, VS Code, VS Code Insiders, Windsurf (Devin, with legacy `~/.codeium/windsurf` fallback).
- **Neovim**: MCPHub (`~/.config/mcphub/servers.json` and `.mcphub/servers.json`).
- **Text editors**: Zed.
- **IDE extensions**: Augment Code, Cline, Kilo, Roo Code.
- **CLIs**: Amp (`amp.mcpServers`), Claude Code (`claude mcp` CLI), Codex (`codex mcp` CLI with comment-preserving `config.toml` fallback), Copilot CLI, Droid, Gemini CLI, Grok, Hermes (comment-preserving YAML), Kimi, Kiro, OMP, OpenClaw, OpenCode, Pi, Plank, Qwen Code, Mistral Vibe.
- **Desktop apps & launchers**: Claude Desktop, Raycast (macOS and Windows), Warp.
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
