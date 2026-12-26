//! Selectable install methods, server types, and MCP transport protocols.
//!
//! Lets callers explicitly choose:
//! - **How to install** ([`InstallMethod`]): `Auto`, `Cli`, `File`, or `Snippet`.
//! - **What type of server** ([`ServerKind`]): `LocalBinary`, `PackageRunner`, `RemoteUrl`, or `Container`.
//! - **Which protocol** ([`Protocol`]): `Stdio`, `StreamableHttp`, `Sse`, or `Docker`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::apply::{Job, Scope, Task, perform};
use crate::client::{Client, Kind};
use crate::docker::{DockerServerSpec, install_docker_server};
use crate::entry::{Entry, LaunchSpec};
use crate::env::Env;
use crate::error::InstallError;
use crate::external::quote;
use crate::fsx::{self, DryRunMode};
use crate::report::{ClientReport, EntryReport, Preview, Problem, Status};
use crate::snippet::render_snippet;

/// How an MCP server registration should be applied to a client.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InstallMethod {
    /// Use the client's native CLI when available, otherwise edit its config file safely.
    #[default]
    Auto,
    /// Require the client's native CLI command (e.g. `claude mcp`, `codex mcp`, `docker mcp`).
    Cli,
    /// Edit the client's JSON/TOML/YAML configuration file directly (refuses JSONC with comments).
    File,
    /// Never modify disk or invoke CLIs; return a copy-paste snippet or command preview only.
    Snippet,
    /// Upgrade only already-registered entries in place, preserving existing args and env.
    Upgrade,
}

/// High-level category of the MCP server being installed.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ServerKind {
    /// A compiled binary or local script on disk (e.g. `/opt/bin/sbrs-mcp`).
    LocalBinary,
    /// A package-runner invocation (`npx`, `uvx`, `bunx`, `cargo run`).
    PackageRunner,
    /// A remote HTTP/HTTPS MCP endpoint (`streamable-http` or `sse`).
    RemoteUrl,
    /// A containerized server managed via Docker MCP Toolkit.
    Container,
}

/// Wire transport protocol configured for an MCP server entry.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Protocol {
    /// Standard input/output subprocess transport.
    Stdio,
    /// MCP Streamable HTTP transport (`2025+`).
    StreamableHttp,
    /// Legacy HTTP Server-Sent Events (SSE) transport.
    Sse,
    /// WebSocket (`ws://` or `wss://`) transport.
    WebSocket,
    /// Docker MCP Toolkit / Gateway containerized server YAML.
    Docker,
}

/// Complete, protocol-aware server specification supporting stdio, Streamable HTTP, SSE, and Docker.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ServerTarget {
    /// Local stdio subprocess (binary or package runner).
    Stdio {
        /// Server category (`LocalBinary` or `PackageRunner`).
        kind: ServerKind,
        /// Subprocess launch specification.
        spec: LaunchSpec,
    },
    /// Remote Streamable HTTP endpoint.
    StreamableHttp {
        /// Endpoint URL (e.g. `http://127.0.0.1:8931/mcp`).
        url: String,
        /// Optional HTTP headers (e.g. `Authorization`).
        headers: BTreeMap<String, String>,
    },
    /// Legacy HTTP SSE endpoint.
    Sse {
        /// Endpoint URL (e.g. `http://127.0.0.1:8931/sse`).
        url: String,
        /// Optional HTTP headers.
        headers: BTreeMap<String, String>,
    },
    /// WebSocket MCP endpoint (`ws://` or `wss://`).
    WebSocket {
        /// Endpoint URL (e.g. `ws://127.0.0.1:8931/ws`).
        url: String,
        /// Optional upgrade headers.
        headers: BTreeMap<String, String>,
    },
    /// Container image for Docker MCP Toolkit.
    Docker {
        /// Container specification.
        spec: DockerServerSpec,
        /// Docker MCP catalog name (defaults to `"local"`).
        catalog: String,
    },
}

impl ServerTarget {
    /// Creates a local binary stdio target.
    #[must_use]
    pub fn local_binary<I, S>(command: impl Into<String>, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self::Stdio {
            kind: ServerKind::LocalBinary,
            spec: LaunchSpec {
                command: command.into(),
                args: args.into_iter().map(Into::into).collect(),
                env: BTreeMap::new(),
            },
        }
    }

    /// Creates an `npx` package-runner stdio target.
    #[must_use]
    pub fn npx<I, S>(package: impl Into<String>, extra_args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut args = vec!["-y".to_owned(), package.into()];
        args.extend(extra_args.into_iter().map(Into::into));
        Self::Stdio {
            kind: ServerKind::PackageRunner,
            spec: LaunchSpec {
                command: "npx".to_owned(),
                args,
                env: BTreeMap::new(),
            },
        }
    }

    /// Creates a `uvx` package-runner stdio target.
    #[must_use]
    pub fn uvx<I, S>(package: impl Into<String>, extra_args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut args = vec![package.into()];
        args.extend(extra_args.into_iter().map(Into::into));
        Self::Stdio {
            kind: ServerKind::PackageRunner,
            spec: LaunchSpec {
                command: "uvx".to_owned(),
                args,
                env: BTreeMap::new(),
            },
        }
    }

    /// Creates a remote Streamable HTTP MCP target for an explicit `host`, `port`, and `path`.
    #[must_use]
    pub fn streamable_http_port(host: &str, port: u16, path: &str) -> Self {
        let normalized = if path.starts_with('/') {
            path.to_owned()
        } else {
            format!("/{path}")
        };
        Self::streamable_http(format!("http://{host}:{port}{normalized}"))
    }

    /// Creates a remote Streamable HTTP MCP target.
    #[must_use]
    pub fn streamable_http(url: impl Into<String>) -> Self {
        Self::StreamableHttp {
            url: url.into(),
            headers: BTreeMap::new(),
        }
    }

    /// Creates a legacy HTTP SSE MCP target for an explicit `host`, `port`, and `path`.
    #[must_use]
    pub fn sse_port(host: &str, port: u16, path: &str) -> Self {
        let normalized = if path.starts_with('/') {
            path.to_owned()
        } else {
            format!("/{path}")
        };
        Self::sse(format!("http://{host}:{port}{normalized}"))
    }

    /// Creates a legacy HTTP SSE MCP target.
    #[must_use]
    pub fn sse(url: impl Into<String>) -> Self {
        Self::Sse {
            url: url.into(),
            headers: BTreeMap::new(),
        }
    }

    /// Creates a WebSocket MCP target (`ws://` or `wss://`).
    #[must_use]
    pub fn websocket(url: impl Into<String>) -> Self {
        Self::WebSocket {
            url: url.into(),
            headers: BTreeMap::new(),
        }
    }

    /// Creates a WebSocket MCP target for an explicit `host`, `port`, and `path`.
    #[must_use]
    pub fn websocket_port(host: &str, port: u16, path: &str) -> Self {
        let normalized = if path.starts_with('/') {
            path.to_owned()
        } else {
            format!("/{path}")
        };
        Self::websocket(format!("ws://{host}:{port}{normalized}"))
    }

    /// Adds one environment variable to a stdio or Docker target.
    #[must_use]
    pub fn with_env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        match &mut self {
            Self::Stdio { spec, .. } => {
                spec.env.insert(key.into(), value.into());
            }
            Self::Docker { spec, .. } => {
                spec.env.insert(key.into(), value.into());
            }
            Self::StreamableHttp { .. } | Self::Sse { .. } | Self::WebSocket { .. } => {}
        }
        self
    }

    /// Appends one argument to a stdio or Docker target.
    #[must_use]
    pub fn with_arg(mut self, arg: impl Into<String>) -> Self {
        match &mut self {
            Self::Stdio { spec, .. } => spec.args.push(arg.into()),
            Self::Docker { spec, .. } => spec.args.push(arg.into()),
            Self::StreamableHttp { .. } | Self::Sse { .. } | Self::WebSocket { .. } => {}
        }
        self
    }

    /// Parses `KEY=VALUE` strings into a sorted environment variable map.
    ///
    /// # Errors
    /// Returns [`InstallError::ConfigRead`] if any item does not contain `=` or has an empty key.
    pub fn parse_env_pairs(pairs: &[String]) -> Result<BTreeMap<String, String>, InstallError> {
        let mut map = BTreeMap::new();
        for raw in pairs {
            let Some((k, v)) = raw.split_once('=') else {
                return Err(InstallError::ConfigRead(format!(
                    "invalid env entry `{raw}`; expected KEY=VALUE"
                )));
            };
            if k.is_empty() {
                return Err(InstallError::ConfigRead(format!(
                    "invalid env entry `{raw}`; key cannot be empty"
                )));
            }
            map.insert(k.to_owned(), v.to_owned());
        }
        Ok(map)
    }

    /// Adds an HTTP header to a remote `StreamableHttp` or `Sse` target.
    #[must_use]
    pub fn with_header(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        if let Self::StreamableHttp { headers, .. }
        | Self::Sse { headers, .. }
        | Self::WebSocket { headers, .. } = &mut self
        {
            headers.insert(key.into(), value.into());
        }
        self
    }

    /// Replaces the port in a remote `StreamableHttp` or `Sse` URL.
    #[must_use]
    pub fn with_port(mut self, port: u16) -> Self {
        if let Self::StreamableHttp { url, .. }
        | Self::Sse { url, .. }
        | Self::WebSocket { url, .. } = &mut self
            && let Some(scheme_end) = url.find("://")
        {
            let rest = &url[scheme_end + 3..];
            let (authority, path) = match rest.find('/') {
                Some(idx) => (&rest[..idx], &rest[idx..]),
                None => (rest, ""),
            };
            let host = authority.rsplit_once(':').map_or(authority, |(h, p)| {
                if p.chars().all(|c| c.is_ascii_digit()) {
                    h
                } else {
                    authority
                }
            });
            *url = format!("{}://{host}:{port}{path}", &url[..scheme_end]);
        }
        self
    }

    /// Creates a Docker MCP Toolkit container target.
    #[must_use]
    pub fn docker(spec: DockerServerSpec, catalog: impl Into<String>) -> Self {
        Self::Docker {
            spec,
            catalog: catalog.into(),
        }
    }

    /// Returns the wire [`Protocol`] used by this target.
    #[must_use]
    pub const fn protocol(&self) -> Protocol {
        match self {
            Self::Stdio { .. } => Protocol::Stdio,
            Self::StreamableHttp { .. } => Protocol::StreamableHttp,
            Self::Sse { .. } => Protocol::Sse,
            Self::WebSocket { .. } => Protocol::WebSocket,
            Self::Docker { .. } => Protocol::Docker,
        }
    }

    /// Returns the high-level [`ServerKind`] of this target.
    #[must_use]
    pub const fn server_kind(&self) -> ServerKind {
        match self {
            Self::Stdio { kind, .. } => *kind,
            Self::StreamableHttp { .. } | Self::Sse { .. } | Self::WebSocket { .. } => {
                ServerKind::RemoteUrl
            }
            Self::Docker { .. } => ServerKind::Container,
        }
    }

    /// Renders a copy-paste JSON object entry for remote HTTP/SSE/WS protocols.
    #[must_use]
    pub fn to_remote_json(&self) -> Option<Value> {
        let (transport, url, headers) = match self {
            Self::StreamableHttp { url, headers } => ("http", url, headers),
            Self::Sse { url, headers } => ("sse", url, headers),
            Self::WebSocket { url, headers } => ("ws", url, headers),
            Self::Stdio { .. } | Self::Docker { .. } => return None,
        };
        let mut obj = Map::new();
        obj.insert("type".to_owned(), json!(transport));
        obj.insert("url".to_owned(), json!(url));
        if !headers.is_empty() {
            obj.insert("headers".to_owned(), json!(headers));
        }
        Some(Value::Object(obj))
    }

    /// Renders a client-aware remote JSON entry (e.g. `serverUrl` for Google Antigravity).
    #[must_use]
    pub fn to_remote_json_for(&self, client: Client) -> Option<Value> {
        if client != Client::Antigravity {
            return self.to_remote_json();
        }
        let (url, headers) = match self {
            Self::StreamableHttp { url, headers }
            | Self::Sse { url, headers }
            | Self::WebSocket { url, headers } => (url, headers),
            Self::Stdio { .. } | Self::Docker { .. } => return None,
        };
        let mut obj = Map::new();
        obj.insert("serverUrl".to_owned(), json!(url));
        if !headers.is_empty() {
            obj.insert("headers".to_owned(), json!(headers));
        }
        Some(Value::Object(obj))
    }

    /// Renders a copy-paste snippet for `client` under `name` covering any [`Protocol`].
    #[must_use]
    pub fn render_snippet(&self, client: Client, name: &str) -> String {
        match self {
            Self::Stdio { spec, .. } => render_snippet(
                client,
                &[Entry {
                    name: name.to_owned(),
                    spec: spec.clone(),
                }],
            ),
            Self::Docker { spec, catalog } => format!(
                "# Save to ~/.docker/mcp/servers/{}.yaml and run:\n# docker mcp catalog add {catalog} {} ~/.docker/mcp/servers/{}.yaml\n{}",
                spec.name,
                spec.name,
                spec.name,
                crate::docker::render_docker_yaml(spec)
            ),
            Self::StreamableHttp { url, headers }
            | Self::Sse { url, headers }
            | Self::WebSocket { url, headers } => {
                let transport = match self {
                    Self::StreamableHttp { .. } => "http",
                    Self::WebSocket { .. } => "ws",
                    _ => "sse",
                };
                match client.kind() {
                    Kind::ClaudeCli => {
                        let mut cmd = format!(
                            "claude mcp add --transport {transport} {} {}",
                            quote(name),
                            quote(url)
                        );
                        for (k, v) in headers {
                            cmd.push_str(&format!(" --header {}", quote(&format!("{k}: {v}"))));
                        }
                        format!("{cmd}\n")
                    }
                    Kind::Codex | Kind::Toml => {
                        format!("[mcp_servers.{name}]\nurl = \"{url}\"\n")
                    }
                    Kind::TomlArray => {
                        format!("[[mcp_servers]]\nname = \"{name}\"\nurl = \"{url}\"\n")
                    }
                    Kind::Yaml => {
                        format!("mcp_servers:\n  {name}:\n    url: \"{url}\"\n")
                    }
                    Kind::GooseYaml => {
                        format!(
                            "extensions:\n  {name}:\n    name: \"{name}\"\n    enabled: true\n    type: streamable_http\n    uri: \"{url}\"\n"
                        )
                    }
                    Kind::Json => {
                        let key = client.layout().map_or("mcpServers", |l| l.key);
                        let payload = self
                            .to_remote_json_for(client)
                            .unwrap_or_else(|| json!({ "url": url }));
                        let mut root = Map::new();
                        let mut servers = Map::new();
                        servers.insert(name.to_owned(), payload);
                        root.insert(key.to_owned(), Value::Object(servers));
                        serde_json::to_string_pretty(&Value::Object(root))
                            .map_or_else(|_| String::new(), |s| format!("{s}\n"))
                    }
                }
            }
        }
    }
}

/// Options controlling scope, install method, overwrite policy, and dry-run mode for [`install_target`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct InstallOptions {
    /// Target scope (`User` or `Project`).
    pub scope: Scope,
    /// Install backend (`Auto`, `Cli`, `File`, `Snippet`, or `Upgrade`).
    pub method: InstallMethod,
    /// Overwrite conflicting entries with the same name.
    pub force: bool,
    /// Preview planned changes without touching disk or running client CLIs.
    pub dry_run: bool,
}

fn validate_remote_target(target: &ServerTarget) -> Result<Option<String>, InstallError> {
    let (ServerTarget::StreamableHttp { url, headers }
    | ServerTarget::Sse { url, headers }
    | ServerTarget::WebSocket { url, headers }) = target
    else {
        return Ok(None);
    };
    crate::security::validate_endpoint_url(url)?;
    for (k, v) in headers {
        crate::security::validate_header(k, v)?;
    }
    Ok(crate::security::is_insecure_remote_url(url).then(|| {
        format!(
            "security warning: `{url}` uses cleartext transport for a non-loopback host; prefer https:// or wss://"
        )
    }))
}

fn install_upgrade_stdio(
    env: &Env,
    client: Client,
    name: &str,
    command: &str,
    scope: Scope,
    dry_run_mode: DryRunMode,
) -> ClientReport {
    let mut reports = crate::backup::upgrade_registered_entries(
        env,
        &[client],
        scope,
        &[name.to_owned()],
        command,
        dry_run_mode,
    );
    reports.pop().unwrap_or_else(|| {
        let mut empty = ClientReport::new(client);
        empty.warnings.push(format!(
            "`{name}` is not currently registered in {}; skipped upgrade",
            client.title()
        ));
        empty
    })
}

fn install_stdio_target(
    env: &Env,
    client: Client,
    name: &str,
    target: &ServerTarget,
    spec: &LaunchSpec,
    options: InstallOptions,
) -> ClientReport {
    if options.method == InstallMethod::Cli
        && !matches!(client.kind(), Kind::ClaudeCli | Kind::Codex)
    {
        let mut report = ClientReport::new(client);
        report.problem = Some(Problem::Refused {
            reason: format!(
                "{} has no native CLI installer for `--method cli`; use `--method file` or `--method auto`",
                client.title()
            ),
            by_hand: Some(target.render_snippet(client, name)),
        });
        return report;
    }
    if options.method == InstallMethod::File && matches!(client.kind(), Kind::ClaudeCli) {
        let mut report = ClientReport::new(client);
        report.problem = Some(Problem::Refused {
            reason:
                "Claude Code owns ~/.claude.json via its CLI; use `--method cli` or `--method auto`"
                    .to_owned(),
            by_hand: Some(target.render_snippet(client, name)),
        });
        return report;
    }
    let entry = Entry {
        name: name.to_owned(),
        spec: spec.clone(),
    };
    let job = Job {
        env,
        scope: options.scope,
        dry_run: options.dry_run,
    };
    let task = Task::Install {
        entries: &[entry],
        force: options.force,
    };
    perform(&job, client, &task)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RemoteConflictPolicy {
    Preserve,
    Replace,
}

fn install_remote_target(
    env: &Env,
    client: Client,
    name: &str,
    target: &ServerTarget,
    options: InstallOptions,
    insecure_remote_warning: Option<String>,
) -> Result<ClientReport, InstallError> {
    let mut report = ClientReport::new(client);
    let snippet = target.render_snippet(client, name);
    let path = match options.scope {
        Scope::User => client.user_path(env),
        Scope::Project => client.project_path(env),
    };
    if client.kind() == Kind::Json
        && options.method != InstallMethod::Cli
        && let Some(path) = path
        && let Some(layout) = client.layout()
        && let Some(remote_val) = target.to_remote_json()
    {
        report.location = path.display().to_string();
        if options.dry_run {
            report.preview.push(Preview::Snippet {
                heading: format!(
                    "would write {} entry to {}",
                    target.protocol_label(),
                    path.display()
                ),
                text: snippet,
            });
            return Ok(report);
        }
        let policy = if options.force {
            RemoteConflictPolicy::Replace
        } else {
            RemoteConflictPolicy::Preserve
        };
        write_remote_json(&path, layout.key, name, remote_val, policy, &mut report)?;
        if let Some(w) = insecure_remote_warning {
            report.warnings.push(w);
        }
        return Ok(report);
    }
    report.problem = Some(Problem::Refused {
        reason: format!(
            "apply {} entry for {} using the snippet or CLI command below",
            target.protocol_label(),
            client.title()
        ),
        by_hand: Some(snippet),
    });
    Ok(report)
}

/// Installs `target` under `name` into `client` respecting the chosen [`InstallOptions`].
///
/// # Errors
/// Returns [`InstallError`] if writing a Docker YAML descriptor or config file fails.
pub fn install_target(
    env: &Env,
    client: Client,
    name: &str,
    target: &ServerTarget,
    options: InstallOptions,
) -> Result<ClientReport, InstallError> {
    crate::security::validate_safe_name(name)?;
    let insecure_remote_warning = validate_remote_target(target)?;
    if options.method == InstallMethod::Snippet {
        let mut report = ClientReport::new(client);
        report.preview.push(Preview::Snippet {
            heading: format!(
                "snippet for {} ({})",
                client.title(),
                target.protocol_label()
            ),
            text: target.render_snippet(client, name),
        });
        return Ok(report);
    }

    let dry_run_mode = if options.dry_run {
        DryRunMode::DryRun
    } else {
        DryRunMode::Apply
    };

    if options.method == InstallMethod::Upgrade
        && let ServerTarget::Stdio { spec, .. } = target
    {
        return Ok(install_upgrade_stdio(
            env,
            client,
            name,
            &spec.command,
            options.scope,
            dry_run_mode,
        ));
    }

    match target {
        ServerTarget::Docker { spec, catalog } => {
            let outcome = install_docker_server(env, catalog, spec, dry_run_mode)?;
            let mut report = ClientReport::new(client);
            report.location = outcome.yaml_path.display().to_string();
            report.warnings.push(outcome.note);
            report
                .preview
                .push(Preview::Command(outcome.catalog_command));
            Ok(report)
        }
        ServerTarget::Stdio { spec, .. } => Ok(install_stdio_target(
            env, client, name, target, spec, options,
        )),
        ServerTarget::StreamableHttp { .. }
        | ServerTarget::Sse { .. }
        | ServerTarget::WebSocket { .. } => {
            install_remote_target(env, client, name, target, options, insecure_remote_warning)
        }
    }
}

impl ServerTarget {
    const fn protocol_label(&self) -> &'static str {
        match self {
            Self::Stdio { .. } => "stdio",
            Self::StreamableHttp { .. } => "streamable-http",
            Self::Sse { .. } => "sse",
            Self::WebSocket { .. } => "websocket",
            Self::Docker { .. } => "docker",
        }
    }
}

fn write_remote_json(
    path: &std::path::Path,
    key: &str,
    name: &str,
    entry_val: Value,
    conflict_policy: RemoteConflictPolicy,
    report: &mut ClientReport,
) -> Result<(), InstallError> {
    let mut doc: Value = if path.exists() {
        let raw = std::fs::read_to_string(path).map_err(|source| InstallError::Io {
            path: Some(path.to_path_buf()),
            context: "cannot read client config".to_owned(),
            source,
        })?;
        if fsx::has_comments(&raw) {
            report.problem = Some(Problem::Refused {
                reason: format!(
                    "{} contains comments, so mcp-dock does not rewrite it",
                    path.display()
                ),
                by_hand: None,
            });
            return Ok(());
        }
        serde_json::from_str(&raw).map_err(|source| InstallError::External {
            context: format!("invalid JSON in {}", path.display()),
            source: Box::new(source),
        })?
    } else {
        json!({})
    };

    let segments = crate::client::key_segments(key);
    let mut cursor = &mut doc;
    for seg in segments {
        let obj = cursor.as_object_mut().ok_or_else(|| {
            InstallError::ConfigRead(format!("expected JSON object in {}", path.display()))
        })?;
        cursor = obj
            .entry(seg.to_owned())
            .or_insert_with(|| Value::Object(Map::new()));
    }
    let servers = cursor.as_object_mut().ok_or_else(|| {
        InstallError::ConfigRead(format!("expected `{key}` object in {}", path.display()))
    })?;

    let status = match servers.get(name) {
        None => {
            servers.insert(name.to_owned(), entry_val);
            Status::Added
        }
        Some(existing) if existing == &entry_val => Status::Unchanged,
        Some(_) if conflict_policy == RemoteConflictPolicy::Replace => {
            servers.insert(name.to_owned(), entry_val);
            Status::Replaced
        }
        Some(_) => Status::Conflict,
    };

    if matches!(status, Status::Added | Status::Replaced) {
        let rendered =
            serde_json::to_string_pretty(&doc).map_err(|source| InstallError::External {
                context: "cannot serialize client JSON".to_owned(),
                source: Box::new(source),
            })?;
        fsx::replace(path, format!("{rendered}\n").as_bytes()).map_err(|source| {
            InstallError::Io {
                path: Some(path.to_path_buf()),
                context: "cannot write client config".to_owned(),
                source,
            }
        })?;
    }
    report.entries.push(EntryReport {
        name: name.to_owned(),
        status,
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::env::Os;

    #[test]
    fn supports_stdio_npx_streamable_http_sse_and_snippet_methods() {
        let dir = tempfile::tempdir().unwrap();
        let env = Env::rooted(dir.path(), Os::Mac);

        let http = ServerTarget::streamable_http("http://127.0.0.1:8931/mcp");
        assert_eq!(http.protocol(), Protocol::StreamableHttp);
        assert_eq!(http.server_kind(), ServerKind::RemoteUrl);

        let rep = install_target(
            &env,
            Client::Cursor,
            "remote-tool",
            &http,
            InstallOptions {
                scope: Scope::User,
                method: InstallMethod::File,
                force: false,
                dry_run: false,
            },
        )
        .unwrap();
        assert_eq!(rep.entries[0].status, Status::Added);

        let snippet = install_target(
            &env,
            Client::ClaudeCode,
            "remote-tool",
            &http,
            InstallOptions {
                scope: Scope::User,
                method: InstallMethod::Snippet,
                force: false,
                dry_run: true,
            },
        )
        .unwrap();
        assert!(!snippet.preview.is_empty());

        let npx = ServerTarget::npx("@acme/mcp-server", ["--fast"]);
        assert_eq!(npx.server_kind(), ServerKind::PackageRunner);
        let ws = ServerTarget::websocket_port("127.0.0.1", 9123, "/ws");
        assert_eq!(ws.protocol(), Protocol::WebSocket);
        assert!(
            ws.render_snippet(Client::Cursor, "ws-tool")
                .contains("ws://127.0.0.1:9123/ws")
        );
        assert!(npx.render_snippet(Client::Cursor, "acme").contains("npx"));

        let ported = ServerTarget::streamable_http_port("127.0.0.1", 9001, "/mcp").with_port(9999);
        assert!(
            ported
                .render_snippet(Client::Cursor, "p")
                .contains("http://127.0.0.1:9999/mcp")
        );
    }
}
