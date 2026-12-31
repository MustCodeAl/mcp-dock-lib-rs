# Changelog

All notable changes to `mcp-dock-lib-rs` are documented in this file.

## [0.5.1] - 2026-12-31

### Fixed
- Decomposed `DockError::diagnostic` into shared `ErrorReport` helpers (`base_report` and `config_read_report`) to keep error formatting concise and maintainable.
- Updated `all_46_clients_have_unique_ids_valid_docs_and_non_empty_root_keys` in `tests/install_locations_matrix.rs` to return `TestResult` and propagate setup failures with `?`.

## [0.5.0] - 2026-12-27

### Breaking changes
- **Removed `usage-rmcp` adapter and `usage-lib` dependency**: `mcp-dock-lib-rs` focuses strictly on installing, verifying, auditing, repairing, and syncing MCP servers (`rmcp`, `rust-mcp-sdk`, or standalone binaries). Use the companion [`usage-mcp-bridge`](https://github.com/MustCodeAl/usage-mcp-bridge) crate to generate MCP servers from `usage-rs` CLI specs.
- **Layered module architecture**: Replaced flat `#[path = "..."]` crate-root modules with nested Rust modules (`storage`, `core`, `health`, `ecosystem`, `dock`, `macros`, `prelude`, `adapters`) while keeping curated crate-root re-exports and short adapter namespaces (`rmcp`, `rmcp_router`, `openapi`, `rust_mcp_sdk`, `tui`).
- **Semantic enum parameters**: Replaced raw `bool` parameters across public and internal APIs with explicit two-variant enums (`DryRunMode`, `OverwriteMode`, `ReportMode`, `RepairMode`, `HttpScheme`, `RemoteTransport`, `DoctorAction`).
- **Typed domain errors**: `parse_client_ids` now returns `Result<Vec<Client>, ParseClientIdsError>` and `Runner::run` returns `Result<(), RunError>` with preserved `Error::source()` chains via `thiserror`.
- **Unpinned Rust version**: Removed `rust-version = "1.100"` to target latest stable Rust on edition `2024`.

### Added
- **`prelude` module** (`mcp_dock_lib_rs::prelude::*`): Re-exports daily-driver builders, traits, enums, errors, and macros.
- **`Dockable` trait & `ServerDescriptor`**: Uniformly construct a `Dock` builder from `&str`, `String`, `ServerEntry`, `rmcp::model::{Implementation, ServerConfig}` (`rmcp`), and `rust_mcp_sdk::{schema::Implementation, ServerDetails, dyn McpServer}` (`rust-mcp-sdk`).
- **`ClientSet` selector DSL**: Compose client targets via `.detected()`, `.all()`, `.editors()`, `.desktop()`, `.cli()`, `.category(...)`, `.only([...])`, `.also([...])`, and `.except([...])`.
- **Fluent `Dock` actions & `DockSummary`**: Added `.from_server(...)`, `.clients(...)`, `.only(...)`, `.except(...)`, `.user_scope()`, `.project_scope()`, `.workspace_root(...)`, `.env_ref(...)`, `.secret(...)`, `.remote_http(...)`, `.header(...)`, `.overwrite(...)`, `.backup(...)`, `.method(...)`, plus `.install()`, `.install_and_verify()`, `.preview()`, `.uninstall()`, `.status()`, `.verify()`, `.diagnose()`, `.repair()`, and `.sync_from(...)` returning ergonomic `DockSummary` (`is_ok`, `succeeded`, `failed`, `changed`, `format_human`, `exit_code`).
- **Clearer domain types**: `ServerEntry` / `StdioSpec` (with compatibility aliases `Entry` / `LaunchSpec`) and `InstallPlan` / `DockAction` / `execute` (with compatibility aliases `Job` / `Task` / `perform`).
- **Expressive declarative macros**: Added `dock!`, `dock_server!`, `dock_servers!`, `dock_uninstall!`, `dock_status!`, `dock_verify!`, and extended `dock_install!` and `dock_audit!`.
- **Tooling**: Added `mise.toml` (`mr-boxington`, `cargo-deny`, `cargo-nextest`) and updated `.github/workflows/ci.yml` to run full verification tasks via `mise` + `mr-boxington` + `cargo-deny-action`.

### Fixed
- Resolved all 43 static quality warnings (`RUST_CLONE_DENSITY`, `RUST_RAW_BOOL_PARAM`, `RUST_PUBLIC_RESULT_NO_ERRORS_DOC`, `CORE_LARGE_FILE`, `RUST_PUBLIC_STRING_ERROR`), keeping `unsloppy check --strict` at 0 errors and 0 warnings (100/100).
- Used client-aware remote JSON payloads (`to_remote_json_for`) in `install_remote_target` so Google Antigravity remote installs write `serverUrl` automatically.
