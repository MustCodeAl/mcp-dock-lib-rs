//! Wire-schema DTOs, report conversion helpers, and (`rmcp-client`) live stdio MCP probing and
//! full inspection for [`super::rmcp`].

#[cfg(feature = "rmcp-client")]
use std::time::Duration;

#[cfg(feature = "rmcp-client")]
use rmcp::service::{RoleClient, RunningService, ServiceExt};
#[cfg(feature = "rmcp-client")]
use rmcp::transport::TokioChildProcess;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
#[cfg(feature = "rmcp-client")]
use tokio::process::Command;

use crate::core::client::{Client, Kind};
use crate::core::entry::Entry;
#[cfg(feature = "rmcp-client")]
use crate::core::entry::LaunchSpec;
#[cfg(feature = "rmcp-client")]
use crate::core::error::InstallError;
use crate::core::report::{ClientReport, Preview, Problem, Status};
use crate::core::snippet::render_snippet;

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

pub(crate) const fn kind_label(kind: Kind) -> &'static str {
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

const fn status_label(status: Status) -> &'static str {
    match status {
        Status::Added => "added",
        Status::Replaced => "replaced",
        Status::Unchanged => "unchanged",
        Status::Conflict => "conflict",
        Status::Removed => "removed",
        Status::Absent => "absent",
    }
}

pub(crate) fn build_snippet_output(client: Client, entries: &[Entry]) -> SnippetOutput {
    SnippetOutput {
        client: client.id().to_owned(),
        snippet: render_snippet(client, entries),
    }
}

pub(crate) fn report_to_dto(report: ClientReport) -> ClientReportDto {
    ClientReportDto {
        client: report.client.id().to_owned(),
        location: report.location,
        entries: report
            .entries
            .into_iter()
            .map(|e| EntryReportDto {
                name: e.name,
                status: status_label(e.status).to_owned(),
            })
            .collect(),
        problem: report.problem.map(|p| match p {
            Problem::Refused { reason, .. } | Problem::Failed(reason) => reason,
        }),
        previews: report
            .preview
            .into_iter()
            .map(|p| match p {
                Preview::Snippet { heading, text } => format!("{heading}\n{text}"),
                Preview::Command(cmd) => cmd,
            })
            .collect(),
        warnings: report.warnings,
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

#[cfg(feature = "rmcp-client")]
struct ConnectedServer {
    client: RunningService<RoleClient, ()>,
    server_name: String,
    server_version: String,
    instructions: Option<String>,
}

#[cfg(feature = "rmcp-client")]
async fn connect_stdio_client(
    spec: &LaunchSpec,
    timeout: Duration,
) -> Result<ConnectedServer, InstallError> {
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
    Ok(ConnectedServer {
        client,
        server_name,
        server_version,
        instructions,
    })
}

#[cfg(feature = "rmcp-client")]
async fn list_tool_names(
    client: &RunningService<RoleClient, ()>,
    command: &str,
    timeout: Duration,
) -> Result<Vec<String>, InstallError> {
    let listed = tokio::time::timeout(timeout, client.list_all_tools())
        .await
        .map_err(|source| InstallError::External {
            context: format!("tools/list timed out for `{command}`"),
            source: Box::new(source),
        })?
        .map_err(|source| InstallError::External {
            context: format!("tools/list failed for `{command}`"),
            source: Box::new(source),
        })?;
    Ok(listed.into_iter().map(|t| t.name.into_owned()).collect())
}

/// Spawns `spec` over stdio using `rmcp::transport::TokioChildProcess`, completes the MCP
/// `initialize` handshake, calls `list_tools`, and shuts down cleanly.
///
/// # Errors
/// Returns [`InstallError::CommandSpawn`] if launching the child process fails, or
/// [`InstallError::External`] if the handshake or `tools/list` fails or times out.
#[cfg(feature = "rmcp-client")]
pub async fn probe_spec(
    spec: &LaunchSpec,
    timeout: Duration,
) -> Result<ProbeOutcome, InstallError> {
    let conn = connect_stdio_client(spec, timeout).await?;
    let tools = list_tool_names(&conn.client, &spec.command, timeout).await?;
    if let Err(error) = conn.client.cancel().await {
        tracing::debug!(%error, command = %spec.command, "MCP probe cancel returned error during shutdown");
    }
    Ok(ProbeOutcome {
        entry: String::new(),
        server_name: conn.server_name,
        server_version: conn.server_version,
        tools,
    })
}

/// Probes `entry` via [`probe_spec`] and populates [`ProbeOutcome::entry`].
///
/// # Errors
/// Propagates any error returned by [`probe_spec`].
#[cfg(feature = "rmcp-client")]
pub async fn probe_entry(entry: &Entry, timeout: Duration) -> Result<ProbeOutcome, InstallError> {
    let mut outcome = probe_spec(&entry.spec, timeout).await?;
    outcome.entry.clone_from(&entry.name);
    Ok(outcome)
}

/// Spawns `entry` over stdio, completes the MCP `initialize` handshake, and queries tools,
/// resources, and prompts (library-level MCP Inspector).
///
/// # Errors
/// Returns [`InstallError`] if spawning, handshaking, or `tools/list` fails or times out.
#[cfg(feature = "rmcp-client")]
pub async fn inspect_entry(
    entry: &Entry,
    timeout: Duration,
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
    timeout: Duration,
) -> Result<InspectionOutcome, InstallError> {
    let conn = connect_stdio_client(spec, timeout).await?;
    let tools = list_tool_names(&conn.client, &spec.command, timeout).await?;
    let resources = match tokio::time::timeout(timeout, conn.client.list_all_resources()).await {
        Ok(Ok(list)) => list.into_iter().map(|r| r.uri).collect(),
        Ok(Err(error)) => {
            tracing::debug!(%error, command = %spec.command, "resources/list unavailable");
            Vec::new()
        }
        Err(_) => Vec::new(),
    };
    let prompts = match tokio::time::timeout(timeout, conn.client.list_all_prompts()).await {
        Ok(Ok(list)) => list.into_iter().map(|p| p.name).collect(),
        Ok(Err(error)) => {
            tracing::debug!(%error, command = %spec.command, "prompts/list unavailable");
            Vec::new()
        }
        Err(_) => Vec::new(),
    };
    if let Err(error) = conn.client.cancel().await {
        tracing::debug!(%error, command = %spec.command, "MCP inspect cancel returned error");
    }
    Ok(InspectionOutcome {
        entry: String::new(),
        server_name: conn.server_name,
        server_version: conn.server_version,
        instructions: conn.instructions,
        tools,
        resources,
        prompts,
    })
}
