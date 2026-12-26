# Getting Started

`mcp-dock-lib-rs` targets latest stable Rust (edition `2024`) and is available on [crates.io](https://crates.io/crates/mcp-dock-lib-rs) and GitHub (`MustCodeAl/mcp-dock-lib-rs`).

## Installation

```toml
[dependencies]
mcp-dock-lib-rs = "0.5"
```

Import the daily-driver prelude:

```rust
use mcp_dock_lib_rs::prelude::*;
```

### Optional feature flags

| Feature | Adds | Key types / functions |
| --- | --- | --- |
| `default` | Layered core (`storage`, `core`, `health`, `ecosystem`, `dock`, `macros`, `prelude`), 46 clients, 18 web clients, 19 external bridges, auto-audit, harnesses, cross-agent hub | `Dock`, `Dockable`, `ClientSet`, `DockSummary`, `Client`, `ServerTarget`, `audit_detected` |
| `rmcp` | Official `rmcp` (`3.x`) `Dockable` impls, server helper, and embeddable `McpInstallerServer` (`MutationPolicy::ReadOnly` default) | `mcp_dock_lib_rs::rmcp::{install_detected, for_handler, McpInstallerServer, MutationPolicy}` |
| `rmcp-client` | Live stdio probing and inspection via `TokioChildProcess` (`initialize`, `tools/list`, `resources/list`, `prompts/list`) | `mcp_dock_lib_rs::rmcp::{probe_entry, probe_spec, inspect_entry, ProbeOutcome, InspectionOutcome}` |
| `rmcp-router` | Composable router adapter for `rmcp-router` (`0.13+`) | `mcp_dock_lib_rs::rmcp_router::installer_router` |
| `openapi` | OpenAPI 3.x to `rmcp` MCP server wrapper via `rmcp-openapi` (`0.32+`) | `mcp_dock_lib_rs::openapi::{server_from_value, server_from_file, install_openapi_detected}` |
| `rust-mcp-sdk` | `rust-mcp-sdk` (`2.x`) `Dockable` impls and 1-line install helpers | `mcp_dock_lib_rs::rust_mcp_sdk::{install_detected, install_server_detected, for_server_details, for_server}` |
| `tui` | Drop-in `ratatui` + `crossterm` interactive installer TUI (and headless `TuiState`) | `mcp_dock_lib_rs::tui::{run_installer_tui, TuiState, TuiOutcome}` |

## Fluent `Dock` builder and `ClientSet`

```rust
use mcp_dock_lib_rs::prelude::*;

let summary = dock("my-tool", ["mcp"]).install()?;
assert!(summary.is_ok());

let detected = detected_clients()?;
```

Configure target clients, scope, workspace root, secret placeholders, backup policy, and preview mode:

```rust
use mcp_dock_lib_rs::prelude::*;

let preview = dock("my-tool", ["mcp"])
    .clients(ClientSet::editors().except([Client::Zed]))
    .env("LOG_LEVEL", "info")
    .env_ref("MY_TOOL_TOKEN")
    .project_scope()
    .workspace_root("/path/to/repo")
    .overwrite(OverwriteMode::Overwrite)
    .backup(BackupPolicy::Timestamped)
    .preview()?;
println!("{}", preview.format_human());
```

Terminal actions on `Dock`:

- `.install()` -> `Result<DockSummary, InstallError>`
- `.install_and_verify()` -> `Result<(DockSummary, Vec<InstallVerification>), InstallError>`
- `.preview()` -> `Result<DockSummary, InstallError>`
- `.uninstall()` -> `Result<DockSummary, InstallError>`
- `.status()` -> `Result<Vec<ClientStatus>, InstallError>`
- `.verify()` -> `Result<Vec<InstallVerification>, InstallError>`
- `.diagnose()` / `.repair()` -> `Result<DoctorReport, InstallError>`
- `.sync_from(Client::ClaudeCode)` -> `Result<SyncReport, InstallError>`
- `.snippet(Client::Cursor)` -> `Result<String, InstallError>`

## Declarative macros

Zero proc-macro compile overhead:

```rust
use mcp_dock_lib_rs::prelude::*;

let builder = dock!(
    "my-tool",
    args: ["mcp"],
    env: { "LOG_LEVEL" => "info" },
    env_ref: ["MY_API_KEY"],
    scope: project,
    only: [Client::Cursor, Client::Antigravity],
);
let summary = dock_install!("my-tool", ["mcp"], { "LOG_LEVEL" => "info" })?;
let (verified_summary, checks) = dock_install!("my-tool", args: ["mcp"], verify: true)?;
let audit = dock_audit!()?;
let statuses = dock_status!("my-tool", ["mcp"])?;
let entry = dock_server!("demo", "/usr/local/bin/demo-mcp", ["mcp"]);
let entries = dock_servers![
    "demo" => ("/usr/local/bin/demo-mcp", ["mcp"]),
    "demo-dev" => ("/usr/local/bin/demo-mcp", ["mcp", "--dev"]),
];
let servers = dock_targets![
    "demo" => ServerTarget::local_binary("/usr/local/bin/demo-mcp", ["mcp"]),
    "remote" => ServerTarget::streamable_http("https://mcp.example.com/mcp"),
];
```

## `rmcp` integration

```rust
use mcp_dock_lib_rs::prelude::*;

// Direct ServerHandler helper:
let reports = mcp_dock_lib_rs::rmcp::install_detected(&server, ["mcp"])?;

// Or via the unified Dockable trait with ServerConfig / Implementation:
let summary = Dock::from_server(&server_config).args(["mcp"]).install()?;
```

Expose installer tools inside an `rmcp` server (`MutationPolicy::ReadOnly` by default):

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
use mcp_dock_lib_rs::prelude::*;

let summary = Dock::from_server(&server_details).args(["mcp"]).install()?;
let reports = mcp_dock_lib_rs::rust_mcp_sdk::install_detected(&server_details, ["mcp"])?;
let reports = mcp_dock_lib_rs::rust_mcp_sdk::install_server_detected(server.as_ref(), ["mcp"])?;
```

## Companion crate for `usage-rs` CLIs

`mcp-dock-lib-rs` focuses strictly on installing, verifying, auditing, repairing, and syncing MCP servers (built with `rmcp`, `rust-mcp-sdk`, or any standalone binary). If you want to generate an MCP server from a `usage-rs` CLI specification, use the companion [`usage-mcp-bridge`](https://github.com/MustCodeAl/usage-mcp-bridge) crate and then register that server with `mcp_dock_lib_rs::rmcp::install_detected` or `mcp_dock_lib_rs::dock`.

## Protocols, ports, and install methods

Choose `InstallMethod::{Auto, Cli, File, Snippet, Upgrade}`, `ServerKind::{LocalBinary, PackageRunner, RemoteUrl, Container}`, and `Protocol::{Stdio, StreamableHttp, Sse, WebSocket, Docker}`:

```rust
use mcp_dock_lib_rs::prelude::*;

let target = ServerTarget::streamable_http_port("127.0.0.1", 8931, "/mcp")
    .with_port(9000)
    .with_header("Authorization", "Bearer ${MY_TOKEN}");

let report = mcp_dock_lib_rs::install_target(
    &env,
    Client::Antigravity,
    "my-tool",
    &target,
    InstallOptions {
        scope: Scope::User,
        method: InstallMethod::File,
        ..Default::default()
    },
)?;
```
