# Getting Started

`mcp-dock-lib-rs` targets Rust edition `2024` (MSRV `1.100`) and is available on [crates.io](https://crates.io/crates/mcp-dock-lib-rs) and GitHub (`MustCodeAl/mcp-dock-lib-rs`).

## Installation

```toml
[dependencies]
mcp-dock-lib-rs = "0.4"
```

### Optional feature flags

| Feature | Adds | Key types / functions |
| --- | --- | --- |
| `default` | Core installer, 46 clients, 18 web clients, OS/RE integrations (19 bridges), auto-audit, harnesses, cross-agent hub, macros | `dock`, `detected_clients`, `audit_detected`, `Client`, `ServerTarget`, `generate_harness`, `install_coop_hub` |
| `rmcp` | Official `rmcp` (`3.x`) server helper and embeddable `McpInstallerServer` (`MutationPolicy::ReadOnly` default) | `mcp_dock_lib_rs::rmcp::{install_detected, for_handler, McpInstallerServer, MutationPolicy}` |
| `rmcp-client` | Live stdio probing via `TokioChildProcess` (`initialize` + `tools/list`) | `mcp_dock_lib_rs::rmcp::{probe_entry, probe_spec, ProbeOutcome}` |
| `rmcp-router` | Composable router adapter for `rmcp-router` (`0.13+`) | `mcp_dock_lib_rs::rmcp_router::installer_router` |
| `openapi` | OpenAPI 3.x to `rmcp` MCP server wrapper via `rmcp-openapi` (`0.32+`) | `mcp_dock_lib_rs::openapi::{server_from_value, server_from_file, install_openapi_detected}` |
| `rust-mcp-sdk` | `rust-mcp-sdk` (`2.x`) integration | `mcp_dock_lib_rs::rust_mcp_sdk::{install_detected, install_server_detected, for_server_details, for_server}` |
| `usage-rmcp` | Automatic `usage-rs` KDL CLI spec to `rmcp` tool wrapper | `mcp_dock_lib_rs::usage_rmcp::UsageMcpServer` |
| `tui` | Drop-in `ratatui` + `crossterm` interactive installer TUI (and headless `TuiState`) | `mcp_dock_lib_rs::tui::{run_installer_tui, TuiState, TuiOutcome}` |

## 1-line install (core)

```rust
let reports = mcp_dock_lib_rs::dock("my-tool", ["mcp"]).install_detected()?;
let detected = mcp_dock_lib_rs::detected_clients()?;
```

With explicit scope, env vars, dry-run, or force overwrite:

```rust
let reports = mcp_dock_lib_rs::dock("my-tool", ["mcp"])
    .env("LOG_LEVEL", "info")
    .scope(mcp_dock_lib_rs::Scope::User)
    .force(mcp_dock_lib_rs::OverwriteMode::Overwrite)
    .dry_run()
    .install_detected()?;
```

## Declarative macros

Zero proc-macro compile overhead:

```rust
use mcp_dock_lib_rs::{dock_audit, dock_entry, dock_install, dock_targets, ServerTarget};

let reports = dock_install!("my-tool", ["mcp"], { "LOG_LEVEL" => "info" })?;
let audit = dock_audit!()?;
let entry = dock_entry!("demo", "/usr/local/bin/demo-mcp", ["mcp"]);
let servers = dock_targets![
    "demo" => ServerTarget::local_binary("/usr/local/bin/demo-mcp", ["mcp"]),
    "remote" => ServerTarget::streamable_http("https://mcp.example.com/mcp"),
];
```

## `rmcp` integration

```rust
let reports = mcp_dock_lib_rs::rmcp::install_detected(&server, ["mcp"])?;
```

Or expose installer tools inside an `rmcp` server (`ReadOnly` by default):

```rust
let installer = mcp_dock_lib_rs::rmcp::McpInstallerServer::from_handler(&server, ["mcp"])?;
```

### Live stdio probing (`rmcp-client`)

```rust
let outcome = mcp_dock_lib_rs::rmcp::probe_entry(&entry, std::time::Duration::from_secs(5)).await?;
println!("{} {} ({} tools)", outcome.server_name, outcome.server_version, outcome.tools.len());
```

### `rmcp-router` (`rmcp-router`)

```rust
let server = rmcp_router::McpRouter::new()
    .merge(mcp_dock_lib_rs::rmcp_router::installer_router("dock", config))
    .try_into_server()?;
```

### `rmcp-openapi` (`openapi`)

```rust
let reports = mcp_dock_lib_rs::openapi::install_openapi_detected(
    spec_json,
    "https://api.example.com",
    ["mcp"],
)?;
```

## `rust-mcp-sdk` integration (`rust-mcp-sdk`)

```rust
let reports = mcp_dock_lib_rs::rust_mcp_sdk::install_detected(&server_details, ["mcp"])?;
let reports = mcp_dock_lib_rs::rust_mcp_sdk::install_server_detected(server.as_ref(), ["mcp"])?;
```

## `usage-rs` to `rmcp` wrapper (`usage-rmcp`)

Maps `usage-rs` KDL flags, choices, positional args, and `effect = read|write|destructive` annotations directly to `rmcp` JSON Schemas and `ToolAnnotations`:

```rust
let server = mcp_dock_lib_rs::usage_rmcp::UsageMcpServer::from_kdl(&MyCli::to_kdl(), "/path/to/my-cli")?;
let reports = mcp_dock_lib_rs::rmcp::install_detected(&server, ["mcp"])?;
```

## Protocols, ports, and install methods

Choose `InstallMethod::{Auto, Cli, File, Snippet, Upgrade}`, `ServerKind::{LocalBinary, PackageRunner, RemoteUrl, Container}`, and `Protocol::{Stdio, StreamableHttp, Sse, WebSocket, Docker}`:

```rust
let target = mcp_dock_lib_rs::ServerTarget::streamable_http_port("127.0.0.1", 8931, "/mcp")
    .with_port(9000)
    .with_header("Authorization", "Bearer ${MY_TOKEN}");

let report = mcp_dock_lib_rs::install_target(
    &env,
    mcp_dock_lib_rs::Client::Antigravity,
    "my-tool",
    &target,
    mcp_dock_lib_rs::InstallOptions {
        scope: mcp_dock_lib_rs::Scope::User,
        method: mcp_dock_lib_rs::InstallMethod::File,
        ..Default::default()
    },
)?;
```

For Google Antigravity, `target.render_snippet(Client::Antigravity, "my-tool")` automatically emits `"serverUrl"` (matching Antigravity's documented format).
