//! Layer 3: multi-client sync, Agent Skills & companion assets, Docker MCP Toolkit, auth bundles,
//! 18 web/workflow/SDK clients, OS integrations (Windows ODR, macOS launchd/Xcode, Linux systemd),
//! 19 external/decompiler bridges, plugin bundles, reusable harnesses, and the cross-agent hub.

pub mod assets;
pub mod auth;
pub mod coop;
pub mod docker;
pub mod harness;
pub mod integrations;
pub mod os_integrations;
pub mod plugin_gen;
pub mod sync;
pub mod web_clients;

pub use assets::{
    CompanionAsset, CompanionKind, CompanionReport, companion_path, install_companions,
    remove_companions,
};
pub use auth::{AuthKind, AuthSetupBundle, generate_auth_setup};
pub use coop::{
    CoopHubInstallReport, CoopHubReport, CoopHubSpec, generate_coop_hub, install_coop_hub,
};
pub use docker::{
    DockerInstallReport, DockerServerSpec, docker_mcp_dir, install_docker_server,
    render_docker_yaml, server_yaml_path, write_docker_server_yaml,
};
pub use harness::{HarnessPreset, HarnessReport, HarnessSpec, generate_harness};
pub use integrations::{
    ExternalToolIntegration, IntegrationKind, detect_installed_tools, filter_by_kind,
    recommended_target, render_emacs_mcp_el_snippet, render_setup_markdown,
};
pub use os_integrations::{
    OdrManifestSpec, OsCapabilities, detect_os_capabilities, generate_launchd_plist,
    generate_odr_manifest, generate_systemd_user_unit, odr_add_manifest_command,
    odr_add_uri_command, odr_list_command, odr_remove_command, xcode_mcpbridge_snippet,
};
pub use plugin_gen::{
    GeneratedFile, PluginBundleReport, PluginBundleSpec, PluginTarget, generate_plugin_bundle,
};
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
