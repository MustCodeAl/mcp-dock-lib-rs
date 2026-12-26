//! Companion instruction, rule, skill, and agent file installer for MCP installations.
//!
//! Lets MCP developers ship (inline or imported from disk) AI instructions (`AGENTS.md`,
//! `CLAUDE.md`, `.github/copilot-instructions.md`), rules (`.cursor/rules/<name>.mdc`,
//! `.agents/rules/<name>.md`), skills (`SKILL.md`), and agent definitions alongside their MCP
//! server registration. Shared markdown files use explicit `<!-- mcp-dock:<name>:begin -->` /
//! `end` markers so user-authored text is never clobbered.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::core::apply::Scope;
use crate::core::client::Client;
use crate::core::env::Env;
use crate::core::error::InstallError;
use crate::storage::atomic::{self as fsx, DryRunMode};

/// Kind of companion guidance file installed alongside an MCP server.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CompanionKind {
    /// Repository or global instruction block (`AGENTS.md`, `CLAUDE.md`, Copilot instructions).
    Instruction,
    /// Rule file (`.cursor/rules/<name>.mdc`, `.agents/rules/<name>.md`).
    Rule,
    /// Agent definition markdown (`agents/<name>.md`, `.claude/agents/<name>.md`).
    Agent,
    /// Skill definition (`skills/<name>/SKILL.md`).
    Skill,
}

/// Companion asset sourced either inline or imported from an existing local file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompanionAsset {
    /// Asset kind determining target path conventions per client.
    pub kind: CompanionKind,
    /// Short slug identifier (letters, digits, `-`, `_`).
    pub name: String,
    /// Markdown (or `.mdc`) content written to each client target.
    pub content: String,
}

impl CompanionAsset {
    /// Creates an asset from inline text (e.g. `include_str!` or generated instructions).
    #[must_use]
    pub fn from_inline(
        kind: CompanionKind,
        name: impl Into<String>,
        content: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            name: sanitize_slug(&name.into()),
            content: content.into(),
        }
    }

    /// Imports an existing instruction, rule, agent, or skill file from `path`.
    ///
    /// # Errors
    /// Returns [`InstallError::ConfigRead`] if reading `path` fails.
    pub fn from_file(
        kind: CompanionKind,
        name: impl Into<String>,
        path: &Path,
    ) -> Result<Self, InstallError> {
        let content = fs::read_to_string(path).map_err(|source| InstallError::Io {
            path: Some(path.to_path_buf()),
            context: "cannot read companion file".to_owned(),
            source,
        })?;
        Ok(Self::from_inline(kind, name, content))
    }
}

/// Outcome of installing or removing one companion asset for one client.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CompanionReport {
    /// Target client ID.
    pub client: &'static str,
    /// Asset kind.
    pub kind: CompanionKind,
    /// Asset slug name.
    pub name: String,
    /// Resolved target file path.
    pub path: PathBuf,
    /// Action taken (`installed`, `updated`, `unchanged`, `removed`, `dry-run`, `skipped`).
    pub status: &'static str,
}

/// Computes the conventional destination path for `asset` in `client` and `scope`.
#[must_use]
pub fn companion_path(
    env: &Env,
    client: Client,
    scope: Scope,
    asset: &CompanionAsset,
) -> Option<PathBuf> {
    let base = match scope {
        Scope::Project => &env.cwd,
        Scope::User => &env.home,
    };
    let name = &asset.name;
    let rel = match (client, asset.kind) {
        (Client::ClaudeCode, CompanionKind::Instruction) => match scope {
            Scope::Project => "CLAUDE.md".to_owned(),
            Scope::User => ".claude/CLAUDE.md".to_owned(),
        },
        (Client::ClaudeCode, CompanionKind::Rule) => format!(".claude/rules/{name}.md"),
        (Client::ClaudeCode, CompanionKind::Agent) => format!(".claude/agents/{name}.md"),
        (Client::ClaudeCode, CompanionKind::Skill) => format!(".claude/skills/{name}/SKILL.md"),

        (Client::Cursor, CompanionKind::Instruction) => "AGENTS.md".to_owned(),
        (Client::Cursor, CompanionKind::Rule) => format!(".cursor/rules/{name}.mdc"),
        (Client::Cursor, CompanionKind::Agent) => format!(".cursor/agents/{name}.md"),
        (Client::Cursor, CompanionKind::Skill) => format!(".cursor/skills/{name}/SKILL.md"),

        (Client::Antigravity, CompanionKind::Instruction) => match scope {
            Scope::Project => "AGENTS.md".to_owned(),
            Scope::User => ".gemini/GEMINI.md".to_owned(),
        },
        (Client::Antigravity, CompanionKind::Rule) => format!(".agents/rules/{name}.md"),
        (Client::Antigravity, CompanionKind::Agent) => format!(".agents/agents/{name}.md"),
        (Client::Antigravity, CompanionKind::Skill) => format!(".agents/skills/{name}/SKILL.md"),

        (Client::Codex, CompanionKind::Instruction) => match scope {
            Scope::Project => "AGENTS.md".to_owned(),
            Scope::User => ".codex/AGENTS.md".to_owned(),
        },
        (Client::Codex, CompanionKind::Rule) => format!(".codex/rules/{name}.md"),
        (Client::Codex, CompanionKind::Agent) => format!(".codex/agents/{name}.md"),
        (Client::Codex, CompanionKind::Skill) => format!(".codex/skills/{name}/SKILL.md"),

        (Client::Copilot | Client::Vscode | Client::VscodeInsiders, CompanionKind::Instruction) => {
            ".github/copilot-instructions.md".to_owned()
        }
        (Client::Copilot | Client::Vscode | Client::VscodeInsiders, CompanionKind::Rule) => {
            format!(".github/instructions/{name}.instructions.md")
        }
        (Client::Windsurf, CompanionKind::Rule) => format!(".windsurf/rules/{name}.md"),
        (Client::Jetbrains, CompanionKind::Instruction) => ".junie/guidelines.md".to_owned(),

        (_, CompanionKind::Instruction) => "AGENTS.md".to_owned(),
        (_, CompanionKind::Rule) => format!(".agents/rules/{name}.md"),
        (_, CompanionKind::Agent) => format!(".agents/agents/{name}.md"),
        (_, CompanionKind::Skill) => format!(".agents/skills/{name}/SKILL.md"),
    };
    Some(base.join(rel))
}

/// Installs all `assets` for `clients` in `scope`. Instruction files are merged using managed
/// `<!-- mcp-dock:<name>:begin -->` / `<!-- mcp-dock:<name>:end -->` blocks so existing user
/// instructions remain untouched.
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if reading or writing a target file fails.
pub fn install_companions(
    env: &Env,
    clients: &[Client],
    scope: Scope,
    assets: &[CompanionAsset],
    mode: DryRunMode,
) -> Result<Vec<CompanionReport>, InstallError> {
    let mut reports = Vec::new();
    for &client in clients {
        for asset in assets {
            let Some(path) = companion_path(env, client, scope, asset) else {
                continue;
            };
            let is_shared_instruction = asset.kind == CompanionKind::Instruction;
            let next_content = if is_shared_instruction {
                let existing = if path.exists() {
                    fs::read_to_string(&path).map_err(|source| InstallError::Io {
                        path: Some(path.clone()),
                        context: "cannot read companion file".to_owned(),
                        source,
                    })?
                } else {
                    String::new()
                };
                upsert_managed_block(&existing, &asset.name, &asset.content)
            } else {
                ensure_trailing_newline(&asset.content)
            };

            let prev = match fs::read_to_string(&path) {
                Ok(text) => Some(text),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
                Err(err) => {
                    tracing::debug!(path = %path.display(), error = %err, "cannot read existing companion file");
                    None
                }
            };
            let status = if prev.as_deref() == Some(next_content.as_str()) {
                "unchanged"
            } else if mode.is_dry_run() {
                "dry-run"
            } else {
                fsx::replace(&path, next_content.as_bytes()).map_err(|source| {
                    InstallError::Io {
                        path: Some(path.clone()),
                        context: "cannot write companion file".to_owned(),
                        source,
                    }
                })?;
                if prev.is_some() {
                    "updated"
                } else {
                    "installed"
                }
            };
            reports.push(CompanionReport {
                client: client.id(),
                kind: asset.kind,
                name: asset.name.clone(),
                path,
                status,
            });
        }
    }
    Ok(reports)
}

/// Removes managed instruction blocks or dedicated rule/agent/skill files created by
/// [`install_companions`].
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if reading, updating, or removing a target file fails.
pub fn remove_companions(
    env: &Env,
    clients: &[Client],
    scope: Scope,
    assets: &[CompanionAsset],
    mode: DryRunMode,
) -> Result<Vec<CompanionReport>, InstallError> {
    let mut reports = Vec::new();
    for &client in clients {
        for asset in assets {
            let Some(path) = companion_path(env, client, scope, asset) else {
                continue;
            };
            if !path.exists() {
                reports.push(CompanionReport {
                    client: client.id(),
                    kind: asset.kind,
                    name: asset.name.clone(),
                    path,
                    status: "skipped",
                });
                continue;
            }
            if asset.kind == CompanionKind::Instruction {
                let existing = fs::read_to_string(&path).map_err(|source| InstallError::Io {
                    path: Some(path.clone()),
                    context: "cannot read companion file".to_owned(),
                    source,
                })?;
                let Some(updated) = remove_managed_block(&existing, &asset.name) else {
                    reports.push(CompanionReport {
                        client: client.id(),
                        kind: asset.kind,
                        name: asset.name.clone(),
                        path,
                        status: "skipped",
                    });
                    continue;
                };
                if !mode.is_dry_run() {
                    fsx::replace(&path, updated.as_bytes()).map_err(|source| InstallError::Io {
                        path: Some(path.clone()),
                        context: "cannot update companion file".to_owned(),
                        source,
                    })?;
                }
            } else if !mode.is_dry_run() {
                fs::remove_file(&path).map_err(|source| InstallError::Io {
                    path: Some(path.clone()),
                    context: "cannot remove companion file".to_owned(),
                    source,
                })?;
            }
            reports.push(CompanionReport {
                client: client.id(),
                kind: asset.kind,
                name: asset.name.clone(),
                path,
                status: if mode.is_dry_run() {
                    "dry-run"
                } else {
                    "removed"
                },
            });
        }
    }
    Ok(reports)
}

fn upsert_managed_block(existing: &str, name: &str, body: &str) -> String {
    let begin = format!("<!-- mcp-dock:{name}:begin -->");
    let end = format!("<!-- mcp-dock:{name}:end -->");
    let block = format!("{begin}\n{}\n{end}", body.trim_end());
    if let Some(start) = existing.find(&begin)
        && let Some(end_rel) = existing[start..].find(&end)
    {
        let end_idx = start + end_rel + end.len();
        let mut out = String::with_capacity(existing.len() + block.len());
        out.push_str(&existing[..start]);
        out.push_str(&block);
        out.push_str(&existing[end_idx..]);
        return ensure_trailing_newline(&out);
    }
    if existing.trim().is_empty() {
        format!("{block}\n")
    } else {
        format!("{}\n\n{block}\n", existing.trim_end())
    }
}

fn remove_managed_block(existing: &str, name: &str) -> Option<String> {
    let begin = format!("<!-- mcp-dock:{name}:begin -->");
    let end = format!("<!-- mcp-dock:{name}:end -->");
    let start = existing.find(&begin)?;
    let end_rel = existing[start..].find(&end)?;
    let end_idx = start + end_rel + end.len();
    let before = existing[..start].trim_end();
    let after = existing[end_idx..].trim_start();
    let combined = match (before.is_empty(), after.is_empty()) {
        (true, true) => String::new(),
        (true, false) => ensure_trailing_newline(after),
        (false, true) => ensure_trailing_newline(before),
        (false, false) => format!("{before}\n\n{}", ensure_trailing_newline(after)),
    };
    Some(combined)
}

fn ensure_trailing_newline(text: &str) -> String {
    if text.ends_with('\n') {
        text.to_owned()
    } else {
        format!("{text}\n")
    }
}

fn sanitize_slug(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('-');
    if trimmed.is_empty() {
        "mcp-asset".to_owned()
    } else {
        trimmed.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::env::Os;

    #[test]
    fn installs_updates_and_removes_instructions_rules_and_agents_safely() {
        let dir = tempfile::tempdir().unwrap();
        let env = Env::rooted(dir.path(), Os::Mac);
        let agents_md = dir.path().join("project").join("AGENTS.md");
        fs::create_dir_all(agents_md.parent().unwrap()).unwrap();
        fs::write(&agents_md, "# Existing Project Rules\n\nKeep me.\n").unwrap();

        let src_rule = dir.path().join("source.mdc");
        fs::write(&src_rule, "Use demo MCP first.\n").unwrap();

        let assets = vec![
            CompanionAsset::from_inline(CompanionKind::Instruction, "demo", "Call `demo_check`."),
            CompanionAsset::from_file(CompanionKind::Rule, "demo", &src_rule).unwrap(),
            CompanionAsset::from_inline(CompanionKind::Agent, "demo-helper", "# Helper Agent"),
        ];

        let installed = install_companions(
            &env,
            &[Client::Cursor],
            Scope::Project,
            &assets,
            DryRunMode::Apply,
        )
        .unwrap();
        assert_eq!(installed.len(), 3);
        let text = fs::read_to_string(&agents_md).unwrap();
        assert!(text.contains("Keep me."));
        assert!(text.contains("Call `demo_check`."));

        let removed = remove_companions(
            &env,
            &[Client::Cursor],
            Scope::Project,
            &assets,
            DryRunMode::Apply,
        )
        .unwrap();
        assert_eq!(removed.len(), 3);
        let after = fs::read_to_string(&agents_md).unwrap();
        assert!(after.contains("Keep me."));
        assert!(!after.contains("demo_check"));
    }
}
