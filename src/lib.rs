//! All-in-one Rust library (`mcp-dock-lib-rs`) for installing, syncing, verifying, auditing,
//! repairing, and inspecting MCP servers across 46 AI clients (including Google Antigravity,
//! Claude Code, Claude Desktop, Codex, Cursor, VS Code, Visual Studio, Android Studio, JetBrains,
//! Windsurf, Trae, Trae CN, Goose, Amazon Q, AnythingLLM, 5ire, Chatbox, Jan, LM Studio, Raycast,
//! Warp, Charmbracelet Crush, oterm, Atlassian Rovo Dev, Zed, MCPHub Neovim, Hermes, and more),
//! unified Agent Skills (`~/.agents/skills/`), Docker MCP Toolkit, 18 online web/workflow/SDK
//! clients, OS integrations (Windows ODR, macOS launchd / Xcode, Linux systemd), 19 external/
//! terminal/decompiler bridges, cross-platform path lookup & custom install paths, OS keychain /
//! `${ENV_VAR}` secret management, versioned history/rollback, reusable MCP harnesses, and a local
//! cross-agent collaboration hub.
//!
//! # Quick start
//!
//! ```no_run
//! // 1-line install + post-install verification into every detected client:
//! let (reports, verified) = mcp_dock_lib_rs::dock("my-tool", ["mcp"])
//!     .install_and_verify_detected()?;
//!
//! // Zero-config automatic audit for broken binaries, plaintext secrets, wrong keys, and skew:
//! let audit = mcp_dock_lib_rs::dock_audit!()?;
//! println!("{}", audit.format_human());
//! # let _ = (reports, verified);
//! # Ok::<(), mcp_dock_lib_rs::InstallError>(())
//! ```
//!
//! # Module guide
//!
//! - **Core install & paths**: [`mod@dock`], [`client`], [`paths`] (`client_config_path`, `client_install_info`, `install_to_path`, `verify_install`), [`apply`], [`protocol`], [`entry`], [`mod@env`], [`snippet`], [`status`], [`report`].
//! - **Sync, skills & history**: [`sync`] (`sync_clients`, `workspace_overview`, `guard_project_write`, `safe_install_project`, `install_agent_skill`, `save_history_snapshot`, `rollback_to_snapshot`).
//! - **Health, secrets & safety**: [`doctor`] (`audit_all_clients`, `diagnose`, `doctor_fix`), [`secrets`] (`SecretRef`, OS keychain & owner-only secret files), [`error`] (`ErrorReport`, compiler-style excerpts), [`security`] (validation & redaction), [`integrity`] (rug-pull snapshots & prompt token budgets), [`backup`], [`diagnostics`], [`logging`].
//! - **Ecosystem & platforms**: [`web_clients`] (18 remote web/workflow/SDK clients + Antigravity `serverUrl`), [`os_integrations`] (Windows `odr.exe`, macOS `launchd` / Xcode, Linux `systemd --user`), [`integrations`] (19 external/terminal/decompiler bridges), [`docker`], [`auth`].
//! - **Generation & collaboration**: [`assets`], [`plugin_gen`], [`harness`], [`coop`] (local zero-dependency cross-agent hub `mcp_dock_hub.py`), [`macros`].
//! - **Optional features**: `rmcp`, `rmcp-client` (MCP Inspector `inspect_entry` / `probe_entry` / `call_tool_spec`), `rmcp-router`, `openapi` (`rmcp-openapi`), `rust-mcp-sdk`, `usage-rmcp`, `tui`.

#[path = "core/apply.rs"]
pub mod apply;
#[path = "ecosystem/assets.rs"]
pub mod assets;
#[path = "ecosystem/auth.rs"]
pub mod auth;
#[path = "health/backup.rs"]
pub mod backup;
#[path = "core/client.rs"]
pub mod client;
#[path = "core/client_data/meta.rs"]
pub(crate) mod client_meta;
#[path = "core/client_data/paths.rs"]
pub(crate) mod client_paths;
#[path = "ecosystem/coop.rs"]
pub mod coop;
#[path = "health/diagnostics.rs"]
pub mod diagnostics;
#[path = "core/dock.rs"]
pub mod dock;
#[path = "ecosystem/docker.rs"]
pub mod docker;
#[path = "health/doctor.rs"]
pub mod doctor;
#[path = "health/doctor_audit.rs"]
pub(crate) mod doctor_audit;
#[path = "core/entry.rs"]
pub mod entry;
#[path = "core/env.rs"]
pub mod env;
#[path = "core/error.rs"]
pub mod error;
#[path = "core/external.rs"]
pub mod external;
#[path = "files/fsx.rs"]
pub mod fsx;
#[path = "ecosystem/harness.rs"]
pub mod harness;
#[path = "ecosystem/integrations.rs"]
pub mod integrations;
#[path = "health/integrity.rs"]
pub mod integrity;
#[path = "files/jsonedit.rs"]
mod jsonedit;
#[path = "files/jsonfile.rs"]
pub mod jsonfile;
#[path = "health/logging.rs"]
pub mod logging;
#[path = "core/macros.rs"]
pub mod macros;
#[cfg(feature = "openapi")]
#[path = "adapters/openapi_integration.rs"]
pub mod openapi_integration;
#[cfg(feature = "openapi")]
pub use openapi_integration as openapi;
#[path = "ecosystem/os_integrations.rs"]
pub mod os_integrations;
#[path = "core/paths.rs"]
pub mod paths;
#[path = "ecosystem/plugin_gen.rs"]
pub mod plugin_gen;
#[path = "core/protocol.rs"]
pub mod protocol;
#[path = "files/redact.rs"]
pub(crate) mod redact;
#[path = "core/report.rs"]
pub mod report;
#[path = "core/runner.rs"]
pub mod runner;
#[path = "health/secrets.rs"]
pub mod secrets;
#[path = "health/security.rs"]
pub mod security;
#[path = "core/snippet.rs"]
pub mod snippet;
#[path = "core/status.rs"]
pub mod status;
#[path = "ecosystem/sync.rs"]
pub mod sync;
#[path = "files/tomlfile.rs"]
pub mod tomlfile;
#[cfg(feature = "tui")]
#[path = "adapters/tui.rs"]
pub mod tui;
#[path = "ecosystem/web_clients.rs"]
pub mod web_clients;
#[path = "files/yamlfile.rs"]
pub mod yamlfile;

#[cfg(feature = "rmcp")]
#[path = "adapters/rmcp_integration.rs"]
pub mod rmcp_integration;
#[cfg(feature = "rmcp")]
#[path = "adapters/rmcp_support.rs"]
pub(crate) mod rmcp_support;
#[cfg(feature = "rmcp")]
pub use rmcp_integration as rmcp;

#[cfg(feature = "rmcp-router")]
#[path = "adapters/rmcp_router_integration.rs"]
pub mod rmcp_router_integration;
#[cfg(feature = "rmcp-router")]
pub use rmcp_router_integration as rmcp_router;

#[cfg(feature = "rust-mcp-sdk")]
#[path = "adapters/rust_mcp_sdk_integration.rs"]
pub mod rust_mcp_sdk_integration;
#[cfg(feature = "rust-mcp-sdk")]
pub use rust_mcp_sdk_integration as rust_mcp_sdk;

#[cfg(feature = "usage-rmcp")]
#[path = "adapters/usage_rmcp.rs"]
pub mod usage_rmcp;

pub use apply::{
    CHATBOX_CONFIG_WARNING, CLAUDE_DESKTOP_WARNING, Job, RAYCAST_CONFIG_WARNING, Scope, Task,
    perform, registered,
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
pub use client::{
    Client, ClientCategory, Kind, ParseClientIdsError, parse_client_ids, parse_clients,
};
pub use coop::{
    CoopHubInstallReport, CoopHubReport, CoopHubSpec, generate_coop_hub, install_coop_hub,
};
pub use diagnostics::{ClientDiagnostic, DiagnosticsBundle, collect_diagnostics};
pub use dock::{Dock, audit_detected, detected_clients, dock};
pub use doctor::{
    AuditIssue, AuditIssueCode, AuditReport, DoctorFinding, DoctorIssueKind, DoctorReport,
    DoctorSeverity, IssueSeverity, RepairMode, audit_all_clients, diagnose, doctor_fix,
};
pub use entry::{Decision, Entry, Existing, LaunchSpec, OverwriteMode, decide};
pub use env::{Env, Os, absolute, registration_binary};
pub use error::{ErrorReport, InstallError, build_source_excerpt, extract_line_col};
pub use fsx::DryRunMode;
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
pub use paths::{
    ClientPaths, InstallVerification, VerificationCheck, all_client_paths, client_backup_path,
    client_cli_path, client_config_path, client_install_info, install_to_path, verify_install,
    verify_install_all,
};
pub use plugin_gen::{
    GeneratedFile, PluginBundleReport, PluginBundleSpec, PluginTarget, generate_plugin_bundle,
};
pub use protocol::{
    InstallMethod, InstallOptions, Protocol, ServerKind, ServerTarget, install_target,
};
pub use report::{
    ClientReport, EntryReport, Preview, Problem, ReportMode, Status, check_name, exit_code,
    print_reports,
};
pub use runner::{NoRunner, RunError, Runner, SystemRunner};
pub use secrets::{
    SecretRef, audit_env_secrets, resolve_secret, store_keychain_secret, write_secret_file,
};
pub use security::{
    escape_quoted_scalar, inspect_npx_args, is_insecure_remote_url, is_shell_wrapper,
    looks_like_secret_value, redact_secrets, validate_endpoint_url, validate_env_var_name,
    validate_header, validate_safe_name,
};
pub use snippet::render_snippet;
pub use status::{ClientStatus, EntryState, EntryStatus, inspect_all, inspect_client};
pub use sync::{
    ClientWorkspaceState, HistorySnapshot, ProjectSecretFinding, SyncReport, WorkspaceOverview,
    agent_skill_path, guard_project_write, install_agent_skill, list_agent_skills,
    list_history_snapshots, remove_agent_skill, rollback_to_snapshot, safe_install_project,
    save_history_snapshot, sync_clients, workspace_overview,
};
pub use web_clients::{
    HttpScheme, RemoteTransport, ServerLocation, WebClient, WebClientSetup,
    antigravity_remote_setup, generate_web_client_setup, local_self_hosted_http, remote_server,
};
