//! Automatic deep AI plugin bundle generation for MCP servers.
//!
//! Generates complete, installable plugin packages bundling the MCP server registration
//! (`stdio`, `streamable-http`, `sse`, `websocket`, or `docker`) alongside instruction, rule,
//! agent, and skill files for Antigravity, Claude Code, Cursor, and Codex.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Value, json};

use crate::core::client::Client;
use crate::core::error::InstallError;
use crate::core::protocol::ServerTarget;
use crate::storage::atomic::{self as fsx, DryRunMode};

use super::assets::{CompanionAsset, CompanionKind};

/// Target AI plugin ecosystem for [`generate_plugin_bundle`].
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PluginTarget {
    /// Google Antigravity native plugin (`.antigravity-plugin/plugin.json`, `mcp_config.json`, `rules/`, `skills/`, `agents/`).
    Antigravity,
    /// Claude Code plugin (`.claude-plugin/plugin.json`, `.mcp.json`, `skills/`, `agents/`).
    ClaudeCode,
    /// Cursor plugin (`.cursor-plugin/plugin.json`, `.cursor/mcp.json`, `.cursor/rules/`).
    Cursor,
    /// OpenAI Codex plugin (`.codex-plugin/plugin.json`, `.codex/config.toml`).
    Codex,
    /// Generate bundles for all four ecosystems in one call.
    All,
}

/// Complete specification of an installable MCP plugin package.
#[derive(Clone, Debug)]
pub struct PluginBundleSpec {
    /// Plugin slug name (e.g. `my-mcp`).
    pub name: String,
    /// Semver version string (e.g. `0.2.0`).
    pub version: String,
    /// Short human-readable plugin description.
    pub description: String,
    /// Author or organization name.
    pub author: Option<String>,
    /// MCP server connection target (`stdio`, `streamable-http`, `sse`, `websocket`, or `docker`).
    pub server: ServerTarget,
    /// Companion instructions, rules, agents, and skills shipped inside the plugin.
    pub companions: Vec<CompanionAsset>,
}

/// One generated (or previewed) file inside a plugin bundle.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct GeneratedFile {
    /// Destination path on disk.
    pub path: PathBuf,
    /// Whether the file was written or only previewed.
    pub written: bool,
}

/// Summary returned by [`generate_plugin_bundle`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PluginBundleReport {
    /// Root output directory of the plugin bundle.
    pub root: PathBuf,
    /// Files written (or planned when `dry_run` is `true`).
    pub files: Vec<GeneratedFile>,
}

/// Generates a complete, installable plugin bundle under `out_dir` for `target`.
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if JSON serialization or atomic file writes fail.
pub fn generate_plugin_bundle(
    out_dir: &Path,
    spec: &PluginBundleSpec,
    target: PluginTarget,
    mode: DryRunMode,
) -> Result<PluginBundleReport, InstallError> {
    let mut planned: Vec<(PathBuf, String)> = Vec::new();
    let targets: &[PluginTarget] = match target {
        PluginTarget::All => &[
            PluginTarget::Antigravity,
            PluginTarget::ClaudeCode,
            PluginTarget::Cursor,
            PluginTarget::Codex,
        ],
        PluginTarget::Antigravity => &[PluginTarget::Antigravity],
        PluginTarget::ClaudeCode => &[PluginTarget::ClaudeCode],
        PluginTarget::Cursor => &[PluginTarget::Cursor],
        PluginTarget::Codex => &[PluginTarget::Codex],
    };

    for &eco in targets {
        match eco {
            PluginTarget::Antigravity => {
                let manifest = manifest_json(spec, "mcp_config.json");
                planned.push((
                    out_dir.join(".antigravity-plugin").join("plugin.json"),
                    pretty_json(&manifest)?,
                ));
                planned.push((
                    out_dir.join("mcp_config.json"),
                    spec.server.render_snippet(Client::Antigravity, &spec.name),
                ));
            }
            PluginTarget::ClaudeCode => {
                let manifest = manifest_json(spec, ".mcp.json");
                planned.push((
                    out_dir.join(".claude-plugin").join("plugin.json"),
                    pretty_json(&manifest)?,
                ));
                planned.push((
                    out_dir.join(".mcp.json"),
                    spec.server.render_snippet(Client::ClaudeCode, &spec.name),
                ));
            }
            PluginTarget::Cursor => {
                let manifest = manifest_json(spec, ".cursor/mcp.json");
                planned.push((
                    out_dir.join(".cursor-plugin").join("plugin.json"),
                    pretty_json(&manifest)?,
                ));
                planned.push((
                    out_dir.join(".cursor").join("mcp.json"),
                    spec.server.render_snippet(Client::Cursor, &spec.name),
                ));
            }
            PluginTarget::Codex => {
                let manifest = manifest_json(spec, ".codex/config.toml");
                planned.push((
                    out_dir.join(".codex-plugin").join("plugin.json"),
                    pretty_json(&manifest)?,
                ));
                let raw_codex = spec.server.render_snippet(Client::Codex, &spec.name);
                let toml_part = raw_codex
                    .split_once("# Or add to ~/.codex/config.toml:\n")
                    .map_or(raw_codex.as_str(), |(_, toml)| toml);
                planned.push((
                    out_dir.join(".codex").join("config.toml"),
                    toml_part.to_owned(),
                ));
            }
            PluginTarget::All => {}
        }
    }

    for asset in &spec.companions {
        let rel = match asset.kind {
            CompanionKind::Instruction => PathBuf::from("AGENTS.md"),
            CompanionKind::Rule => PathBuf::from("rules").join(format!("{}.md", asset.name)),
            CompanionKind::Agent => PathBuf::from("agents").join(format!("{}.md", asset.name)),
            CompanionKind::Skill => PathBuf::from("skills").join(&asset.name).join("SKILL.md"),
        };
        let content = if asset.content.ends_with('\n') {
            asset.content.clone()
        } else {
            format!("{}\n", asset.content)
        };
        planned.push((out_dir.join(rel), content));
    }

    let mut files = Vec::with_capacity(planned.len());
    for (path, content) in planned {
        if !mode.is_dry_run() {
            fsx::replace(&path, content.as_bytes()).map_err(|source| InstallError::Io {
                path: Some(path.clone()),
                context: "cannot write plugin bundle file".to_owned(),
                source,
            })?;
        }
        files.push(GeneratedFile {
            path,
            written: !mode.is_dry_run(),
        });
    }

    Ok(PluginBundleReport {
        root: out_dir.to_path_buf(),
        files,
    })
}

fn manifest_json(spec: &PluginBundleSpec, mcp_entry: &str) -> Value {
    let mut obj = serde_json::Map::new();
    obj.insert("name".to_owned(), json!(spec.name));
    obj.insert("version".to_owned(), json!(spec.version));
    obj.insert("description".to_owned(), json!(spec.description));
    if let Some(ref author) = spec.author {
        obj.insert("author".to_owned(), json!({ "name": author }));
    }
    obj.insert("mcpServers".to_owned(), json!(mcp_entry));
    let has_skills = spec
        .companions
        .iter()
        .any(|c| c.kind == CompanionKind::Skill);
    let has_agents = spec
        .companions
        .iter()
        .any(|c| c.kind == CompanionKind::Agent);
    let has_rules = spec
        .companions
        .iter()
        .any(|c| c.kind == CompanionKind::Rule);
    if has_skills {
        obj.insert("skills".to_owned(), json!("./skills/"));
    }
    if has_agents {
        obj.insert("agents".to_owned(), json!("./agents/"));
    }
    if has_rules {
        obj.insert("rules".to_owned(), json!("./rules/"));
    }
    Value::Object(obj)
}

fn pretty_json(value: &Value) -> Result<String, InstallError> {
    serde_json::to_string_pretty(value)
        .map(|s| format!("{s}\n"))
        .map_err(|source| InstallError::External {
            context: "cannot serialize plugin manifest JSON".to_owned(),
            source: Box::new(source),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_complete_multi_ecosystem_plugin_bundle() {
        let dir = tempfile::tempdir().unwrap();
        let spec = PluginBundleSpec {
            name: "demo-mcp".to_owned(),
            version: "0.2.0".to_owned(),
            description: "Demo MCP plugin".to_owned(),
            author: Some("Acme".to_owned()),
            server: ServerTarget::websocket_port("127.0.0.1", 8089, "/ws"),
            companions: vec![
                CompanionAsset::from_inline(
                    CompanionKind::Instruction,
                    "demo",
                    "Use demo-mcp tools.",
                ),
                CompanionAsset::from_inline(
                    CompanionKind::Skill,
                    "demo-skill",
                    "---\nname: demo-skill\n---\nHelp users.\n",
                ),
            ],
        };
        let report =
            generate_plugin_bundle(dir.path(), &spec, PluginTarget::All, DryRunMode::Apply)
                .unwrap();
        assert!(report.files.len() >= 10);
        assert!(dir.path().join(".antigravity-plugin/plugin.json").exists());
        assert!(dir.path().join(".claude-plugin/plugin.json").exists());
        assert!(dir.path().join(".cursor-plugin/plugin.json").exists());
        assert!(dir.path().join(".codex-plugin/plugin.json").exists());
        assert!(dir.path().join("skills/demo-skill/SKILL.md").exists());
    }
}
