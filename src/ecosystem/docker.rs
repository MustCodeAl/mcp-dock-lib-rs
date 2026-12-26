//! Docker MCP Toolkit / Gateway integration (`~/.docker/mcp/`).
//!
//! Docker MCP Gateway runs containerized servers described by YAML catalog entries rather than
//! host stdio binary paths. This module renders valid Docker MCP server YAML files, writes them
//! under `~/.docker/mcp/servers/<name>.yaml`, and optionally registers them via
//! `docker mcp catalog add` (without touching a shell).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::env::Env;
use crate::error::InstallError;
use crate::external::Cmd;
use crate::fsx::{self, DryRunMode};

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

/// Default folder where Docker MCP Toolkit keeps local configuration (`~/.docker/mcp`).
#[must_use]
pub fn docker_mcp_dir(env: &Env) -> PathBuf {
    env.home.join(".docker").join("mcp")
}

/// Default path for a custom server YAML descriptor (`~/.docker/mcp/servers/<name>.yaml`).
#[must_use]
pub fn server_yaml_path(env: &Env, name: &str) -> PathBuf {
    docker_mcp_dir(env)
        .join("servers")
        .join(format!("{name}.yaml"))
}

/// Renders a Docker MCP Toolkit custom server YAML file.
#[must_use]
pub fn render_docker_yaml(spec: &DockerServerSpec) -> String {
    let mut out = String::new();
    out.push_str(&format!("name: {}\n", yaml_scalar(&spec.name)));
    out.push_str(&format!("title: {}\n", yaml_scalar(&spec.title)));
    out.push_str("type: server\n");
    out.push_str(&format!("image: {}\n", yaml_scalar(&spec.image)));
    if !spec.description.is_empty() {
        out.push_str(&format!(
            "description: {}\n",
            yaml_scalar(&spec.description)
        ));
    }
    if !spec.args.is_empty() {
        out.push_str("args:\n");
        for arg in &spec.args {
            out.push_str(&format!("  - {}\n", yaml_scalar(arg)));
        }
    }
    if !spec.env.is_empty() {
        out.push_str("environment:\n");
        for (k, v) in &spec.env {
            out.push_str(&format!("  - {}\n", yaml_scalar(&format!("{k}={v}"))));
        }
    }
    out
}

/// Outcome of installing a [`DockerServerSpec`] into Docker MCP Toolkit.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct DockerInstallReport {
    /// YAML descriptor path written (or planned when `dry_run` is `true`).
    pub yaml_path: PathBuf,
    /// Rendered YAML descriptor text.
    pub yaml: String,
    /// Command executed or suggested (`docker mcp catalog add ...`).
    pub catalog_command: String,
    /// Whether `docker mcp catalog add` ran and succeeded.
    pub catalog_registered: bool,
    /// Human-readable status or error message.
    pub note: String,
}

/// Writes `~/.docker/mcp/servers/<name>.yaml` atomically and registers it in `catalog` via
/// `docker mcp catalog add <catalog> <name> <yaml>` when `mode` is [`DryRunMode::Apply`] and
/// `docker` is available on `PATH`.
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if writing the YAML descriptor fails.
pub fn install_docker_server(
    env: &Env,
    catalog: &str,
    spec: &DockerServerSpec,
    mode: DryRunMode,
) -> Result<DockerInstallReport, InstallError> {
    let yaml_path = server_yaml_path(env, &spec.name);
    let yaml = render_docker_yaml(spec);
    let cmd = Cmd {
        program: find_docker(env).unwrap_or_else(|| PathBuf::from("docker")),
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
        return Ok(DockerInstallReport {
            yaml_path,
            yaml,
            catalog_command,
            catalog_registered: false,
            note: "dry-run preview (no files written, docker command not executed)".to_owned(),
        });
    }

    fsx::replace(&yaml_path, yaml.as_bytes()).map_err(|source| InstallError::Io {
        path: Some(yaml_path.clone()),
        context: "cannot write Docker MCP server YAML".to_owned(),
        source,
    })?;

    if find_docker(env).is_none() {
        return Ok(DockerInstallReport {
            yaml_path,
            yaml,
            catalog_command: catalog_command.clone(),
            catalog_registered: false,
            note: format!(
                "wrote server YAML; `docker` not found on PATH (run `{catalog_command}` once Docker Desktop is installed)"
            ),
        });
    }

    match env.runner.output(&cmd) {
        Some(_) => Ok(DockerInstallReport {
            yaml_path,
            yaml,
            catalog_command,
            catalog_registered: true,
            note: format!(
                "registered `{}` in Docker MCP catalog `{catalog}`",
                spec.name
            ),
        }),
        None => Ok(DockerInstallReport {
            yaml_path,
            yaml,
            catalog_command: catalog_command.clone(),
            catalog_registered: false,
            note: format!(
                "wrote server YAML; register manually or ensure Docker MCP plugin is enabled: `{catalog_command}`"
            ),
        }),
    }
}

/// Writes `spec` YAML directly to `path` atomically.
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if writing fails.
pub fn write_docker_server_yaml(path: &Path, spec: &DockerServerSpec) -> Result<(), InstallError> {
    let yaml = render_docker_yaml(spec);
    fsx::replace(path, yaml.as_bytes()).map_err(|source| InstallError::Io {
        path: Some(path.to_path_buf()),
        context: "cannot write Docker MCP server YAML".to_owned(),
        source,
    })
}

fn find_docker(env: &Env) -> Option<PathBuf> {
    let path = env.path.as_deref()?;
    which::which_in("docker", Some(path), &env.cwd).ok()
}

fn yaml_scalar(value: &str) -> String {
    let safe_plain = !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=@".contains(c));
    if safe_plain {
        value.to_owned()
    } else {
        crate::security::escape_quoted_scalar(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::env::Os;

    #[test]
    fn renders_and_writes_docker_mcp_yaml_hermetically() {
        let dir = tempfile::tempdir().unwrap();
        let env = Env::rooted(dir.path(), Os::Mac);
        let spec = DockerServerSpec::new("demo-tool", "ghcr.io/acme/demo-tool:1.0.0")
            .title("Demo Tool")
            .description("Demo MCP server")
            .args(["mcp"])
            .env("LOG_LEVEL", "info");

        let report = install_docker_server(&env, "local", &spec, DryRunMode::Apply).unwrap();
        assert!(report.yaml_path.exists());
        assert!(!report.catalog_registered);
        assert!(report.yaml.contains("name: demo-tool\n"));
        assert!(report.yaml.contains("type: server\n"));
        assert!(
            report
                .yaml
                .contains("image: ghcr.io/acme/demo-tool:1.0.0\n")
        );
        assert!(report.yaml.contains("LOG_LEVEL=info"));
    }
}
