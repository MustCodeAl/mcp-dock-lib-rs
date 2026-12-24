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
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::apply::{Job, Scope, Task, perform};
use crate::client::{Client, Kind, parse_client_ids};
use crate::dock::{Dock, sanitize_name};
use crate::entry::{Entry, LaunchSpec};
use crate::env::{Env, registration_binary};
use crate::error::InstallError;
use crate::report::{ClientReport, Preview, Problem, Status};
use crate::snippet::render_snippet;
use crate::status::{ClientStatus, inspect_all};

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
    Dock::new(implementation.name.clone())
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
    sanitize_name(raw)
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

/// Parameters filtering target MCP clients and scope.
#[derive(Clone, Debug, Default, Deserialize, JsonSchema)]
pub struct ClientsFilterParams {
    /// Optional client IDs (e.g. `["cursor", "jetbrains", "mcphub-nvim", "raycast"]`). Omit for all clients.
    pub clients: Option<Vec<String>>,
    /// Optional client category filter (`ide`, `neovim`, `editor`, `extension`, `cli`, `app`).
    pub category: Option<String>,
    /// Configuration scope: `"user"` (default) or `"project"`.
    pub scope: Option<String>,
}

/// Parameters for `mcp_install_snippet`.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub struct SnippetParams {
    /// Target client identifier (e.g. `"cursor"`, `"codex"`, `"antigravity"`, `"raycast"`).
    pub client: String,
    /// Include configured companion entries alongside the primary entries.
    pub include_extras: Option<bool>,
}

/// Parameters for `mcp_install_preview`, `mcp_install_apply`, and `mcp_install_remove`.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub struct ApplyParams {
    /// Target client IDs (e.g. `["cursor", "antigravity"]`).
    pub clients: Vec<String>,
    /// Configuration scope: `"user"` (default) or `"project"`.
    pub scope: Option<String>,
    /// Overwrite conflicting entries with the same name (`false` by default).
    pub force: Option<bool>,
}

/// Serializable metadata for one supported MCP client.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct ClientInfoDto {
    /// Stable client ID passed to `--client` or tool parameters.
    pub id: String,
    /// Human-readable display name.
    pub title: String,
    /// Client category (`ide`, `neovim`, `editor`, `extension`, `cli`, `app`).
    pub category: String,
    /// Storage backend format (`json`, `claude-cli`, `codex`, `toml`, `toml-array`, `yaml`).
    pub format: String,
    /// Whether this client is detected on the current machine.
    pub detected: bool,
    /// Resolved user-scope config path when supported on this OS.
    pub user_path: Option<String>,
    /// Official client MCP documentation URL.
    pub docs: String,
}

/// Output of `mcp_install_clients`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct ClientsOutput {
    /// All matching supported clients.
    pub clients: Vec<ClientInfoDto>,
}

/// Output of `mcp_install_status`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct StatusOutput {
    /// Serialized per-client registration inspection results.
    pub statuses: Vec<serde_json::Value>,
}

/// Output of `mcp_install_snippet`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct SnippetOutput {
    /// Target client identifier.
    pub client: String,
    /// Ready-to-paste configuration snippet or CLI command sequence.
    pub snippet: String,
}

/// Serializable summary of one entry action inside a report.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct EntryReportDto {
    /// Server entry name.
    pub name: String,
    /// Outcome status (`added`, `replaced`, `unchanged`, `conflict`, `removed`, `absent`).
    pub status: String,
}

/// Serializable summary of one client install/preview/remove outcome.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct ClientReportDto {
    /// Client ID.
    pub client: String,
    /// Target config location when resolved.
    pub location: String,
    /// Per-entry outcomes.
    pub entries: Vec<EntryReportDto>,
    /// Refusal or failure reason, when present.
    pub problem: Option<String>,
    /// Dry-run previews (commands or snippets).
    pub previews: Vec<String>,
    /// Informational warnings (e.g. Raycast import step or Claude Desktop restart notice).
    pub warnings: Vec<String>,
}

/// Output of `mcp_install_preview`, `mcp_install_apply`, and `mcp_install_remove`.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct ApplyOutput {
    /// Whether this call ran without modifying disk.
    pub dry_run: bool,
    /// Per-client outcome reports.
    pub reports: Vec<ClientReportDto>,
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
        let name = info.server_info.name.clone();
        let version = info.server_info.version.clone();
        let entry = for_server_config(&info)
            .args(args)
            .build_entries()?
            .into_iter()
            .next()
            .ok_or_else(|| InstallError::ConfigRead("missing primary entry".to_owned()))?;
        Ok(Self::new(
            McpInstallerConfig::new(name, version, vec![entry])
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
            Some(list) => {
                parse_client_ids(list).map_err(|msg| ErrorData::invalid_params(msg, None))
            }
        }
    }

    fn run_task(
        &self,
        clients: &[String],
        scope_raw: Option<&str>,
        force: bool,
        dry_run: bool,
        remove: bool,
    ) -> Result<ApplyOutput, ErrorData> {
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
        let task = if remove {
            Task::Uninstall { names: &names }
        } else {
            Task::Install {
                entries: &self.config.entries,
                force,
            }
        };
        let reports = selected
            .into_iter()
            .map(|client| report_to_dto(&perform(&job, client, &task)))
            .collect();
        Ok(ApplyOutput { dry_run, reports })
    }
}

#[tool_router]
impl McpInstallerServer {
    /// Lists supported MCP clients, detection state, and resolved user-scope config paths.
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
            let cat = crate::client::ClientCategory::from_id(cat_raw).ok_or_else(|| {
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
        let mut entries = self.config.entries.clone();
        if params.include_extras.unwrap_or(false) {
            entries.extend(self.config.extra_entries.iter().cloned());
        }
        Ok(Json(SnippetOutput {
            client: client.id().to_owned(),
            snippet: render_snippet(client, &entries),
        }))
    }

    /// Previews exact file edits or CLI commands without modifying disk.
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
        let this = self.clone();
        let clients = params.clients;
        let scope = params.scope;
        let force = params.force.unwrap_or(false);
        let output = match tokio::task::spawn_blocking(move || {
            this.run_task(
                &clients,
                scope.as_deref(),
                force,
                /* dry_run = */ true,
                /* remove = */ false,
            )
        })
        .await
        {
            Ok(res) => res?,
            Err(err) => return Err(rpc_internal_error("preview task failed", &err)),
        };
        Ok(Json(output))
    }

    /// Installs the managed MCP server entries into selected clients (requires `AllowMutations`).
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
        let this = self.clone();
        let clients = params.clients;
        let scope = params.scope;
        let force = params.force.unwrap_or(false);
        let output = match tokio::task::spawn_blocking(move || {
            this.run_task(
                &clients,
                scope.as_deref(),
                force,
                /* dry_run = */ false,
                /* remove = */ false,
            )
        })
        .await
        {
            Ok(res) => res?,
            Err(err) => return Err(rpc_internal_error("apply task failed", &err)),
        };
        Ok(Json(output))
    }

    /// Removes the managed MCP server entries from selected clients (requires `AllowMutations`).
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
        let this = self.clone();
        let clients = params.clients;
        let scope = params.scope;
        let output = match tokio::task::spawn_blocking(move || {
            this.run_task(
                &clients,
                scope.as_deref(),
                /* force = */ false,
                /* dry_run = */ false,
                /* remove = */ true,
            )
        })
        .await
        {
            Ok(res) => res?,
            Err(err) => return Err(rpc_internal_error("remove task failed", &err)),
        };
        Ok(Json(output))
    }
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
                self.config.server_name.clone(),
                self.config.server_version.clone(),
            ))
            .with_instructions(
                "Inspect MCP client configs, render snippets, preview installs, and (when enabled) apply or remove registrations.",
            )
    }
}

fn kind_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Json => "json",
        Kind::ClaudeCli => "claude-cli",
        Kind::Codex => "codex",
        Kind::Toml => "toml",
        Kind::TomlArray => "toml-array",
        Kind::Yaml => "yaml",
        Kind::GooseYaml => "goose-yaml",
    }
}

fn status_label(status: Status) -> &'static str {
    match status {
        Status::Added => "added",
        Status::Replaced => "replaced",
        Status::Unchanged => "unchanged",
        Status::Conflict => "conflict",
        Status::Removed => "removed",
        Status::Absent => "absent",
    }
}

fn report_to_dto(report: &ClientReport) -> ClientReportDto {
    ClientReportDto {
        client: report.client.id().to_owned(),
        location: report.location.clone(),
        entries: report
            .entries
            .iter()
            .map(|e| EntryReportDto {
                name: e.name.clone(),
                status: status_label(e.status).to_owned(),
            })
            .collect(),
        problem: report.problem.as_ref().map(|p| match p {
            Problem::Refused { reason, .. } | Problem::Failed(reason) => reason.clone(),
        }),
        previews: report
            .preview
            .iter()
            .map(|p| match p {
                Preview::Snippet { heading, text } => format!("{heading}\n{text}"),
                Preview::Command(cmd) => cmd.clone(),
            })
            .collect(),
        warnings: report.warnings.clone(),
    }
}

/// Outcome of probing a registered stdio MCP server using `rmcp`'s `TokioChildProcess`.
#[cfg(feature = "rmcp-client")]
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct ProbeOutcome {
    /// Entry name probed (empty when probing a bare [`LaunchSpec`]).
    pub entry: String,
    /// Server name returned by the MCP `initialize` handshake.
    pub server_name: String,
    /// Server version returned by the MCP `initialize` handshake.
    pub server_version: String,
    /// Tool names advertised by `tools/list`.
    pub tools: Vec<String>,
}

/// Spawns `spec` over stdio using `rmcp::transport::TokioChildProcess`, completes the MCP
/// `initialize` handshake, calls `list_tools`, and shuts down cleanly.
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if spawning, handshake, tool listing, or timeout fails.
#[cfg(feature = "rmcp-client")]
pub async fn probe_spec(
    spec: &LaunchSpec,
    timeout: std::time::Duration,
) -> Result<ProbeOutcome, InstallError> {
    use rmcp::service::ServiceExt;
    use rmcp::transport::TokioChildProcess;
    use tokio::process::Command;

    let mut command = Command::new(&spec.command);
    command.args(&spec.args);
    for (k, v) in &spec.env {
        command.env(k, v);
    }
    let transport =
        TokioChildProcess::new(command).map_err(|source| InstallError::CommandSpawn {
            command: spec.command.clone(),
            source,
        })?;
    let client = tokio::time::timeout(timeout, ().serve(transport))
        .await
        .map_err(|source| InstallError::External {
            context: format!("MCP handshake timed out for `{}`", spec.command),
            source: Box::new(source),
        })?
        .map_err(|source| InstallError::External {
            context: format!("MCP handshake failed for `{}`", spec.command),
            source: Box::new(source),
        })?;
    let info = client.peer_info();
    let server_name = info
        .as_deref()
        .and_then(|i| i.server_info.as_ref())
        .map(|s| s.name.clone())
        .unwrap_or_default();
    let server_version = info
        .as_deref()
        .and_then(|i| i.server_info.as_ref())
        .map(|s| s.version.clone())
        .unwrap_or_default();
    let listed = tokio::time::timeout(timeout, client.list_all_tools())
        .await
        .map_err(|source| InstallError::External {
            context: format!("tools/list timed out for `{}`", spec.command),
            source: Box::new(source),
        })?
        .map_err(|source| InstallError::External {
            context: format!("tools/list failed for `{}`", spec.command),
            source: Box::new(source),
        })?;
    let tools = listed.into_iter().map(|t| t.name.into_owned()).collect();
    if let Err(error) = client.cancel().await {
        tracing::debug!(%error, command = %spec.command, "MCP probe cancel returned error during shutdown");
    }
    Ok(ProbeOutcome {
        entry: String::new(),
        server_name,
        server_version,
        tools,
    })
}

/// Complete live MCP inspection report (`initialize`, `tools/list`, `resources/list`, `prompts/list`).
#[cfg(feature = "rmcp-client")]
#[derive(Clone, Debug, Serialize)]
pub struct InspectionOutcome {
    /// Entry name being inspected (empty when invoked via [`inspect_spec`]).
    pub entry: String,
    /// Server name reported during `initialize`.
    pub server_name: String,
    /// Server version reported during `initialize`.
    pub server_version: String,
    /// Optional server instructions advertised during `initialize`.
    pub instructions: Option<String>,
    /// Tool names advertised by `tools/list`.
    pub tools: Vec<String>,
    /// Resource URIs advertised by `resources/list` (empty if unsupported).
    pub resources: Vec<String>,
    /// Prompt names advertised by `prompts/list` (empty if unsupported).
    pub prompts: Vec<String>,
}

/// Spawns `entry` over stdio, completes the MCP `initialize` handshake, and queries tools,
/// resources, and prompts (library-level MCP Inspector).
///
/// # Errors
/// Returns [`InstallError`] if spawning, handshaking, or `tools/list` fails or times out.
#[cfg(feature = "rmcp-client")]
pub async fn inspect_entry(
    entry: &Entry,
    timeout: std::time::Duration,
) -> Result<InspectionOutcome, InstallError> {
    let mut out = inspect_spec(&entry.spec, timeout).await?;
    out.entry.clone_from(&entry.name);
    Ok(out)
}

/// Spawns `spec` over stdio and inspects its advertised tools, resources, and prompts.
///
/// # Errors
/// Returns [`InstallError`] if spawning, handshaking, or `tools/list` fails or times out.
#[cfg(feature = "rmcp-client")]
pub async fn inspect_spec(
    spec: &LaunchSpec,
    timeout: std::time::Duration,
) -> Result<InspectionOutcome, InstallError> {
    use rmcp::service::ServiceExt;
    use rmcp::transport::TokioChildProcess;
    use tokio::process::Command;

    let mut command = Command::new(&spec.command);
    command.args(&spec.args);
    for (k, v) in &spec.env {
        command.env(k, v);
    }
    let transport =
        TokioChildProcess::new(command).map_err(|source| InstallError::CommandSpawn {
            command: spec.command.clone(),
            source,
        })?;
    let client = tokio::time::timeout(timeout, ().serve(transport))
        .await
        .map_err(|source| InstallError::External {
            context: format!("MCP handshake timed out for `{}`", spec.command),
            source: Box::new(source),
        })?
        .map_err(|source| InstallError::External {
            context: format!("MCP handshake failed for `{}`", spec.command),
            source: Box::new(source),
        })?;
    let info = client.peer_info();
    let server_name = info
        .as_deref()
        .and_then(|i| i.server_info.as_ref())
        .map(|s| s.name.clone())
        .unwrap_or_default();
    let server_version = info
        .as_deref()
        .and_then(|i| i.server_info.as_ref())
        .map(|s| s.version.clone())
        .unwrap_or_default();
    let instructions = info.as_deref().and_then(|i| i.instructions.clone());
    let tools = tokio::time::timeout(timeout, client.list_all_tools())
        .await
        .map_err(|source| InstallError::External {
            context: format!("tools/list timed out for `{}`", spec.command),
            source: Box::new(source),
        })?
        .map_err(|source| InstallError::External {
            context: format!("tools/list failed for `{}`", spec.command),
            source: Box::new(source),
        })?
        .into_iter()
        .map(|t| t.name.into_owned())
        .collect();
    let resources = match tokio::time::timeout(timeout, client.list_all_resources()).await {
        Ok(Ok(list)) => list.into_iter().map(|r| r.uri).collect(),
        Ok(Err(error)) => {
            tracing::debug!(%error, command = %spec.command, "resources/list unavailable");
            Vec::new()
        }
        Err(_) => Vec::new(),
    };
    let prompts = match tokio::time::timeout(timeout, client.list_all_prompts()).await {
        Ok(Ok(list)) => list.into_iter().map(|p| p.name).collect(),
        Ok(Err(error)) => {
            tracing::debug!(%error, command = %spec.command, "prompts/list unavailable");
            Vec::new()
        }
        Err(_) => Vec::new(),
    };
    if let Err(error) = client.cancel().await {
        tracing::debug!(%error, command = %spec.command, "MCP inspect cancel returned error");
    }
    Ok(InspectionOutcome {
        entry: String::new(),
        server_name,
        server_version,
        instructions,
        tools,
        resources,
        prompts,
    })
}

/// Probes `entry` via [`probe_spec`] and populates [`ProbeOutcome::entry`].
///
/// # Errors
/// Propagates any error returned by [`probe_spec`].
#[cfg(feature = "rmcp-client")]
pub async fn probe_entry(
    entry: &Entry,
    timeout: std::time::Duration,
) -> Result<ProbeOutcome, InstallError> {
    let mut outcome = probe_spec(&entry.spec, timeout).await?;
    outcome.entry.clone_from(&entry.name);
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::env::Os;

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
