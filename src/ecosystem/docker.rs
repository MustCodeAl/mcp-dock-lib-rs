//! Docker MCP Toolkit / Gateway integration (`~/.docker/mcp/`).
//!
//! Docker MCP Gateway runs containerized servers described by YAML catalog entries rather than
//! host stdio binary paths. This module renders valid Docker MCP server YAML files, writes them
//! under `~/.docker/mcp/servers/<name>.yaml`, and optionally registers them via
//! `docker mcp catalog add` (without touching a shell).

use std::path::{Path, PathBuf};

use serde::Serialize;

pub use crate::core::spec::docker_spec::DockerServerSpec;

use crate::core::env::Env;
use crate::core::error::InstallError;
use crate::core::spec::docker_spec::{render_docker_spec_yaml, write_docker_catalog};
use crate::storage::atomic::{self, DryRunMode};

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
    render_docker_spec_yaml(spec)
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
/// Returns [`InstallError`] if writing the YAML descriptor fails.
pub fn install_docker_server(
    env: &Env,
    catalog: &str,
    spec: &DockerServerSpec,
    mode: DryRunMode,
) -> Result<DockerInstallReport, InstallError> {
    let yaml = render_docker_yaml(spec);
    let (yaml_path, catalog_command, catalog_registered, note) =
        write_docker_catalog(env, catalog, spec, mode)?;
    Ok(DockerInstallReport {
        yaml_path,
        yaml,
        catalog_command,
        catalog_registered,
        note,
    })
}

/// Writes `spec` YAML directly to `path` atomically.
///
/// # Errors
/// Returns [`InstallError`] if writing fails.
pub fn write_docker_server_yaml(path: &Path, spec: &DockerServerSpec) -> Result<(), InstallError> {
    let yaml = render_docker_yaml(spec);
    atomic::replace(path, yaml.as_bytes()).map_err(|source| InstallError::Io {
        path: Some(path.to_path_buf()),
        context: "cannot write Docker MCP server YAML".to_owned(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::env::Os;

    #[test]
    fn renders_and_writes_docker_mcp_yaml_hermetically() {
        let dir = tempfile::tempdir().unwrap();
        let env = Env::rooted(dir.path(), Os::Mac);
        let spec = DockerServerSpec::new("demo-tool", "ghcr.io/example/demo-tool:1.0.0")
            .title("Demo Tool")
            .description("Demo containerized MCP server")
            .args(["--stdio"])
            .env("DEMO_MODE", "fast");

        let report = install_docker_server(&env, "dev-catalog", &spec, DryRunMode::Apply).unwrap();
        assert!(report.yaml_path.exists());
        assert!(
            report
                .yaml
                .contains("image: ghcr.io/example/demo-tool:1.0.0")
        );
        assert!(report.yaml.contains("DEMO_MODE=fast"));
        assert!(report.catalog_command.contains("docker mcp catalog add"));
    }
}
