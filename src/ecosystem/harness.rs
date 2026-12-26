//! Reusable MCP harness generator bundling multi-client configs, security policy, smoke/eval
//! tests, stdio-to-HTTP bridge wrappers, and optional OS daemon units.

use std::path::Path;

use serde::Serialize;
use serde_json::json;

use crate::client::Client;
use crate::error::InstallError;
use crate::fsx::{self, DryRunMode};
use crate::os_integrations::{generate_launchd_plist, generate_systemd_user_unit};
use crate::plugin_gen::GeneratedFile;
use crate::protocol::ServerTarget;
use crate::security::validate_safe_name;

/// Preset tailoring the default policy, clients, and companion artifacts of a generated harness.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum HarnessPreset {
    /// Minimal single-server smoke harness.
    Minimal,
    /// Multi-client sync harness covering Antigravity, Claude Code, Codex, Cursor, VS Code, Gemini CLI, and Goose.
    #[default]
    MultiClient,
    /// Read-only / strict policy harness enforcing loopback-only and payload caps.
    SecurityAudit,
    /// Reverse-engineering sandbox harness (loopback-only, VM warning, strict tool policy).
    ReverseEngineering,
    /// Cross-agent team harness pairing project servers with a shared coordination hub.
    CrossAgentTeam,
}

impl HarnessPreset {
    /// Default target clients generated when [`HarnessSpec::clients`] is empty.
    #[must_use]
    pub const fn default_clients(self) -> &'static [Client] {
        match self {
            Self::Minimal => &[Client::Antigravity, Client::ClaudeCode],
            Self::MultiClient | Self::SecurityAudit | Self::CrossAgentTeam => &[
                Client::Antigravity,
                Client::ClaudeCode,
                Client::Codex,
                Client::Cursor,
                Client::Vscode,
                Client::GeminiCli,
                Client::Goose,
                Client::AmazonQ,
            ],
            Self::ReverseEngineering => &[
                Client::Antigravity,
                Client::ClaudeCode,
                Client::Cursor,
                Client::ClaudeDesktop,
            ],
        }
    }
}

/// Specification driving [`generate_harness`].
#[derive(Clone, Debug)]
pub struct HarnessSpec {
    /// Harness slug identifier.
    pub name: String,
    /// Semver version string.
    pub version: String,
    /// Preset selecting defaults.
    pub preset: HarnessPreset,
    /// Named MCP servers managed by this harness.
    pub servers: Vec<(String, ServerTarget)>,
    /// Target clients (defaults to `preset.default_clients()` when empty).
    pub clients: Vec<Client>,
    /// Optional explicit tool allowlist written into `policy.json`.
    pub tool_allowlist: Vec<String>,
    /// Optional explicit tool denylist written into `policy.json`.
    pub tool_denylist: Vec<String>,
    /// Require remote endpoints to use loopback or TLS.
    pub loopback_only: bool,
    /// Maximum tool response payload enforced by policy metadata (bytes).
    pub max_payload_bytes: usize,
    /// Emit `os/` launchd plist and systemd user unit files for stdio servers.
    pub include_os_units: bool,
    /// Emit `bridges/` notes for `mcpo` / `supergateway` stdio-to-HTTP wrapping.
    pub include_bridges: bool,
}

impl HarnessSpec {
    /// Builds a default multi-client harness specification containing `servers`.
    #[must_use]
    pub fn new(name: impl Into<String>, servers: Vec<(String, ServerTarget)>) -> Self {
        Self {
            name: name.into(),
            version: "0.1.0".to_owned(),
            preset: HarnessPreset::MultiClient,
            servers,
            clients: Vec::new(),
            tool_allowlist: Vec::new(),
            tool_denylist: Vec::new(),
            loopback_only: true,
            max_payload_bytes: 1_048_576,
            include_os_units: true,
            include_bridges: true,
        }
    }
}

/// Output summary returned by [`generate_harness`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct HarnessReport {
    /// Root output directory.
    pub root: std::path::PathBuf,
    /// Generated (or planned) files.
    pub files: Vec<GeneratedFile>,
}

/// Generates a complete MCP harness bundle under `out_dir`.
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if identifiers fail validation, serialization fails, or
/// atomic file writes fail.
pub fn generate_harness(
    out_dir: &Path,
    spec: &HarnessSpec,
    mode: DryRunMode,
) -> Result<HarnessReport, InstallError> {
    validate_safe_name(&spec.name)?;
    for (srv_name, _) in &spec.servers {
        validate_safe_name(srv_name)?;
    }

    let clients: Vec<Client> = if spec.clients.is_empty() {
        spec.preset.default_clients().to_vec()
    } else {
        spec.clients.clone()
    };

    let mut planned: Vec<(std::path::PathBuf, String)> = Vec::new();

    // 1. Canonical harness manifest (mcp-dock.harness.toml)
    let mut toml_out = format!(
        "[harness]\nname = {}\nversion = {}\npreset = {:?}\nclients = [{}]\n",
        crate::security::escape_quoted_scalar(&spec.name),
        crate::security::escape_quoted_scalar(&spec.version),
        format!("{:?}", spec.preset).to_ascii_lowercase(),
        clients
            .iter()
            .map(|c| format!("\"{}\"", c.id()))
            .collect::<Vec<_>>()
            .join(", ")
    );
    toml_out.push_str("\n[policy]\n");
    toml_out.push_str(&format!("loopback_only = {}\n", spec.loopback_only));
    toml_out.push_str(&format!("max_payload_bytes = {}\n", spec.max_payload_bytes));
    for (srv_name, target) in &spec.servers {
        toml_out.push_str(&format!(
            "\n[servers.{srv_name}]\nprotocol = \"{:?}\"\n",
            target.protocol()
        ));
    }
    planned.push((out_dir.join("mcp-dock.harness.toml"), toml_out));

    // 2. Security policy JSON
    let policy = json!({
        "harness": spec.name,
        "preset": spec.preset,
        "loopbackOnly": spec.loopback_only,
        "rejectPlaintextSecrets": true,
        "maxPayloadBytes": spec.max_payload_bytes,
        "toolAllowlist": spec.tool_allowlist,
        "toolDenylist": spec.tool_denylist,
        "requireVmForUntrustedBinaries": spec.preset == HarnessPreset::ReverseEngineering,
    });
    let policy_text = serde_json::to_string_pretty(&policy)
        .map(|s| format!("{s}\n"))
        .map_err(|source| InstallError::External {
            context: "cannot serialize policy.json".to_owned(),
            source: Box::new(source),
        })?;
    planned.push((out_dir.join("policy.json"), policy_text));

    // 3. Per-client snippets / configs (always includes Antigravity by default)
    for client in &clients {
        let mut combined = String::new();
        for (srv_name, target) in &spec.servers {
            combined.push_str(&format!("# server: {srv_name}\n"));
            combined.push_str(&target.render_snippet(*client, srv_name));
            combined.push('\n');
        }
        let ext = match client.kind() {
            crate::client::Kind::Toml
            | crate::client::Kind::TomlArray
            | crate::client::Kind::Codex => "toml",
            crate::client::Kind::Yaml | crate::client::Kind::GooseYaml => "yaml",
            crate::client::Kind::ClaudeCli => "sh",
            crate::client::Kind::Json => "json",
        };
        planned.push((
            out_dir
                .join("clients")
                .join(format!("{}.{ext}", client.id())),
            combined,
        ));
    }

    // 4. Starter eval / smoke-test cases
    let cases: Vec<serde_json::Value> = spec
        .servers
        .iter()
        .map(|(srv_name, target)| {
            json!({
                "server": srv_name,
                "protocol": format!("{:?}", target.protocol()),
                "checks": ["initialize", "tools/list", "no_plaintext_secrets", "policy_compliance"]
            })
        })
        .collect();
    let eval_text = serde_json::to_string_pretty(&json!({ "harness": spec.name, "cases": cases }))
        .map(|s| format!("{s}\n"))
        .map_err(|source| InstallError::External {
            context: "cannot serialize eval-cases.json".to_owned(),
            source: Box::new(source),
        })?;
    planned.push((out_dir.join("eval-cases.json"), eval_text));

    // 5. Portable verification script
    let mut verify = String::from("#!/usr/bin/env sh\nset -eu\n");
    verify.push_str("echo \"Verifying MCP harness\"\n");
    verify.push_str("test -f policy.json\n");
    verify.push_str("test -f eval-cases.json\n");
    for (srv_name, target) in &spec.servers {
        if let ServerTarget::Stdio { spec: launch, .. } = target
            && (launch.command.contains('/') || launch.command.contains('\\'))
        {
            verify.push_str(&format!(
                "test -e {} || {{ echo \"missing binary for {srv_name}: {}\" >&2; exit 1; }}\n",
                crate::external::quote(&launch.command),
                launch.command
            ));
        }
    }
    verify.push_str("echo \"Harness structure OK\"\n");
    planned.push((out_dir.join("verify.sh"), verify));

    // 6. Optional OS daemon units & stdio-to-HTTP bridges
    if spec.include_os_units {
        for (srv_name, target) in &spec.servers {
            if matches!(target, ServerTarget::Stdio { .. }) {
                planned.push((
                    out_dir
                        .join("os")
                        .join(format!("dev.mcpdock.{srv_name}.plist")),
                    generate_launchd_plist(srv_name, target)?,
                ));
                planned.push((
                    out_dir.join("os").join(format!("{srv_name}.service")),
                    generate_systemd_user_unit(
                        srv_name,
                        &format!("MCP server {srv_name}"),
                        target,
                    )?,
                ));
            }
        }
    }
    if spec.include_bridges {
        let mut bridges = String::from("# Stdio-to-HTTP/OpenAPI bridge snippets\n\n");
        for (srv_name, target) in &spec.servers {
            if let ServerTarget::Stdio { spec: launch, .. } = target {
                let cmd_str = std::iter::once(launch.command.as_str())
                    .chain(launch.args.iter().map(String::as_str))
                    .map(crate::external::quote)
                    .collect::<Vec<_>>()
                    .join(" ");
                bridges.push_str(&format!(
                    "## {srv_name}\n- Open WebUI (`mcpo`): `uvx mcpo --host 127.0.0.1 --port 8000 -- {cmd_str}`\n- Streamable HTTP (`supergateway`): `npx -y supergateway --stdio {cmd_str} --port 8001`\n\n"
                ));
            }
        }
        planned.push((out_dir.join("bridges/README.md"), bridges));
    }

    let mut files = Vec::with_capacity(planned.len());
    for (path, content) in planned {
        if !mode.is_dry_run() {
            fsx::replace(&path, content.as_bytes()).map_err(|source| InstallError::Io {
                path: Some(path.clone()),
                context: "cannot write harness file".to_owned(),
                source,
            })?;
        }
        files.push(GeneratedFile {
            path,
            written: !mode.is_dry_run(),
        });
    }

    Ok(HarnessReport {
        root: out_dir.to_path_buf(),
        files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_multi_client_harness_including_antigravity_and_policy() {
        let dir = tempfile::tempdir().expect("tempdir");
        let spec = HarnessSpec::new(
            "team-harness",
            vec![(
                "demo".to_owned(),
                ServerTarget::local_binary("/usr/local/bin/demo-mcp", ["mcp"]),
            )],
        );
        let report = generate_harness(dir.path(), &spec, DryRunMode::Apply).expect("generate");
        assert!(report.files.iter().all(|f| f.written));
        assert!(dir.path().join("mcp-dock.harness.toml").exists());
        assert!(dir.path().join("policy.json").exists());
        assert!(dir.path().join("eval-cases.json").exists());
        assert!(dir.path().join("clients/antigravity.json").exists());
        assert!(dir.path().join("clients/goose.yaml").exists());
        assert!(dir.path().join("os/dev.mcpdock.demo.plist").exists());
        assert!(dir.path().join("os/demo.service").exists());
        assert!(dir.path().join("bridges/README.md").exists());
    }
}
