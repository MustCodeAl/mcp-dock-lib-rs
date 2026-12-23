//! Generic library for installing, inspecting, repairing, and probing stdio MCP servers across
//! 28 AI clients (Claude Code, Claude Desktop, Codex, Cursor, Antigravity, Raycast, VS Code, Zed,
//! Hermes, and more), with optional `rmcp` server and client-probe integrations.
//!
//! Files are edited atomically with a backup copy beside each changed config. JSON files with
//! comments (JSONC) are never silently stripped: the installer refuses to rewrite them and
//! returns a ready-to-paste snippet instead. TOML and YAML files preserve comments and unrelated
//! sections. Every filesystem lookup derives from [`env::Env`], so tests stay hermetic using
//! a temporary rooted `Env`.

pub mod apply;
pub mod assets;
pub mod backup;
pub mod client;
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
#[path = "files/jsonedit.rs"]
mod jsonedit;
#[path = "files/jsonfile.rs"]
pub mod jsonfile;
pub mod logging;
pub mod plugin_gen;
pub mod protocol;
pub mod report;
pub mod runner;
pub mod snippet;
pub mod status;
#[path = "files/tomlfile.rs"]
pub mod tomlfile;
#[cfg(feature = "tui")]
pub mod tui;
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
pub use backup::{
    BackupInfo, BackupPolicy, BinaryInstallMethod, backup_config, detect_binary_install_method,
    list_backups, restore_backup, upgrade_registered_entries,
};
pub use client::{Client, ClientCategory, Kind, parse_client_ids, parse_clients};
pub use diagnostics::{ClientDiagnostic, DiagnosticsBundle, collect_diagnostics};
pub use dock::{Dock, detected_clients, dock};
pub use doctor::{
    DoctorFinding, DoctorIssueKind, DoctorReport, DoctorSeverity, diagnose, doctor_fix,
};
pub use entry::{Decision, Entry, Existing, LaunchSpec, decide};
pub use env::{Env, Os, absolute, registration_binary};
pub use error::InstallError;
pub use logging::{
    DockEvent, EventSink, JsonlFileSink, LogLevel, MemorySink, NoopSink, TracingSink,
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
pub use snippet::render_snippet;
pub use status::{ClientStatus, EntryState, EntryStatus, inspect_all, inspect_client};
