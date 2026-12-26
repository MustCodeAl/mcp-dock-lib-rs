//! Containerized MCP server spec and YAML/catalog helpers for Docker MCP Toolkit (`~/.docker/mcp/`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::Serialize;

use crate::storage::atomic::{self, DryRunMode};
use crate::storage::redact::escape_quoted_scalar;

use crate::core::env::Env;
use crate::core::error::InstallError;
use crate::core::external::Cmd;

/// Containerized MCP server definition for Docker MCP Toolkit / Gateway catalogs.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct DockerServerSpec {
    /// Server identifier inside the Docker MCP catalog.
    pub name: String,
    /// Human-readable server title.
    pub title: String,
    /// Container image reference (e.g. `ghcr.io/org/tool:1.0.0`).
    pub image: String,
    /// Short description shown in Docker Desktop MCP Toolkit.
    pub description: String,
    /// Extra arguments passed to the container entrypoint.
    pub args: Vec<String>,
    /// Environment variables forwarded to the container.
    pub env: BTreeMap<String, String>,
}

impl DockerServerSpec {
    /// Creates a minimal [`DockerServerSpec`] for `name` and container `image`.
    #[must_use]
    pub fn new(name: impl Into<String>, image: impl Into<String>) -> Self {
        let name = name.into();
        Self {
            title: name.clone(),
            name,
            image: image.into(),
            description: String::new(),
            args: Vec::new(),
            env: BTreeMap::new(),
        }
    }

    /// Sets the display title.
    #[must_use]
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    /// Sets the short description.
    #[must_use]
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }

    /// Sets container entrypoint arguments.
    #[must_use]
    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.args = args.into_iter().map(Into::into).collect();
        self
    }

    /// Adds one environment variable forwarded to the container.
    #[must_use]
    pub fn env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.insert(key.into(), value.into());
        self
    }
}

pub(crate) fn render_docker_spec_yaml(spec: &DockerServerSpec) -> String {
    let scalar = |value: &str| {
        let safe_plain = !value.is_empty()
            && value
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_./:=@".contains(c));
        if safe_plain {
            value.to_owned()
        } else {
            escape_quoted_scalar(value)
        }
    };
    let mut out = String::new();
    out.push_str(&format!("name: {}\n", scalar(&spec.name)));
    out.push_str(&format!("title: {}\n", scalar(&spec.title)));
    out.push_str("type: server\n");
    out.push_str(&format!("image: {}\n", scalar(&spec.image)));
    if !spec.description.is_empty() {
        out.push_str(&format!("description: {}\n", scalar(&spec.description)));
    }
    if !spec.args.is_empty() {
        out.push_str("args:\n");
        for arg in &spec.args {
            out.push_str(&format!("  - {}\n", scalar(arg)));
        }
    }
    if !spec.env.is_empty() {
        out.push_str("environment:\n");
        for (k, v) in &spec.env {
            out.push_str(&format!("  - {}\n", scalar(&format!("{k}={v}"))));
        }
    }
    out
}

pub(crate) fn write_docker_catalog(
    env: &Env,
    catalog: &str,
    spec: &DockerServerSpec,
    mode: DryRunMode,
) -> Result<(PathBuf, String, bool, String), InstallError> {
    let yaml_path = env
        .home
        .join(".docker")
        .join("mcp")
        .join("servers")
        .join(format!("{}.yaml", spec.name));
    let yaml = render_docker_spec_yaml(spec);
    let docker_bin = env.find_program("docker");
    let cmd = Cmd {
        program: docker_bin
            .clone()
            .unwrap_or_else(|| PathBuf::from("docker")),
        args: vec![
            "mcp".to_owned(),
            "catalog".to_owned(),
            "add".to_owned(),
            catalog.to_owned(),
            spec.name.clone(),
            yaml_path.to_string_lossy().into_owned(),
        ],
        cwd: None,
    };
    let catalog_command = cmd.display();
    if mode.is_dry_run() {
        return Ok((
            yaml_path,
            catalog_command,
            false,
            "dry-run preview (no files written, docker command not executed)".to_owned(),
        ));
    }
    atomic::replace(&yaml_path, yaml.as_bytes()).map_err(|source| InstallError::Io {
        path: Some(yaml_path.clone()),
        context: "cannot write Docker MCP server YAML".to_owned(),
        source,
    })?;
    if docker_bin.is_none() {
        let note = format!(
            "wrote server YAML; `docker` not found on PATH (run `{catalog_command}` once Docker Desktop is installed)"
        );
        return Ok((yaml_path, catalog_command, false, note));
    }
    match env.runner.output(&cmd) {
        Some(_) => Ok((
            yaml_path,
            catalog_command,
            true,
            format!(
                "registered `{}` in Docker MCP catalog `{catalog}`",
                spec.name
            ),
        )),
        None => {
            let note = format!(
                "wrote server YAML; register manually or ensure Docker MCP plugin is enabled: `{catalog_command}`"
            );
            Ok((yaml_path, catalog_command, false, note))
        }
    }
}
