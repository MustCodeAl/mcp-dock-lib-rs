# mcp-dock-lib-rs

All-in-one MCP installation library for Rust (`mcp-dock-lib-rs`). Add `mcp-dock-lib-rs` once to your MCP server and it handles detection, installation, **post-install verification**, **multi-client sync**, **workspace global+project resolution**, **safe project-write secret guard**, **unified `.agents/skills/` Agent Skills Standard**, **versioned history & multi-step rollback**, **cross-platform path lookup & custom install paths**, **OS keychain / `${ENV_VAR}` secret management**, protocol choice, port config, upgrades, **automatic problematic-install & retired-service auditing**, compiler-style secret-redacted errors, full **MCP Inspector** (`tools`/`resources`/`prompts`), tool integrity fingerprinting, prompt token budget estimates, reusable **MCP harnesses**, a **cross-agent collaboration hub** (`mcp_dock_hub.py`), OS integrations, and an optional interactive TUI across **46 AI clients** (including **Google Antigravity**, **Trae / Trae CN**, **Warp**, **Charmbracelet Crush**, **oterm**, **Atlassian Rovo Dev**), **Docker MCP Toolkit**, **18 online web/workflow/SDK clients**, and **19 external/terminal/decompiler bridges** (`iTerm2`, `Zellij`, `Tabby`, `Windows Terminal`, `tmux/termcp`, `Continue.dev`, `Xcode`, `Emacs`, `Cherry Studio`, `Msty`, `Ghidra`, `IDA Pro`, `Binary Ninja`, `Radare2`, `iaito`, `Rizin`, `Cutter`, `JADX`, `Frida`). Users never have to ask you to add support for their specific client.

## Documentation

- [docs/README.md](docs/README.md) — full documentation index (Context7-ready via `context7.json` and `llms.txt`)
- [docs/getting-started.md](docs/getting-started.md) — feature flags, 1-line install, macros, `rmcp`, `rmcp-router`, `rmcp-openapi`, `rust-mcp-sdk`, `usage-rmcp`, and `tui`
- [docs/clients.md](docs/clients.md) — all 46 native clients (incl. Google Antigravity, Trae/Trae CN, Warp, Crush, oterm, Rovo Dev), path lookup & custom paths, 18 web clients, and Docker
- [docs/audit-errors-and-security.md](docs/audit-errors-and-security.md) — post-install verification, OS keychain secrets, zero-config audit, `ErrorReport`, security, integrity, and token budgets
- [docs/os-and-bridges.md](docs/os-and-bridges.md) — Windows `odr.exe`, macOS `launchd`/Xcode, Linux `systemd --user`, and 19 external/terminal/RE bridges
- [docs/harnesses-and-coop.md](docs/harnesses-and-coop.md) — harnesses, plugin bundles, companions, and `mcp_dock_hub.py`

## Quick start (1 line with `rmcp`)

Add `mcp-dock-lib-rs` from crates.io with the `rmcp` feature enabled:

```toml
[dependencies]
mcp-dock-lib-rs = { version = "0.4", features = ["rmcp"] }
```

Install your `rmcp::ServerHandler` into every detected AI client on the user's machine:

```rust
// Detects installed clients, preserves Homebrew symlinks, backs up configs atomically.
let reports = mcp_dock_lib_rs::rmcp::install_detected(&server, ["mcp"])?;
```

Need scope, env vars, force-overwrite, dry-run, or specific clients?

```rust
let reports = mcp_dock_lib_rs::rmcp::for_handler(&server)
    .args(["mcp"])
    .env("MY_TOOL_MODE", "fast")
    .scope(mcp_dock_lib_rs::Scope::User)
    .dry_run(true)
    .install_detected()?;
```

Without `rmcp`:

```rust
let (reports, verified) = mcp_dock_lib_rs::dock("my-tool", ["mcp"]).install_and_verify_detected()?;
let detected = mcp_dock_lib_rs::detected_clients()?;
```

## Quick start (1 line with `rust-mcp-sdk`)

Add `mcp-dock-lib-rs` with the `rust-mcp-sdk` feature enabled (`rust-mcp-sdk` `2.x`):

```toml
[dependencies]
mcp-dock-lib-rs = { version = "0.4", features = ["rust-mcp-sdk"] }
```

```rust
let reports = mcp_dock_lib_rs::rust_mcp_sdk::install_detected(&server_details, ["mcp"])?;
// Or from a running McpServer runtime:
let reports = mcp_dock_lib_rs::rust_mcp_sdk::install_server_detected(server.as_ref(), ["mcp"])?;
```

## Expose installer tools inside an `rmcp` server

`McpInstallerServer` implements `rmcp::ServerHandler` and exposes:

- `mcp_install_clients` (read-only): list all 46 clients, detection status, config format, and paths.
- `mcp_install_status` (read-only): report whether entries are `registered`, `drifted`, or `not-registered`.
- `mcp_install_snippet` (read-only): render copy-paste JSON, TOML, YAML, or CLI snippets.
- `mcp_install_preview` (read-only): dry-run plan showing exact files, commands, and warnings.
- `mcp_install_apply` (opt-in via `MutationPolicy::AllowMutations`): install entries.
- `mcp_install_remove` (opt-in via `MutationPolicy::AllowMutations`): remove entries.

```rust
let installer = mcp_dock_lib_rs::rmcp::McpInstallerServer::from_handler(&server, ["mcp"])?;
```

## Live stdio probing (`rmcp-client` feature)

Enable `features = ["rmcp-client"]` to spawn any registered `Entry` or `LaunchSpec` via `rmcp::transport::TokioChildProcess`, complete the MCP `initialize` handshake, and list advertised tools:

```rust
let outcome = mcp_dock_lib_rs::rmcp::probe_entry(&entry, std::time::Duration::from_secs(5)).await?;
println!("{} {} ({} tools)", outcome.server_name, outcome.server_version, outcome.tools.len());
```

## Automatic `usage-rs` -> `rmcp` wrapper (`usage-rmcp` feature)

Skip hand-writing MCP tool schemas for any `usage-rs` CLI. `UsageMcpServer` reads `MyCli::to_kdl()`, synthesizes JSON Schemas from flags/choices/args, maps `effect = read|write|destructive` directly to `ToolAnnotations`, and dispatches tool calls to your binary without a shell:

```toml
[dependencies]
mcp-dock-lib-rs = { version = "0.4", features = ["usage-rmcp"] }
```

```rust
let server = mcp_dock_lib_rs::usage_rmcp::UsageMcpServer::from_kdl(&MyCli::to_kdl(), "/path/to/my-cli")?;
let reports = mcp_dock_lib_rs::rmcp::install_detected(&server, ["mcp"])?;
```

## Declarative macros & `rmcp-openapi` (`openapi` feature)

Use the built-in declarative macros (`dock_entry!`, `dock_install!`, `dock_audit!`, `dock_targets!`) for concise setup:

```rust
let reports = mcp_dock_lib_rs::dock_install!("my-tool", ["mcp"], { "LOG_LEVEL" => "info" })?;
let audit = mcp_dock_lib_rs::dock_audit!()?;
let entry = mcp_dock_lib_rs::dock_entry!("demo", "/usr/local/bin/demo-mcp", ["mcp"]);
let servers = mcp_dock_lib_rs::dock_targets![
    "demo" => mcp_dock_lib_rs::ServerTarget::local_binary("/usr/local/bin/demo-mcp", ["mcp"]),
];
```

Enable `features = ["openapi"]` to turn any OpenAPI 3.x spec into an `rmcp` MCP server via `rmcp-openapi` and install it across all detected clients in one call:

```rust
let reports = mcp_dock_lib_rs::openapi::install_openapi_detected(spec_json, "https://api.example.com", ["mcp"])?;
```

## Compose with `rmcp-router` (`rmcp-router` feature)

Nest all `mcp_install_*` tools inside any hierarchical `rmcp-router` server:

```rust
let server = rmcp_router::McpRouter::new()
    .merge(mcp_dock_lib_rs::rmcp_router::installer_router("dock", config))
    .try_into_server()?;
```

## Docker MCP Toolkit / Gateway

For containerized servers (`~/.docker/mcp/servers/<name>.yaml` and `docker mcp catalog add`):

```rust
let spec = mcp_dock_lib_rs::docker::DockerServerSpec::new("my-tool", "ghcr.io/org/my-tool:1.0.0")
    .args(["mcp"])
    .env("LOG_LEVEL", "info");
let report = mcp_dock_lib_rs::docker::install_docker_server(&env, "local", &spec, false)?;
```

## Doctor, install methods, protocols, and TUI

Choose **how** to install (`InstallMethod::{Auto, Cli, File, Snippet, Upgrade}`), **what kind** of server (`ServerKind::{LocalBinary, PackageRunner, RemoteUrl, Container}`), **which protocol** (`Protocol::{Stdio, StreamableHttp, Sse, Docker}`), and explicit **port** or **backup/restore** policies:

```rust
let target = mcp_dock_lib_rs::ServerTarget::streamable_http_port("127.0.0.1", 8931, "/mcp")
    .with_port(9000)
    .with_header("Authorization", "Bearer $TOKEN");
let report = mcp_dock_lib_rs::install_target(
    &env,
    mcp_dock_lib_rs::Client::Cursor,
    "my-tool",
    &target,
    mcp_dock_lib_rs::InstallOptions {
        scope: mcp_dock_lib_rs::Scope::User,
        method: mcp_dock_lib_rs::InstallMethod::File,
        ..Default::default()
    },
)?;

// Roll back or snapshot configs explicitly:
let bak = mcp_dock_lib_rs::backup_config(&cfg_path, mcp_dock_lib_rs::BackupPolicy::Timestamped)?;
mcp_dock_lib_rs::restore_backup(&cfg_path)?;
```

Diagnose and repair broken, missing-binary, stale Homebrew Cellar, or drifted configs:

```rust
let diag = mcp_dock_lib_rs::diagnose(&env, &mcp_dock_lib_rs::Client::ALL, mcp_dock_lib_rs::Scope::User, &entries);
let fixed = mcp_dock_lib_rs::doctor_fix(&env, &mcp_dock_lib_rs::Client::ALL, mcp_dock_lib_rs::Scope::User, &entries, false);
```

Drop-in interactive installer TUI (`features = ["tui"]`):

```rust
let target = mcp_dock_lib_rs::ServerTarget::local_binary("/path/to/my-mcp", ["mcp"]);
let outcome = mcp_dock_lib_rs::tui::run_installer_tui("my-mcp", target)?;
```

## Diagnostics, logging, and companion instruction/rule/agent files

Collect a full read-only JSON/Markdown diagnostic bundle (`OS`, arch, detected clients, config symlinks, backups, CLI probes, and doctor findings):

```rust
let bundle = mcp_dock_lib_rs::collect_diagnostics(&env, &mcp_dock_lib_rs::Client::ALL, mcp_dock_lib_rs::Scope::User, &entries);
println!("{}", bundle.to_markdown());
```

Record structured audit logs (zero stdout/stderr noise) via `TracingSink`, `MemorySink`, or `JsonlFileSink`:

```rust
let log = mcp_dock_lib_rs::JsonlFileSink::new("/path/to/mcp-dock.jsonl");
```

Generate inline or import existing instruction, rule, agent, and skill files alongside your MCP installation (shared `AGENTS.md` / `CLAUDE.md` files use `<!-- mcp-dock:<name>:begin/end -->` markers so user content is preserved):

```rust
let assets = [
    mcp_dock_lib_rs::CompanionAsset::from_inline(mcp_dock_lib_rs::CompanionKind::Instruction, "my-tool", "Use `my-tool` MCP."),
    mcp_dock_lib_rs::CompanionAsset::from_file(mcp_dock_lib_rs::CompanionKind::Rule, "my-tool", std::path::Path::new("rules/my-tool.mdc"))?,
];
mcp_dock_lib_rs::install_companions(&env, &detected, mcp_dock_lib_rs::Scope::Project, &assets, false)?;
```

Generate installable deep plugin bundles (`.antigravity-plugin`, `.claude-plugin`, `.cursor-plugin`, `.codex-plugin` + MCP config + rules/skills/agents) over `stdio`, `streamable-http`, `sse`, `websocket`, or `docker`:

```rust
let spec = mcp_dock_lib_rs::PluginBundleSpec {
    name: "my-tool".into(),
    version: "1.0.0".into(),
    description: "My MCP plugin".into(),
    author: Some("Acme".into()),
    server: mcp_dock_lib_rs::ServerTarget::websocket_port("127.0.0.1", 8931, "/ws"),
    companions: assets.to_vec(),
};
mcp_dock_lib_rs::generate_plugin_bundle(std::path::Path::new("./dist/plugin"), &spec, mcp_dock_lib_rs::PluginTarget::All, false)?;
```

## Supported clients (46 native + Docker + 18 web + 19 external bridges)

- **Google Antigravity** (first-class target: App, IDE, CLI, and IDE extensions): `~/.gemini/config/mcp_config.json` (user) and `.agents/mcp_config.json` (project), remote `serverUrl` formatting via `mcp_dock_lib_rs::antigravity_remote_setup(...)`, and native `.antigravity-plugin/plugin.json` bundles via `mcp_dock_lib_rs::plugin_gen`.
- **IDEs**: Android Studio (auto-discovers latest `Google/AndroidStudio*`), Google Antigravity, Cursor, JetBrains (Junie / AI Assistant via `~/.junie/mcp/mcp.json` and `.junie/mcp/mcp.json`), Trae, Visual Studio (`%USERPROFILE%\.mcp.json` / `.mcp.json`), VS Code, VS Code Insiders, Windsurf (Devin, with legacy `~/.codeium/windsurf` fallback).
- **Neovim**: MCPHub (`~/.config/mcphub/servers.json` and `.mcphub/servers.json`).
- **Text editors**: Zed.
- **IDE extensions**: Augment Code, Cline, Kilo, Roo Code.
- **CLIs**: Amazon Q Developer (`~/.aws/amazonq/mcp.json` / `.amazonq/mcp.json`), Amp (`amp.mcpServers`), Claude Code (`claude mcp` CLI), Codex (`codex mcp` CLI with comment-preserving `config.toml` fallback), Copilot CLI, Droid, Gemini CLI, Block Goose (comment-preserving YAML `extensions:`), Grok, Hermes (comment-preserving YAML `mcp_servers:`), Kimi, Kiro, OMP, OpenClaw, OpenCode, Pi, Plank, Qwen Code, Mistral Vibe.
- **Terminals**: Warp (`~/.warp/.mcp.json` and `.warp/.mcp.json`).
- **Desktop apps & launchers**: AnythingLLM Desktop, Chatbox, Claude Desktop, 5ire, Jan, LM Studio, Raycast (macOS and Windows).
- **Containers**: Docker MCP Toolkit (`mcp_dock_lib_rs::docker`).
- **OS native integrations (`mcp_dock_lib_rs::os_integrations`)**: Windows On-Device Agent Registry (`odr.exe` `manifest.json` + CLI commands), macOS `launchd` LaunchAgent `.plist` + Xcode 26+ `xcrun mcpbridge`, Linux hardened `systemd --user` service units.
- **Online web clients, workflows & cloud SDKs (`mcp_dock_lib_rs::web_clients`)**: Claude.ai, ChatGPT, Open WebUI, LibreChat, TypingMind, LobeChat, AnythingLLM (Docker/Web), Perplexity, Mistral Le Chat, Grok Web, Dust, n8n, Dify, Flowise, Langflow, Zapier MCP, Vercel AI SDK, Cloudflare Agents SDK.
- **External tools & decompiler / RE bridges (`mcp_dock_lib_rs::integrations`)**: iTerm2 (`iterm-mcp` / `iterm2-mcp-server` via iTerm2 Python API, since iTerm2 does not read a native `mcp.json`), Xcode (`xcrun mcpbridge`), Emacs (`mcp.el`), Cherry Studio (UI import/export), Msty (Toolbox UI), Ghidra (`GhidraMCP`), IDA Pro / Free (`ida-pro-mcp` / `HexRaysSA/ida-mcp`), Binary Ninja (`binaryninja-mcp`), Radare2 (`radare2-mcp` / `r2mcp`), iaito (`r2mcp` via r2pipe), Rizin (`rizin-mcp`), Cutter (`CutterMCP`), JADX (`jadx-ai-mcp`), Frida (`frida-mcp`).

## Automatic problem detection, rich errors, integrity & budgets

- **Zero-config audit (`mcp_dock_lib_rs::audit_all_clients`)**: scans all clients without needing an expected server list. Detects missing binaries, broken symlinks, malformed configs (with `line:col`), wrong JSON root keys (`mcpServers` in VS Code/Zed), duplicate user/project shadowing, legacy paths, hardcoded plaintext secrets (always redacted), cleartext remote URLs, overly permissive Unix modes, shell wrappers, `npx` missing `-y` or unpinned packages, stale Homebrew Cellar paths, and cross-client config skew.
- **Compiler-style errors (`err.render_pretty()` / `ErrorReport`)**: stable `MCPDOCK-E00X` code, `file:line:col`, secret-redacted source excerpt with caret pointer, plain-English `why`, ordered `fix` steps, and JSON output.
- **Tool integrity & token budgets (`mcp_dock_lib_rs::integrity`)**: FNV-1a schema/description/safety-hint snapshots (`destructiveHint` weakening triggers quarantine recommendations) and prompt token budget estimates (`> 4,000` tokens flags lazy-discovery recommendation).
- **MCP harness generator (`mcp_dock_lib_rs::generate_harness`)**: generates `mcp-dock.harness.toml`, `policy.json`, per-client configs (always including Antigravity by default), `eval-cases.json`, `verify.sh`, `os/` daemon units, and `bridges/` (`mcpo`/`supergateway`) snippets.
- **Cross-agent collaboration hub (`mcp_dock_lib_rs::install_coop_hub`)**: generates a zero-dependency local `mcp_dock_hub.py` stdio MCP server (owner-only `0o700`/`0o600` `.mcp-hub/`, zero network exposure) and installs it across CLIs, IDEs, terminals, and desktop apps so sub-agents and cross-agent clients share presence, messages, TTL path locks, atomic tasks, blackboard memory, and handoffs.
- **Containers**: Docker MCP Toolkit / Gateway (`mcp_dock_lib_rs::docker`).

## Web clients, local self-hosted, remote servers, and auth setups

Generate step-by-step web connector setups (plus OAuth 2.1 PKCE metadata JSON and secret-free `.env.example` files with `${ENV_VAR}` placeholders):

```rust
let auth = mcp_dock_lib_rs::AuthKind::OAuth2Pkce {
    issuer_url: "https://auth.example.com".into(),
    authorization_url: "https://auth.example.com/authorize".into(),
    token_url: "https://auth.example.com/token".into(),
    client_id: "my-public-client".into(),
    scopes: vec!["mcp:read".into()],
    redirect_uri: Some("https://claude.ai/api/mcp/auth_callback".into()),
};
let setup = mcp_dock_lib_rs::generate_web_client_setup(
    mcp_dock_lib_rs::WebClient::LibreChat,
    "my-tool",
    "https://mcp.example.com/mcp",
    &auth,
);
let bundle = mcp_dock_lib_rs::generate_auth_setup("https://mcp.example.com/mcp", &auth);
```

## Safety guarantees

- Atomic writes with `.bak-mcp-install` backup copies beside each changed config.
- JSON files containing comments (JSONC) are never silently stripped; `mcp-dock-lib-rs` refuses to rewrite them and returns a ready-to-paste snippet.
- TOML and YAML editors preserve comments, ordering, and unrelated sections.
- No `unsafe` code (`#![forbid(unsafe_code)]` via `[lints.rust]`).
- Every filesystem lookup derives from `Env`, so tests run hermetically against `Env::rooted(temp_dir, os)`.
- `MutationPolicy::ReadOnly` is the default on `McpInstallerServer`.

## License

MIT
