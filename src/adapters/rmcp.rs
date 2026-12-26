//! Optional `rmcp` integration allowing any `rmcp`-based server or tool to expose client
//! discovery, registration status, dry-run install planning, snippet rendering, and opt-in
//! install/uninstall tools over MCP, plus live stdio probing via `TokioChildProcess`.

use std::collections::BTreeMap;
use std::sync::Arc;

use rmcp::handler::server::ServerHandler;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::{Json, Parameters};
use rmcp::model::{ErrorData, Implementation, ServerCapabilities, ServerConfig};
use rmcp::{tool, tool_handler, tool_router};

pub use super::rmcp_support::{
    ApplyOutput, ApplyParams, ClientInfoDto, ClientReportDto, ClientsFilterParams, ClientsOutput,
    EntryReportDto, SnippetOutput, SnippetParams, StatusOutput,
};
#[cfg(feature = "rmcp-client")]
pub use super::rmcp_support::{
    InspectionOutcome, ProbeOutcome, inspect_entry, inspect_spec, probe_entry, probe_spec,
};

use super::rmcp_support::{build_snippet_output, kind_label, report_to_dto};
use crate::core::apply::{Job, Scope, Task, perform};
use crate::core::client::{Client, ClientCategory, ParseClientIdsError, parse_client_ids};
use crate::core::dockable::{Dockable, ServerDescriptor, sanitize_server_name};
use crate::core::entry::{Entry, LaunchSpec};
use crate::core::env::{Env, registration_binary};
use crate::core::error::InstallError;
use crate::core::report::ClientReport;
use crate::core::status::{ClientStatus, inspect_all};
use crate::dock::Dock;

impl Dockable for Implementation {
    fn server_descriptor(&self) -> ServerDescriptor {
        ServerDescriptor::named(self.name.as_str())
    }
}

impl Dockable for ServerConfig {
    fn server_descriptor(&self) -> ServerDescriptor {
        self.server_info.server_descriptor()
    }
}

/// Starts a [`Dock`] builder directly from any `rmcp` [`ServerHandler`], deriving the entry
/// name from `handler.get_info().server_info.name`.
#[must_use]
pub fn for_handler<H: ServerHandler>(handler: &H) -> Dock {
    for_server_config(&handler.get_info())
}

/// Starts a [`Dock`] builder directly from an `rmcp` [`ServerConfig`].
#[must_use]
pub fn for_server_config(config: &ServerConfig) -> Dock {
    for_implementation(&config.server_info)
}

/// Starts a [`Dock`] builder directly from an `rmcp` [`Implementation`].
#[must_use]
pub fn for_implementation(implementation: &Implementation) -> Dock {
    Dock::new(implementation.name.as_str())
}

/// One-line install: derives the server name from `handler.get_info().server_info.name` and
/// registers the current binary with `args` in every detected MCP client on this machine.
///
/// # Errors
/// Returns [`InstallError`] if host environment or executable resolution fails.
pub fn install_detected<H, I, S>(handler: &H, args: I) -> Result<Vec<ClientReport>, InstallError>
where
    H: ServerHandler,
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    for_handler(handler).args(args).install_detected()
}

/// Builds an [`Entry`] from an `rmcp` [`Implementation`] descriptor and launch parameters.
#[must_use]
pub fn entry_from_implementation(
    implementation: &Implementation,
    command: impl Into<String>,
    args: Vec<String>,
    env: BTreeMap<String, String>,
) -> Entry {
    Entry {
        name: sanitize_entry_name(&implementation.name),
        spec: LaunchSpec {
            command: command.into(),
            args,
            env,
        },
    }
}

/// Builds an [`Entry`] from an `rmcp` [`ServerConfig`] descriptor and launch parameters.
#[must_use]
pub fn entry_from_server_config(
    config: &ServerConfig,
    command: impl Into<String>,
    args: Vec<String>,
    env: BTreeMap<String, String>,
) -> Entry {
    entry_from_implementation(&config.server_info, command, args, env)
}

/// Builds an [`Entry`] pointing to the current running executable (preserving Homebrew symlinks).
///
/// # Errors
/// Returns [`InstallError`] if the running executable path cannot be determined or canonicalized.
pub fn entry_from_current_exe(
    implementation: &Implementation,
    args: Vec<String>,
    env: BTreeMap<String, String>,
) -> Result<Entry, InstallError> {
    let exe = registration_binary()?;
    Ok(entry_from_implementation(
        implementation,
        exe.to_string_lossy().into_owned(),
        args,
        env,
    ))
}

fn sanitize_entry_name(raw: &str) -> String {
    sanitize_server_name(raw)
}

/// Policy controlling whether mutating MCP install/uninstall tools may modify disk.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum MutationPolicy {
    /// Only read-only inspection, snippet rendering, and dry-run previews are permitted.
    #[default]
    ReadOnly,
    /// Allow `mcp_install_apply` and `mcp_install_remove` to modify client configs.
    AllowMutations,
}

/// Configuration for [`McpInstallerServer`].
#[derive(Clone, Debug)]
pub struct McpInstallerConfig {
    /// Server identifier reported during the MCP `initialize` handshake.
    pub server_name: String,
    /// Server version reported during the MCP `initialize` handshake.
    pub server_version: String,
    /// Entries managed by install, status, preview, snippet, and remove tools.
    pub entries: Vec<Entry>,
    /// Optional companion entries included when a caller requests `include_extras`.
    pub extra_entries: Vec<Entry>,
    /// Whether mutating install/uninstall tools may edit files or run client CLIs.
    pub mutation_policy: MutationPolicy,
}

impl McpInstallerConfig {
    /// Creates a read-only installer configuration managing `entries`.
    #[must_use]
    pub fn new(
        server_name: impl Into<String>,
        server_version: impl Into<String>,
        entries: Vec<Entry>,
    ) -> Self {
        Self {
            server_name: server_name.into(),
            server_version: server_version.into(),
            entries,
            extra_entries: Vec::new(),
            mutation_policy: MutationPolicy::ReadOnly,
        }
    }

    /// Sets optional companion entries (such as a sibling `tokensave` server).
    #[must_use]
    pub fn with_extra_entries(mut self, extra_entries: Vec<Entry>) -> Self {
        self.extra_entries = extra_entries;
        self
    }

    /// Sets the mutation policy controlling disk writes and client CLI execution.
    #[must_use]
    pub fn with_mutation_policy(mut self, policy: MutationPolicy) -> Self {
        self.mutation_policy = policy;
        self
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TaskAction {
    InstallPreserve,
    InstallOverwrite,
    Uninstall,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TaskRunMode {
    Preview,
    Execute,
}

/// Standalone `rmcp` [`ServerHandler`] exposing generic MCP client-installer tools.
#[derive(Clone)]
pub struct McpInstallerServer {
    config: Arc<McpInstallerConfig>,
    env_override: Option<Arc<Env>>,
    tool_router: ToolRouter<Self>,
}

impl std::fmt::Debug for McpInstallerServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpInstallerServer")
            .field("server_name", &self.config.server_name)
            .field("entries", &self.config.entries.len())
            .field("mutation_policy", &self.config.mutation_policy)
            .finish()
    }
}

impl McpInstallerServer {
    /// Creates a read-only installer server directly from any `rmcp` [`ServerHandler`], deriving
    /// the server name, version, and managed [`Entry`] from `handler.get_info()`.
    ///
    /// # Errors
    /// Returns [`InstallError`] if the running executable path cannot be resolved.
    pub fn from_handler<H, I, S>(handler: &H, args: I) -> Result<Self, InstallError>
    where
        H: ServerHandler,
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let info = handler.get_info();
        let entry = for_server_config(&info)
            .args(args)
            .build_entries()?
            .into_iter()
            .next()
            .ok_or_else(|| InstallError::ConfigRead("missing primary entry".to_owned()))?;
        Ok(Self::new(
            McpInstallerConfig::new(info.server_info.name, info.server_info.version, vec![entry])
                .with_mutation_policy(MutationPolicy::ReadOnly),
        ))
    }

    /// Creates an installer server backed by the host environment.
    #[must_use]
    pub fn new(config: McpInstallerConfig) -> Self {
        Self {
            config: Arc::new(config),
            env_override: None,
            tool_router: Self::tool_router(),
        }
    }

    /// Creates an installer server bound to a custom [`Env`] (for hermetic tests).
    #[must_use]
    pub fn with_env(config: McpInstallerConfig, env: Env) -> Self {
        Self {
            config: Arc::new(config),
            env_override: Some(Arc::new(env)),
            tool_router: Self::tool_router(),
        }
    }

    /// Returns the configured [`ToolRouter`] so host `rmcp` servers can compose these tools.
    #[must_use]
    pub fn into_tool_router(self) -> ToolRouter<Self> {
        self.tool_router
    }

    fn resolve_env(&self) -> Result<Env, ErrorData> {
        match &self.env_override {
            Some(env) => Ok((**env).clone()),
            None => match Env::detect() {
                Ok(env) => Ok(env),
                Err(err) => Err(rpc_internal_error("environment detection failed", &err)),
            },
        }
    }

    fn parse_scope(raw: Option<&str>) -> Result<Scope, ErrorData> {
        match raw.unwrap_or("user") {
            "user" => Ok(Scope::User),
            "project" => Ok(Scope::Project),
            other => Err(ErrorData::invalid_params(
                format!("invalid scope `{other}`; expected `user` or `project`"),
                None,
            )),
        }
    }

    fn select_clients(ids: Option<&[String]>) -> Result<Vec<Client>, ErrorData> {
        match ids {
            None => Ok(Client::ALL.to_vec()),
            Some(list) => match parse_client_ids(list) {
                Ok(clients) => Ok(clients),
                Err(err) => Err(rpc_parse_clients_error(&err)),
            },
        }
    }

    fn run_task(
        &self,
        clients: &[String],
        scope_raw: Option<&str>,
        action: TaskAction,
        mode: TaskRunMode,
    ) -> Result<ApplyOutput, ErrorData> {
        let dry_run = mode == TaskRunMode::Preview;
        if !dry_run && self.config.mutation_policy == MutationPolicy::ReadOnly {
            return Err(ErrorData::invalid_request(
                "mutating MCP client configs is disabled on this server (MutationPolicy::ReadOnly); use mcp_install_preview or run the CLI",
                None,
            ));
        }
        let env = self.resolve_env()?;
        let scope = Self::parse_scope(scope_raw)?;
        let selected = Self::select_clients(Some(clients))?;
        let job = Job {
            env: &env,
            scope,
            dry_run,
        };
        let names: Vec<String> = self.config.entries.iter().map(|e| e.name.clone()).collect();
        let task = match action {
            TaskAction::Uninstall => Task::Uninstall { names: &names },
            TaskAction::InstallPreserve => Task::Install {
                entries: &self.config.entries,
                force: false,
            },
            TaskAction::InstallOverwrite => Task::Install {
                entries: &self.config.entries,
                force: true,
            },
        };
        let reports = selected
            .into_iter()
            .map(|client| report_to_dto(perform(&job, client, &task)))
            .collect();
        Ok(ApplyOutput { dry_run, reports })
    }

    async fn spawn_task(
        &self,
        params: ApplyParams,
        action: TaskAction,
        mode: TaskRunMode,
        error_context: &'static str,
    ) -> Result<Json<ApplyOutput>, ErrorData> {
        let this = self.clone();
        let clients = params.clients;
        let scope = params.scope;
        let output = match tokio::task::spawn_blocking(move || {
            this.run_task(&clients, scope.as_deref(), action, mode)
        })
        .await
        {
            Ok(res) => res?,
            Err(err) => return Err(rpc_internal_error(error_context, &err)),
        };
        Ok(Json(output))
    }
}

#[tool_router]
impl McpInstallerServer {
    /// Lists supported MCP clients, detection state, and resolved user-scope config paths.
    ///
    /// # Errors
    /// Returns [`ErrorData`] if detecting the host environment fails, `params.clients` contains
    /// an unknown client ID, or `params.category` is not a recognized client category.
    #[tool(
        name = "mcp_install_clients",
        description = "List all 28 supported MCP clients, whether each is detected on this machine, its config format, and its user-scope config path.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    pub async fn mcp_install_clients(
        &self,
        Parameters(params): Parameters<ClientsFilterParams>,
    ) -> Result<Json<ClientsOutput>, ErrorData> {
        let env = self.resolve_env()?;
        let mut selected = Self::select_clients(params.clients.as_deref())?;
        if let Some(cat_raw) = params.category.as_deref() {
            let cat = ClientCategory::from_id(cat_raw).ok_or_else(|| {
                ErrorData::invalid_params(
                    format!("unknown category `{cat_raw}`; expected ide, neovim, editor, extension, cli, terminal, or app"),
                    None,
                )
            })?;
            selected.retain(|c| c.category() == cat);
        }
        let clients = selected
            .into_iter()
            .map(|c| ClientInfoDto {
                id: c.id().to_owned(),
                title: c.title().to_owned(),
                category: c.category().as_str().to_owned(),
                format: kind_label(c.kind()).to_owned(),
                detected: c.detected(&env),
                user_path: c.user_path(&env).map(|p| p.display().to_string()),
                docs: c.docs().to_owned(),
            })
            .collect();
        Ok(Json(ClientsOutput { clients }))
    }

    /// Checks whether the managed MCP server entries are registered across clients.
    ///
    /// # Errors
    /// Returns [`ErrorData`] if detecting the host environment fails, `params.scope` is not
    /// `"user"` or `"project"`, `params.clients` contains an unknown client ID, or the blocking
    /// inspection task fails to join.
    #[tool(
        name = "mcp_install_status",
        description = "Inspect whether the managed MCP server entries are registered, drifted, or missing across selected MCP clients without modifying disk.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    pub async fn mcp_install_status(
        &self,
        Parameters(params): Parameters<ClientsFilterParams>,
    ) -> Result<Json<StatusOutput>, ErrorData> {
        let env = self.resolve_env()?;
        let scope = Self::parse_scope(params.scope.as_deref())?;
        let selected = Self::select_clients(params.clients.as_deref())?;
        let entries = self.config.entries.clone();
        let list: Vec<ClientStatus> = match tokio::task::spawn_blocking(move || {
            let job = Job {
                env: &env,
                scope,
                dry_run: true,
            };
            inspect_all(&job, &selected, &entries)
        })
        .await
        {
            Ok(list) => list,
            Err(err) => return Err(rpc_internal_error("status task failed", &err)),
        };
        let statuses = list
            .into_iter()
            .filter_map(|s| serde_json::to_value(s).ok())
            .collect();
        Ok(Json(StatusOutput { statuses }))
    }

    /// Renders a copy-paste configuration snippet or CLI command for one client.
    ///
    /// # Errors
    /// Returns [`ErrorData`] when `params.client` does not match any known [`Client`] ID.
    #[tool(
        name = "mcp_install_snippet",
        description = "Render a ready-to-paste JSON, TOML, YAML, or CLI snippet registering this MCP server with a chosen client.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    pub async fn mcp_install_snippet(
        &self,
        Parameters(params): Parameters<SnippetParams>,
    ) -> Result<Json<SnippetOutput>, ErrorData> {
        let client = Client::from_id(&params.client).ok_or_else(|| {
            ErrorData::invalid_params(format!("unknown MCP client `{}`", params.client), None)
        })?;
        let output = if params.include_extras.unwrap_or(false) {
            let mut entries = self.config.entries.clone();
            entries.extend(self.config.extra_entries.iter().cloned());
            build_snippet_output(client, &entries)
        } else {
            build_snippet_output(client, &self.config.entries)
        };
        Ok(Json(output))
    }

    /// Previews exact file edits or CLI commands without modifying disk.
    ///
    /// # Errors
    /// Returns [`ErrorData`] if detecting the host environment fails, `params.scope` is invalid,
    /// `params.clients` is empty or contains an unknown client ID, or the blocking preview task
    /// fails to join.
    #[tool(
        name = "mcp_install_preview",
        description = "Dry-run plan showing exact files, CLI commands, warnings, and manual snippets for installing this MCP server into selected clients.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    pub async fn mcp_install_preview(
        &self,
        Parameters(params): Parameters<ApplyParams>,
    ) -> Result<Json<ApplyOutput>, ErrorData> {
        let action = if params.force.unwrap_or(false) {
            TaskAction::InstallOverwrite
        } else {
            TaskAction::InstallPreserve
        };
        self.spawn_task(params, action, TaskRunMode::Preview, "preview task failed")
            .await
    }

    /// Installs the managed MCP server entries into selected clients (requires `AllowMutations`).
    ///
    /// # Errors
    /// Returns [`ErrorData`] when mutations are disabled by [`MutationPolicy::ReadOnly`], host
    /// environment detection fails, `params.scope` is invalid, `params.clients` is empty or
    /// contains an unknown client ID, or the blocking apply task fails to join.
    #[tool(
        name = "mcp_install_apply",
        description = "Register this MCP server with selected clients (requires MutationPolicy::AllowMutations).",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    pub async fn mcp_install_apply(
        &self,
        Parameters(params): Parameters<ApplyParams>,
    ) -> Result<Json<ApplyOutput>, ErrorData> {
        let action = if params.force.unwrap_or(false) {
            TaskAction::InstallOverwrite
        } else {
            TaskAction::InstallPreserve
        };
        self.spawn_task(params, action, TaskRunMode::Execute, "apply task failed")
            .await
    }

    /// Removes the managed MCP server entries from selected clients (requires `AllowMutations`).
    ///
    /// # Errors
    /// Returns [`ErrorData`] when mutations are disabled by [`MutationPolicy::ReadOnly`], host
    /// environment detection fails, `params.scope` is invalid, `params.clients` is empty or
    /// contains an unknown client ID, or the blocking removal task fails to join.
    #[tool(
        name = "mcp_install_remove",
        description = "Remove this MCP server registration from selected clients (requires MutationPolicy::AllowMutations).",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true
        )
    )]
    pub async fn mcp_install_remove(
        &self,
        Parameters(params): Parameters<ApplyParams>,
    ) -> Result<Json<ApplyOutput>, ErrorData> {
        self.spawn_task(
            params,
            TaskAction::Uninstall,
            TaskRunMode::Execute,
            "remove task failed",
        )
        .await
    }
}

fn rpc_parse_clients_error(err: &ParseClientIdsError) -> ErrorData {
    let data = match err {
        ParseClientIdsError::Empty => serde_json::json!({ "kind": "empty_clients" }),
        ParseClientIdsError::Unknown { unknown } => serde_json::json!({
            "kind": "unknown_clients",
            "unknown": unknown,
        }),
    };
    ErrorData::invalid_params(err.to_string(), Some(data))
}

fn rpc_internal_error(context: &str, err: &dyn std::error::Error) -> ErrorData {
    let mut chain = vec![err.to_string()];
    let mut current = err.source();
    while let Some(src) = current {
        chain.push(src.to_string());
        current = src.source();
    }
    ErrorData::internal_error(
        format!("{context}: {err}"),
        Some(serde_json::json!({ "error_chain": chain })),
    )
}

#[tool_handler]
impl ServerHandler for McpInstallerServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(
                self.config.server_name.as_str(),
                self.config.server_version.as_str(),
            ))
            .with_instructions(
                "Inspect MCP client configs, render snippets, preview installs, and (when enabled) apply or remove registrations.",
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::env::Os;

    #[tokio::test]
    async fn readonly_server_lists_clients_and_blocks_mutations() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let env = Env::rooted(dir.path(), Os::Mac);
        let impl_info = Implementation::new("demo/tool", "1.0.0");
        let entry =
            entry_from_implementation(&impl_info, "/bin/demo", vec!["mcp".into()], BTreeMap::new());
        assert_eq!(entry.name, "demo-tool");

        let server = McpInstallerServer::with_env(
            McpInstallerConfig::new("demo-installer", "0.1.0", vec![entry]),
            env,
        );
        let clients = server
            .mcp_install_clients(Parameters(ClientsFilterParams::default()))
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(clients.0.clients.len(), Client::ALL.len());

        let preview = server
            .mcp_install_preview(Parameters(ApplyParams {
                clients: vec!["cursor".into()],
                scope: Some("user".into()),
                force: Some(false),
            }))
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(preview.0.dry_run);
        assert_eq!(preview.0.reports.len(), 1);

        let denied = server
            .mcp_install_apply(Parameters(ApplyParams {
                clients: vec!["cursor".into()],
                scope: Some("user".into()),
                force: Some(false),
            }))
            .await;
        assert!(denied.is_err());
    }
}
