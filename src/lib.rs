//! All-in-one Rust library for installing, inspecting, auditing, repairing, and probing MCP servers
//! across 42 AI clients (including Google Antigravity, Claude Code, Claude Desktop, Codex, Cursor,
//! VS Code, Visual Studio, Android Studio, JetBrains, Windsurf, Goose, Amazon Q, AnythingLLM,
//! 5ire, Chatbox, Jan, LM Studio, Raycast, Warp, Zed, MCPHub Neovim, Hermes, and more), Docker
//! MCP Toolkit, 18 online web/workflow/SDK clients, OS integrations (Windows ODR, macOS launchd /
//! Xcode, Linux systemd), 12 external/decompiler bridges (including Ghidra, IDA, Binary Ninja,
//! Radare2, iaito, Rizin, Cutter, JADX, Frida, iTerm2), reusable MCP harnesses, and a local
//! cross-agent collaboration hub.
//!
//! # Quick start
//!
//! ```no_run
//! // 1-line install into every detected client (including Google Antigravity, Cursor, Claude, Codex):
//! let reports = mcp_dock::dock("my-tool", ["mcp"]).install_detected()?;
//!
//! // Zero-config automatic audit for broken binaries, plaintext secrets, wrong keys, and skew:
//! let audit = mcp_dock::dock_audit!()?;
//! println!("{}", audit.format_human());
//! # Ok::<(), mcp_dock::InstallError>(())
//! ```
//!
//! # Module guide
//!
//! - **Core install**: [`mod@dock`], [`client`], [`apply`], [`protocol`], [`entry`], [`mod@env`], [`snippet`], [`status`], [`report`].
//! - **Health & safety**: [`doctor`] (`audit_all_clients`, `diagnose`, `doctor_fix`), [`error`] (`ErrorReport`, compiler-style excerpts), [`security`] (validation & redaction), [`integrity`] (rug-pull snapshots & prompt token budgets), [`backup`], [`diagnostics`], [`logging`].
//! - **Ecosystem & platforms**: [`web_clients`] (18 remote web/workflow/SDK clients + Antigravity `serverUrl`), [`os_integrations`] (Windows `odr.exe`, macOS `launchd` / Xcode, Linux `systemd --user`), [`integrations`] (12 external/decompiler bridges incl. `iTerm2`, `Ghidra`, `IDA`, `Binary Ninja`, `Radare2`, `iaito`, `Rizin`, `Cutter`, `JADX`, `Frida`), [`docker`], [`auth`].
//! - **Generation & collaboration**: [`assets`], [`plugin_gen`], [`harness`], [`coop`] (local zero-dependency cross-agent hub `mcp_dock_hub.py`), [`macros`].
//! - **Optional features**: `rmcp`, `rmcp-client`, `rmcp-router`, `openapi` (`rmcp-openapi`), `rust-mcp-sdk`, `usage-rmcp`, `tui`.
//!
//! Files are edited atomically with a backup copy beside each changed config and `0o600` mode for
//! newly created files on Unix. JSON files with comments (JSONC) are never silently stripped: the
//! installer refuses to rewrite them and returns a ready-to-paste snippet instead. TOML and YAML
//! files preserve comments and unrelated sections. Every filesystem lookup derives from
//! [`env::Env`], so tests stay hermetic using a temporary rooted `Env`.

pub mod apply;
pub mod assets;
pub mod auth;
pub mod backup;
pub mod client;
pub mod coop;
pub mod diagnostics;
pub mod dock;
pub mod docker;
pub mod doctor;
pub mod entry;
pub mod env;
pub mod error;
pub mod external;
#[path = "files/fsx.rs"]
pub mod fsx;
pub mod harness;
pub mod integrations;
pub mod integrity;
#[path = "files/jsonedit.rs"]
mod jsonedit;
#[path = "files/jsonfile.rs"]
pub mod jsonfile;
pub mod logging;
pub mod macros;
#[cfg(feature = "openapi")]
pub mod openapi_integration;
pub mod os_integrations;
#[cfg(feature = "openapi")]
pub use openapi_integration as openapi;
pub mod plugin_gen;
pub mod protocol;
pub mod report;
pub mod runner;
pub mod security;
pub mod snippet;
pub mod status;
#[path = "files/tomlfile.rs"]
pub mod tomlfile;
#[cfg(feature = "tui")]
pub mod tui;
pub mod web_clients;
#[path = "files/yamlfile.rs"]
pub mod yamlfile;

#[cfg(feature = "rmcp")]
pub mod rmcp_integration;
#[cfg(feature = "rmcp")]
pub use rmcp_integration as rmcp;

#[cfg(feature = "rmcp-router")]
pub mod rmcp_router_integration;
#[cfg(feature = "rmcp-router")]
pub use rmcp_router_integration as rmcp_router;

#[cfg(feature = "rust-mcp-sdk")]
pub mod rust_mcp_sdk_integration;
#[cfg(feature = "rust-mcp-sdk")]
pub use rust_mcp_sdk_integration as rust_mcp_sdk;

#[cfg(feature = "usage-rmcp")]
pub mod usage_rmcp;

pub use apply::{
    CLAUDE_DESKTOP_WARNING, Job, RAYCAST_CONFIG_WARNING, Scope, Task, perform, registered,
};
pub use assets::{
    CompanionAsset, CompanionKind, CompanionReport, companion_path, install_companions,
    remove_companions,
};
pub use auth::{AuthKind, AuthSetupBundle, generate_auth_setup};
pub use backup::{
    BackupInfo, BackupPolicy, BinaryInstallMethod, backup_config, detect_binary_install_method,
    list_backups, restore_backup, upgrade_registered_entries,
};
pub use client::{Client, ClientCategory, Kind, parse_client_ids, parse_clients};
pub use coop::{
    CoopHubInstallReport, CoopHubReport, CoopHubSpec, generate_coop_hub, install_coop_hub,
};
pub use diagnostics::{ClientDiagnostic, DiagnosticsBundle, collect_diagnostics};
pub use dock::{Dock, detected_clients, dock};
pub use doctor::{
    AuditIssue, AuditIssueCode, AuditReport, DoctorFinding, DoctorIssueKind, DoctorReport,
    DoctorSeverity, IssueSeverity, audit_all_clients, diagnose, doctor_fix,
};
pub use entry::{Decision, Entry, Existing, LaunchSpec, decide};
pub use env::{Env, Os, absolute, registration_binary};
pub use error::{ErrorReport, InstallError, build_source_excerpt, extract_line_col};
pub use harness::{HarnessPreset, HarnessReport, HarnessSpec, generate_harness};
pub use integrations::{
    ExternalToolIntegration, IntegrationKind, detect_installed_tools, filter_by_kind,
    recommended_target, render_emacs_mcp_el_snippet, render_setup_markdown,
};
pub use integrity::{
    ServerTokenBudget, ToolDescriptor, ToolFingerprint, ToolIntegrityDrift, compare_tool_snapshots,
    estimate_server_budget, estimate_tool_tokens, fingerprint_tool,
};
pub use logging::{
    DockEvent, EventSink, JsonlFileSink, LogLevel, MemorySink, NoopSink, TracingSink,
};
pub use os_integrations::{
    OdrManifestSpec, OsCapabilities, detect_os_capabilities, generate_launchd_plist,
    generate_odr_manifest, generate_systemd_user_unit, odr_add_manifest_command,
    odr_add_uri_command, odr_list_command, odr_remove_command, xcode_mcpbridge_snippet,
};
pub use plugin_gen::{
    GeneratedFile, PluginBundleReport, PluginBundleSpec, PluginTarget, generate_plugin_bundle,
};
pub use protocol::{
    InstallMethod, InstallOptions, Protocol, ServerKind, ServerTarget, install_target,
};
pub use report::{
    ClientReport, EntryReport, Preview, Problem, Status, check_name, exit_code, print_reports,
};
pub use runner::{Runner, SystemRunner};
pub use security::{
    escape_quoted_scalar, inspect_npx_args, is_insecure_remote_url, is_shell_wrapper,
    looks_like_secret_value, redact_secrets, validate_endpoint_url, validate_env_var_name,
    validate_header, validate_safe_name,
};
pub use snippet::render_snippet;
pub use status::{ClientStatus, EntryState, EntryStatus, inspect_all, inspect_client};
pub use web_clients::{
    ServerLocation, WebClient, WebClientSetup, antigravity_remote_setup, generate_web_client_setup,
    local_self_hosted_http, remote_server,
};
