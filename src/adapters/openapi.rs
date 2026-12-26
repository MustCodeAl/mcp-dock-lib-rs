//! Optional `rmcp-openapi` integration turning any OpenAPI 3.x spec into an `rmcp` MCP server
//! and installing it across every detected AI client in two lines.
//!
//! Enable with `features = ["openapi"]`.

use std::path::Path;

use rmcp_openapi::Server;
use serde_json::Value;
use url::Url;

use crate::core::error::InstallError;
use crate::core::report::ClientReport;
use crate::health::security::validate_endpoint_url;

use super::rmcp::install_detected;

/// Builds and parses an [`rmcp_openapi::Server`] from an inline OpenAPI JSON [`Value`] and
/// target API `base_url`.
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if `base_url` fails safety validation or URL parsing, or
/// if `rmcp-openapi` rejects the OpenAPI specification.
pub fn server_from_value(spec_json: Value, base_url: &str) -> Result<Server, InstallError> {
    validate_endpoint_url(base_url)?;
    let parsed_url = Url::parse(base_url).map_err(|source| InstallError::External {
        context: format!("invalid OpenAPI base URL `{base_url}`"),
        source: Box::new(source),
    })?;
    let mut server = Server::builder()
        .openapi_spec(spec_json)
        .base_url(parsed_url)
        .build();
    server
        .load_openapi_spec()
        .map_err(|source| InstallError::External {
            context: "failed to load OpenAPI spec".to_owned(),
            source: Box::new(source),
        })?;
    Ok(server)
}

/// Loads an OpenAPI JSON file from `path`, parses it into an [`rmcp_openapi::Server`], and
/// verifies every operation can be mapped to an MCP tool.
///
/// # Errors
/// Returns [`InstallError`] if reading, JSON parsing, URL validation, or OpenAPI
/// loading fails.
pub fn server_from_file(path: &Path, base_url: &str) -> Result<Server, InstallError> {
    let raw = std::fs::read_to_string(path).map_err(|source| InstallError::Io {
        path: Some(path.to_path_buf()),
        context: "cannot read OpenAPI spec".to_owned(),
        source,
    })?;
    let value: Value = serde_json::from_str(&raw).map_err(|source| InstallError::External {
        context: format!("{}: is not valid JSON", path.display()),
        source: Box::new(source),
    })?;
    server_from_value(value, base_url)
}

/// Builds an [`rmcp_openapi::Server`] from `spec_json` and registers the running binary in every
/// detected MCP client (including Google Antigravity, Claude Code, Codex, Cursor, VS Code, Goose,
/// Amazon Q, and desktop apps).
///
/// # Errors
/// Returns [`InstallError`] if OpenAPI loading, environment detection, or installation fails.
pub fn install_openapi_detected<I, S>(
    spec_json: Value,
    base_url: &str,
    args: I,
) -> Result<Vec<ClientReport>, InstallError>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let server = server_from_value(spec_json, base_url)?;
    install_detected(&server, args)
}
