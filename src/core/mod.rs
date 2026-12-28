//! Layer 1: core MCP client catalog, environment resolution, server entry specs, installation
//! engine, protocol targets, snippets, status inspection, and diagnostics.

pub mod client;
pub(crate) mod client_data;
pub mod engine;
pub mod env;
pub mod error;
pub mod external;
pub mod report;
pub mod runner;
pub mod spec;

pub use engine::{apply, env_ops, paths, protocol, snippet, status};
pub use spec::{client_set, dockable, entry};

pub use apply::{
    CHATBOX_CONFIG_WARNING, CLAUDE_DESKTOP_WARNING, DockAction, InstallPlan, Job,
    RAYCAST_CONFIG_WARNING, Scope, Task, execute, perform, registered,
};
pub use client::{
    Client, ClientCategory, Kind, Layout, LayoutKind, ParseClientIdsError, parse_client_ids,
    parse_clients,
};
pub use client_set::ClientSet;
pub use dockable::{Dockable, ServerDescriptor};
pub use entry::{
    Decision, Entry, Existing, LaunchSpec, OverwriteMode, ServerEntry, StdioSpec, decide,
};
pub use env::{
    Env, Os, absolute, homebrew_prefix, registration_binary, running_binary, stable_path,
};
pub use env_ops::{update_entry_env, update_entry_env_at_path};
pub use error::{ErrorReport, InstallError, build_source_excerpt, extract_line_col};
pub use external::{Cmd, quote};
pub use paths::{
    ClientPaths, InstallVerification, VerificationCheck, all_client_paths, client_backup_path,
    client_cli_path, client_config_path, client_install_info, install_to_path, verify_install,
    verify_install_all, verify_install_at_path,
};
pub use protocol::{
    DockerServerSpec, InstallMethod, InstallOptions, Protocol, ServerKind, ServerTarget,
    install_target,
};
pub use report::{
    ClientReport, DockSummary, EntryReport, Preview, Problem, ReportMode, Status, check_name,
    exit_code, print_reports,
};
pub use runner::{NoRunner, RunError, Runner, SystemRunner};
pub use snippet::render_snippet;
pub use status::{ClientStatus, EntryState, EntryStatus, inspect_all, inspect_client};
