//! Operating-system native MCP integrations across Windows, macOS, and Linux.
//!
//! - **Windows**: On-Device Agent Registry (`odr.exe`) manifest generation and CLI helpers.
//! - **macOS**: `launchd` user LaunchAgent `.plist` generator (loopback-only default, strict umask)
//!   and native Xcode 26+ `xcrun mcpbridge` integration snippet.
//! - **Linux**: hardened `systemd --user` unit generator (`NoNewPrivileges=true`,
//!   `ProtectSystem=strict`, `PrivateTmp=true`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::Serialize;

use crate::core::client::Client;
use crate::core::env::{Env, Os};
use crate::core::error::InstallError;
use crate::core::external::quote;
use crate::core::protocol::ServerTarget;
use crate::health::security::{validate_endpoint_url, validate_safe_name};

/// Detected OS-level MCP integration capabilities on the target machine.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct OsCapabilities {
    /// Target operating system.
    pub os: &'static str,
    /// Whether Windows `odr.exe` (On-Device Agent Registry) was found on `PATH`.
    pub windows_odr_path: Option<PathBuf>,
    /// Whether macOS `xcrun` (Xcode bridge host) was found on `PATH`.
    pub macos_xcrun_path: Option<PathBuf>,
    /// Whether `systemctl` (`systemd --user`) was found on `PATH`.
    pub linux_systemctl_path: Option<PathBuf>,
    /// Whether `docker` (Docker MCP Toolkit host) was found on `PATH`.
    pub docker_path: Option<PathBuf>,
}

/// Inspects `env` for native OS MCP tooling without spawning subprocesses.
#[must_use]
pub fn detect_os_capabilities(env: &Env) -> OsCapabilities {
    let os = match env.os {
        Os::Mac => "macos",
        Os::Linux => "linux",
        Os::Windows => "windows",
    };
    OsCapabilities {
        os,
        windows_odr_path: (env.os == Os::Windows)
            .then(|| {
                env.find_program("odr.exe")
                    .or_else(|| env.find_program("odr"))
            })
            .flatten(),
        macos_xcrun_path: (env.os == Os::Mac)
            .then(|| env.find_program("xcrun"))
            .flatten(),
        linux_systemctl_path: (env.os == Os::Linux)
            .then(|| env.find_program("systemctl"))
            .flatten(),
        docker_path: env.find_program("docker"),
    }
}

/// Metadata for a Windows On-Device Agent Registry (`odr.exe`) `manifest.json`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct OdrManifestSpec {
    /// Registry server identifier.
    pub name: String,
    /// Semver version string.
    pub version: String,
    /// Short human-readable description.
    pub description: String,
    /// Publisher / author name.
    pub author: String,
    /// Executable command path on Windows.
    pub command: String,
    /// CLI arguments.
    pub args: Vec<String>,
    /// Optional environment variable map (use placeholders, never raw secrets).
    pub env: BTreeMap<String, String>,
    /// Whether the executable is Authenticode-signed.
    pub code_signed: bool,
    /// Whether tool schemas are fixed/static for Agent Workspace policy checks.
    pub tool_definitions_fixed: bool,
}

/// Renders a Windows ODR `manifest.json` document.
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if `spec.name` fails identifier validation or JSON
/// serialization fails.
pub fn generate_odr_manifest(spec: &OdrManifestSpec) -> Result<String, InstallError> {
    validate_safe_name(&spec.name)?;
    let mut server = serde_json::Map::new();
    server.insert("command".to_owned(), serde_json::json!(spec.command));
    server.insert("args".to_owned(), serde_json::json!(spec.args));
    if !spec.env.is_empty() {
        server.insert("env".to_owned(), serde_json::json!(spec.env));
    }
    let manifest = serde_json::json!({
        "manifest_version": "1.0",
        "name": spec.name,
        "version": spec.version,
        "description": spec.description,
        "author": spec.author,
        "server": server,
        "_meta": {
            "com.microsoft": {
                "code_signed": spec.code_signed,
                "tool_definitions_fixed": spec.tool_definitions_fixed
            }
        }
    });
    serde_json::to_string_pretty(&manifest)
        .map(|s| format!("{s}\n"))
        .map_err(|source| InstallError::External {
            context: "cannot serialize ODR manifest".to_owned(),
            source: Box::new(source),
        })
}

/// Renders `odr.exe mcp add <manifest_path>` for registering a local manifest.
#[must_use]
pub fn odr_add_manifest_command(manifest_path: &str) -> String {
    format!("odr.exe mcp add {}", quote(manifest_path))
}

/// Renders `odr.exe mcp add --uri <url>` for registering a remote MCP server with Windows ODR.
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if `uri` fails URL validation.
pub fn odr_add_uri_command(uri: &str) -> Result<String, InstallError> {
    validate_endpoint_url(uri)?;
    Ok(format!("odr.exe mcp add --uri {}", quote(uri)))
}

/// Renders `odr.exe mcp remove <name>` for unregistering a server from Windows ODR.
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if `name` fails safe identifier validation.
pub fn odr_remove_command(name: &str) -> Result<String, InstallError> {
    validate_safe_name(name)?;
    Ok(format!("odr.exe mcp remove {}", quote(name)))
}

/// Renders the `odr.exe list` inspection command.
#[must_use]
pub const fn odr_list_command() -> &'static str {
    "odr.exe list"
}

/// Generates a macOS `launchd` user LaunchAgent `.plist` for a local self-hosted MCP server.
///
/// Sets `Umask` to `63` (`0o077`) so logs/state created by the daemon remain owner-only.
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if `label` is unsafe or `target` is not stdio.
pub fn generate_launchd_plist(label: &str, target: &ServerTarget) -> Result<String, InstallError> {
    validate_safe_name(label)?;
    let ServerTarget::Stdio { spec, .. } = target else {
        return Err(InstallError::ConfigRead(
            "launchd plist generation requires a local stdio ServerTarget".to_owned(),
        ));
    };
    let mut xml = String::new();
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str("<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n");
    xml.push_str("<plist version=\"1.0\">\n<dict>\n");
    xml.push_str(&format!(
        "  <key>Label</key>\n  <string>dev.mcpdock.{}</string>\n",
        xml_escape(label)
    ));
    xml.push_str("  <key>ProgramArguments</key>\n  <array>\n");
    xml.push_str(&format!(
        "    <string>{}</string>\n",
        xml_escape(&spec.command)
    ));
    for arg in &spec.args {
        xml.push_str(&format!("    <string>{}</string>\n", xml_escape(arg)));
    }
    xml.push_str("  </array>\n");
    if !spec.env.is_empty() {
        xml.push_str("  <key>EnvironmentVariables</key>\n  <dict>\n");
        for (k, v) in &spec.env {
            xml.push_str(&format!(
                "    <key>{}</key>\n    <string>{}</string>\n",
                xml_escape(k),
                xml_escape(v)
            ));
        }
        xml.push_str("  </dict>\n");
    }
    xml.push_str("  <key>RunAtLoad</key>\n  <true/>\n");
    xml.push_str("  <key>KeepAlive</key>\n  <true/>\n");
    xml.push_str("  <key>Umask</key>\n  <integer>63</integer>\n");
    xml.push_str("</dict>\n</plist>\n");
    Ok(xml)
}

/// Generates a hardened Linux `systemd --user` service unit for a local self-hosted MCP server.
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if `name` is unsafe or `target` is not stdio.
pub fn generate_systemd_user_unit(
    name: &str,
    description: &str,
    target: &ServerTarget,
) -> Result<String, InstallError> {
    validate_safe_name(name)?;
    let ServerTarget::Stdio { spec, .. } = target else {
        return Err(InstallError::ConfigRead(
            "systemd user unit generation requires a local stdio ServerTarget".to_owned(),
        ));
    };
    let mut exec_parts = Vec::with_capacity(1 + spec.args.len());
    exec_parts.push(systemd_quote(&spec.command));
    for arg in &spec.args {
        exec_parts.push(systemd_quote(arg));
    }
    let clean_desc = description.replace(['\n', '\r'], " ");
    let mut unit = String::new();
    unit.push_str(&format!(
        "[Unit]\nDescription={clean_desc}\nAfter=network.target\n\n[Service]\nType=simple\nExecStart={}\n",
        exec_parts.join(" ")
    ));
    for (k, v) in &spec.env {
        unit.push_str(&format!(
            "Environment=\"{}={}\"\n",
            systemd_escape(k),
            systemd_escape(v)
        ));
    }
    unit.push_str("Restart=on-failure\nRestartSec=3\nUMask=0077\n");
    unit.push_str("NoNewPrivileges=true\nPrivateTmp=true\nProtectSystem=strict\n");
    unit.push_str("\n[Install]\nWantedBy=default.target\n");
    Ok(unit)
}

/// Renders the native macOS Xcode bridge snippet (`xcrun mcpbridge`) for `client`.
#[must_use]
pub fn xcode_mcpbridge_snippet(client: Client) -> String {
    let target = ServerTarget::local_binary("xcrun", ["mcpbridge"]);
    target.render_snippet(client, "xcode")
}

fn xml_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn systemd_escape(input: &str) -> String {
    input
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace(['\n', '\r'], " ")
}

fn systemd_quote(input: &str) -> String {
    if input.contains(' ') || input.contains('\t') || input.contains('"') {
        format!("\"{}\"", systemd_escape(input))
    } else {
        input.replace(['\n', '\r'], " ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_odr_manifest_launchd_and_systemd_units() {
        let spec = OdrManifestSpec {
            name: "demo-mcp".to_owned(),
            version: "1.0.0".to_owned(),
            description: "Demo server".to_owned(),
            author: "Acme".to_owned(),
            command: r"C:\Tools\demo-mcp.exe".to_owned(),
            args: vec!["mcp".to_owned()],
            env: BTreeMap::new(),
            code_signed: true,
            tool_definitions_fixed: true,
        };
        let manifest = generate_odr_manifest(&spec).expect("manifest");
        assert!(manifest.contains("\"manifest_version\": \"1.0\""));
        assert!(manifest.contains("com.microsoft"));
        assert!(odr_add_uri_command("https://mcp.example.com/mcp").is_ok());
        assert!(odr_add_uri_command("file:///bad").is_err());

        let target = ServerTarget::local_binary("/usr/local/bin/demo-mcp", ["mcp", "--port=8931"]);
        let plist = generate_launchd_plist("demo-mcp", &target).expect("plist");
        assert!(plist.contains("dev.mcpdock.demo-mcp"));
        assert!(plist.contains("<integer>63</integer>"));

        let unit =
            generate_systemd_user_unit("demo-mcp", "Demo MCP daemon", &target).expect("unit");
        assert!(unit.contains("NoNewPrivileges=true"));
        assert!(unit.contains("ProtectSystem=strict"));

        let xcode = xcode_mcpbridge_snippet(Client::Antigravity);
        assert!(xcode.contains("xcrun"));
        assert!(xcode.contains("mcpbridge"));
    }
}
