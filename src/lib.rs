//! All-in-one Rust library (`mcp-dock-lib-rs`) for installing, verifying, syncing, auditing,
//! repairing, and inspecting MCP servers (built with `rmcp`, `rust-mcp-sdk`, or any standalone
//! binary) across 46 AI clients, Agent Skills, Docker MCP Toolkit, 18 online web/workflow/SDK
//! clients, OS registries, 19 external/terminal/decompiler bridges, reusable MCP harnesses, and
//! a local cross-agent collaboration hub.
//!
//! # Quick start
//!
//! ```no_run
//! use mcp_dock_lib_rs::prelude::*;
//!
//! // 1-line install + post-install verification into every detected client:
//! let (summary, verified) = dock("my-tool", ["mcp"]).install_and_verify()?;
//! assert!(summary.is_ok());
//!
//! // Zero-config automatic audit for broken binaries, plaintext secrets, wrong keys, and skew:
//! let audit = dock_audit!()?;
//! println!("{}", audit.format_human());
//! # let _ = verified;
//! # Ok::<(), InstallError>(())
//! ```
//!
//! # Layered architecture
//!
//! `mcp-dock-lib-rs` is organized into strictly layered modules with zero upward dependencies:
//!
//! 0. [`storage`] — atomic file replacement (`0o600` on Unix), rolling backups, secret redaction,
//!    and format-preserving JSON/TOML/YAML drivers.
//! 1. [`core`] — 46-client catalog ([`Client`], [`ClientSet`]), [`Dockable`], [`Env`],
//!    [`ServerEntry`]/[`StdioSpec`], [`InstallPlan`]/[`DockAction`], [`ServerTarget`],
//!    [`DockSummary`], paths, verification, status, and snippets.
//! 2. [`health`] — [`doctor`](health::doctor) audits & repairs, [`secrets`](health::secrets)
//!    keychain/`${ENV_VAR}` references, [`security`](health::security) validators,
//!    [`backup`](health::backup), [`integrity`](health::integrity), [`diagnostics`](health::diagnostics),
//!    and [`logging`](health::logging).
//! 3. [`ecosystem`] — [`sync`](ecosystem::sync), [`assets`](ecosystem::assets),
//!    [`docker`](ecosystem::docker), [`auth`](ecosystem::auth), [`web_clients`](ecosystem::web_clients),
//!    [`os_integrations`](ecosystem::os_integrations), [`integrations`](ecosystem::integrations),
//!    [`plugin_gen`](ecosystem::plugin_gen), [`harness`](ecosystem::harness), and
//!    [`coop`](ecosystem::coop).
//! 4. [`mod@dock`] & [`macros`] — fluent [`Dock`] builder, [`prelude`], and zero-proc-macro helpers.
//! 5. [`adapters`] — opt-in integrations for `rmcp`, `rmcp-client`, `rmcp-router`, `openapi`,
//!    `rust-mcp-sdk`, and `tui`.

pub mod adapters;
pub mod core;
pub mod dock;
pub mod ecosystem;
pub mod health;
pub mod macros;
pub mod prelude;
pub mod storage;

// Curated crate-root re-exports for ergonomic imports (`mcp_dock_lib_rs::Client`, etc.)
pub use core::apply::{
    CHATBOX_CONFIG_WARNING, CLAUDE_DESKTOP_WARNING, DockAction, InstallPlan, Job,
    RAYCAST_CONFIG_WARNING, Scope, Task, execute, perform, registered,
};
pub use core::client::{
    Client, ClientCategory, Kind, Layout, LayoutKind, ParseClientIdsError, parse_client_ids,
    parse_clients,
};
pub use core::client_set::ClientSet;
pub use core::dockable::{Dockable, ServerDescriptor};
pub use core::entry::{
    Decision, Entry, Existing, LaunchSpec, OverwriteMode, ServerEntry, StdioSpec, decide,
};
pub use core::env::{
    Env, Os, absolute, homebrew_prefix, registration_binary, running_binary, stable_path,
};
pub use core::env_ops::{update_entry_env, update_entry_env_at_path};
pub use core::error::{ErrorReport, InstallError, build_source_excerpt, extract_line_col};
pub use core::external::{Cmd, quote};
pub use core::paths::{
    ClientPaths, InstallVerification, VerificationCheck, all_client_paths, client_backup_path,
    client_cli_path, client_config_path, client_install_info, install_to_path, verify_install,
    verify_install_all, verify_install_at_path,
};
pub use core::protocol::{
    DockerServerSpec, InstallMethod, InstallOptions, Protocol, ServerKind, ServerTarget,
    install_target,
};
pub use core::report::{
    ClientReport, DockSummary, EntryReport, Preview, Problem, ReportMode, Status, check_name,
    exit_code, print_reports,
};
pub use core::runner::{NoRunner, RunError, Runner, SystemRunner};
pub use core::snippet::render_snippet;
pub use core::status::{ClientStatus, EntryState, EntryStatus, inspect_all, inspect_client};

pub use dock::{Dock, detected_clients, dock};

pub use health::backup::{
    BackupInfo, BackupPolicy, BinaryInstallMethod, backup_config, detect_binary_install_method,
    list_backups, restore_backup, upgrade_registered_entries,
};
pub use health::diagnostics::{ClientDiagnostic, DiagnosticsBundle, collect_diagnostics};
pub use health::doctor::{
    AuditIssue, AuditIssueCode, AuditReport, DoctorFinding, DoctorIssueKind, DoctorReport,
    DoctorSeverity, IssueSeverity, RepairMode, audit_all_clients, audit_detected, diagnose,
    doctor_fix,
};
pub use health::integrity::{
    ServerTokenBudget, ToolDescriptor, ToolFingerprint, ToolIntegrityDrift, compare_tool_snapshots,
    estimate_server_budget, estimate_tool_tokens, fingerprint_tool,
};
pub use health::logging::{
    DockEvent, EventSink, JsonlFileSink, LogLevel, MemorySink, NoopSink, TracingSink,
};
pub use health::secrets::{
    SecretRef, audit_env_secrets, resolve_secret, store_keychain_secret, write_secret_file,
};
pub use health::security::{
    escape_quoted_scalar, inspect_npx_args, is_insecure_remote_url, is_shell_wrapper,
    looks_like_secret_value, redact_secrets, validate_endpoint_url, validate_env_var_name,
    validate_header, validate_safe_name,
};

pub use ecosystem::assets::{
    CompanionAsset, CompanionKind, CompanionReport, companion_path, install_companions,
    remove_companions,
};
pub use ecosystem::auth::{AuthKind, AuthSetupBundle, generate_auth_setup};
pub use ecosystem::coop::{
    CoopHubInstallReport, CoopHubReport, CoopHubSpec, generate_coop_hub, install_coop_hub,
};
pub use ecosystem::docker::{
    DockerInstallReport, docker_mcp_dir, install_docker_server, render_docker_yaml,
    server_yaml_path, write_docker_server_yaml,
};
pub use ecosystem::harness::{HarnessPreset, HarnessReport, HarnessSpec, generate_harness};
pub use ecosystem::integrations::{
    ExternalToolIntegration, IntegrationKind, detect_installed_tools, filter_by_kind,
    recommended_target, render_emacs_mcp_el_snippet, render_setup_markdown,
};
pub use ecosystem::os_integrations::{
    OdrManifestSpec, OsCapabilities, detect_os_capabilities, generate_launchd_plist,
    generate_odr_manifest, generate_systemd_user_unit, odr_add_manifest_command,
    odr_add_uri_command, odr_list_command, odr_remove_command, xcode_mcpbridge_snippet,
};
pub use ecosystem::plugin_gen::{
    GeneratedFile, PluginBundleReport, PluginBundleSpec, PluginTarget, generate_plugin_bundle,
};
pub use ecosystem::sync::{
    ClientWorkspaceState, HistorySnapshot, ProjectSecretFinding, SyncReport, WorkspaceOverview,
    agent_skill_path, guard_project_write, install_agent_skill, list_agent_skills,
    list_history_snapshots, remove_agent_skill, rollback_to_snapshot, safe_install_project,
    save_history_snapshot, sync_clients, workspace_overview,
};
pub use ecosystem::web_clients::{
    HttpScheme, RemoteTransport, ServerLocation, WebClient, WebClientSetup,
    antigravity_remote_setup, generate_web_client_setup, local_self_hosted_http, remote_server,
};

pub use storage::atomic::{BACKUP_SUFFIX, DryRunMode, backup_path};
pub use storage::codec::StorageError;
pub use storage::redact::ValidationError;
pub use storage::yamlfile::YamlSchema;

// Short ergonomic adapter re-exports at crate root (matching feature names):
#[cfg(feature = "openapi")]
pub use adapters::openapi;
#[cfg(feature = "rmcp")]
pub use adapters::rmcp;
#[cfg(feature = "rmcp-router")]
pub use adapters::rmcp_router;
#[cfg(feature = "rust-mcp-sdk")]
pub use adapters::rust_mcp_sdk;
#[cfg(feature = "tui")]
pub use adapters::tui;
