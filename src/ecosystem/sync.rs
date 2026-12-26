//! Multi-client sync, workspace global+project resolution, safe project-write secret guards,
//! unified `.agents/skills/` Agent Skills Standard helpers, and versioned config history/rollback.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::core::apply::{Job, Scope, Task, perform, registered};
use crate::core::client::Client;
use crate::core::entry::{Entry, OverwriteMode};
use crate::core::env::Env;
use crate::core::error::InstallError;
use crate::core::paths::client_config_path;
use crate::core::report::ClientReport;
use crate::health::secrets::audit_env_secrets;
use crate::health::security::validate_safe_name;
use crate::storage::atomic::{self as fsx, DryRunMode};

use super::assets::{CompanionAsset, CompanionKind, CompanionReport, install_companions};

/// Outcome of synchronizing registered MCP servers from one source client to target clients.
#[derive(Clone, Debug)]
pub struct SyncReport {
    /// Source client ID read from.
    pub source_client: &'static str,
    /// Scope read and written (`User` or `Project`).
    pub scope: &'static str,
    /// Server names copied from `source_client`.
    pub synced_servers: Vec<String>,
    /// Per-target client install reports.
    pub target_reports: Vec<ClientReport>,
}

/// Secret-leakage check performed before writing a project-scoped (git-tracked) MCP config.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ProjectSecretFinding {
    /// Entry name containing a suspected plaintext credential.
    pub entry_name: String,
    /// Secret-redacted finding description.
    pub detail: String,
}

/// Checks `entries` for hardcoded credentials before writing a project-scoped config file.
///
/// Project configs (`.mcp.json`, `.cursor/mcp.json`, `.vscode/mcp.json`, `.agents/mcp_config.json`)
/// are commonly committed to version control; prefer `${ENV_VAR}` placeholders (`SecretRef`).
#[must_use]
pub fn guard_project_write(entries: &[Entry]) -> Vec<ProjectSecretFinding> {
    let mut findings = Vec::new();
    for entry in entries {
        for detail in audit_env_secrets(&entry.spec.env) {
            findings.push(ProjectSecretFinding {
                entry_name: entry.name.clone(),
                detail,
            });
        }
    }
    findings
}

/// Synchronizes stdio MCP server entries from `source` to every client in `targets` for `scope`.
///
/// Automatically translates across JSON (`mcpServers`, `servers`, `context_servers`, `mcp`,
/// `amp.mcpServers`, `mcp.servers`), TOML (`[mcp_servers.*]` / `[[mcp_servers]]`), and YAML
/// (`mcp_servers:` / `extensions:`) schemas. Refuses project-scoped writes if any synced entry
/// contains a plaintext secret in `env`.
///
/// # Errors
/// Returns [`InstallError`] if reading `source` fails or a project-scoped sync detects plaintext
/// secrets in `env`.
pub fn sync_clients(
    env: &Env,
    source: Client,
    targets: &[Client],
    scope: Scope,
    overwrite: OverwriteMode,
    mode: DryRunMode,
) -> Result<SyncReport, InstallError> {
    let existing = registered(env, source, scope)?;
    let entries: Vec<Entry> = existing
        .into_iter()
        .filter_map(|(name, spec)| spec.map(|spec| Entry { name, spec }))
        .collect();
    if scope == Scope::Project {
        let leaks = guard_project_write(&entries);
        if !leaks.is_empty() {
            let summary = leaks
                .iter()
                .map(|f| format!("{}: {}", f.entry_name, f.detail))
                .collect::<Vec<_>>()
                .join("; ");
            return Err(InstallError::ConfigRead(format!(
                "refusing project-scoped sync containing plaintext secrets ({summary})"
            )));
        }
    }
    let synced_servers: Vec<String> = entries.iter().map(|e| e.name.clone()).collect();
    let job = Job {
        env,
        scope,
        dry_run: mode.is_dry_run(),
    };
    let task = Task::Install {
        entries: &entries,
        force: overwrite.is_overwrite(),
    };
    let target_reports = targets
        .iter()
        .copied()
        .filter(|&c| c != source)
        .map(|client| perform(&job, client, &task))
        .collect();
    Ok(SyncReport {
        source_client: source.id(),
        scope: match scope {
            Scope::User => "user",
            Scope::Project => "project",
        },
        synced_servers,
        target_reports,
    })
}

/// Global + project merged MCP view for a single client inside a workspace.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ClientWorkspaceState {
    /// Canonical client slug (for example `antigravity`, `cursor`, or `warp`).
    pub client_id: &'static str,
    /// Human-readable client title.
    pub title: &'static str,
    /// Server names configured at user (global) scope.
    pub user_servers: Vec<String>,
    /// Server names configured at project scope.
    pub project_servers: Vec<String>,
    /// Effective merged server names (`project` overrides `user`).
    pub effective_servers: Vec<String>,
    /// Server names defined in both scopes with differing [`crate::core::entry::LaunchSpec`]s (shadowing conflict).
    pub shadowed_conflicts: Vec<String>,
    /// Non-fatal read error encountered while inspecting either scope, if any.
    pub read_errors: Vec<String>,
}

/// Unified workspace overview across global + project configs and installed Agent Skills.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct WorkspaceOverview {
    /// Workspace root directory (`env.cwd`).
    pub workspace_root: PathBuf,
    /// Per-client merged MCP server states and scope conflicts.
    pub clients: Vec<ClientWorkspaceState>,
    /// Installed skill names in user `~/.agents/skills/`.
    pub user_agent_skills: Vec<String>,
    /// Installed skill names in project `.agents/skills/`.
    pub project_agent_skills: Vec<String>,
}

/// Builds a unified global + project workspace overview for `clients` without modifying disk.
#[must_use]
pub fn workspace_overview(env: &Env, clients: &[Client]) -> WorkspaceOverview {
    let mut states = Vec::with_capacity(clients.len());
    for &client in clients {
        let mut read_errors = Vec::new();
        let user_map = match registered(env, client, Scope::User) {
            Ok(map) => map,
            Err(err) => {
                read_errors.push(format!("user scope: {err}"));
                BTreeMap::new()
            }
        };
        let proj_map = match registered(env, client, Scope::Project) {
            Ok(map) => map,
            Err(err) => {
                read_errors.push(format!("project scope: {err}"));
                BTreeMap::new()
            }
        };
        let user_servers: Vec<String> = user_map.keys().cloned().collect();
        let project_servers: Vec<String> = proj_map.keys().cloned().collect();
        let mut effective = BTreeMap::new();
        for (k, v) in &user_map {
            effective.insert(k.clone(), v.clone());
        }
        let mut shadowed_conflicts = Vec::new();
        for (k, proj_spec) in &proj_map {
            if let Some(user_spec) = user_map.get(k)
                && user_spec != proj_spec
            {
                shadowed_conflicts.push(k.clone());
            }
            effective.insert(k.clone(), proj_spec.clone());
        }
        states.push(ClientWorkspaceState {
            client_id: client.id(),
            title: client.title(),
            user_servers,
            project_servers,
            effective_servers: effective.into_keys().collect(),
            shadowed_conflicts,
            read_errors,
        });
    }
    WorkspaceOverview {
        workspace_root: env.cwd.clone(),
        clients: states,
        user_agent_skills: list_agent_skills(env, Scope::User),
        project_agent_skills: list_agent_skills(env, Scope::Project),
    }
}

/// Returns the unified Agent Skills Standard path (`~/.agents/skills/<name>/SKILL.md` or
/// `<cwd>/.agents/skills/<name>/SKILL.md`).
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if `skill_name` fails identifier validation.
pub fn agent_skill_path(
    env: &Env,
    scope: Scope,
    skill_name: &str,
) -> Result<PathBuf, InstallError> {
    validate_safe_name(skill_name)?;
    let base = match scope {
        Scope::User => env.home.join(".agents").join("skills"),
        Scope::Project => env.cwd.join(".agents").join("skills"),
    };
    Ok(base.join(skill_name).join("SKILL.md"))
}

/// Installs a skill into the unified Agent Skills Standard directory (`.agents/skills/<name>/SKILL.md`)
/// and optionally mirrors it to selected native clients (Antigravity, Cursor, Claude Code, Codex,
/// Gemini CLI, OpenCode).
///
/// # Errors
/// Returns [`InstallError`] if validation or atomic file writing fails.
pub fn install_agent_skill(
    env: &Env,
    scope: Scope,
    skill_name: &str,
    skill_markdown: &str,
    mirror_clients: &[Client],
    mode: DryRunMode,
) -> Result<(PathBuf, Vec<CompanionReport>), InstallError> {
    let unified_path = agent_skill_path(env, scope, skill_name)?;
    let normalized = if skill_markdown.ends_with('\n') {
        skill_markdown.to_owned()
    } else {
        format!("{skill_markdown}\n")
    };
    if !mode.is_dry_run() {
        fsx::replace(&unified_path, normalized.as_bytes()).map_err(|source| InstallError::Io {
            path: Some(unified_path.clone()),
            context: "cannot write unified Agent Skill".to_owned(),
            source,
        })?;
    }
    let reports = if mirror_clients.is_empty() {
        Vec::new()
    } else {
        let asset = CompanionAsset::from_inline(CompanionKind::Skill, skill_name, normalized);
        install_companions(env, mirror_clients, scope, &[asset], mode)?
    };
    Ok((unified_path, reports))
}

/// Lists skill names installed in the unified `.agents/skills/` directory for `scope`.
#[must_use]
pub fn list_agent_skills(env: &Env, scope: Scope) -> Vec<String> {
    let dir = match scope {
        Scope::User => env.home.join(".agents").join("skills"),
        Scope::Project => env.cwd.join(".agents").join("skills"),
    };
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == ErrorKind::NotFound => return Vec::new(),
        Err(err) => {
            tracing::debug!(path = %dir.display(), error = %err, "cannot read .agents/skills dir");
            return Vec::new();
        }
    };
    let mut names = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && path.join("SKILL.md").is_file() {
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    names.sort();
    names
}

/// Removes a skill from the unified `.agents/skills/<name>/SKILL.md` directory.
///
/// # Errors
/// Returns [`InstallError`] if validation or removal fails.
pub fn remove_agent_skill(
    env: &Env,
    scope: Scope,
    skill_name: &str,
    mode: DryRunMode,
) -> Result<bool, InstallError> {
    let skill_file = agent_skill_path(env, scope, skill_name)?;
    if !skill_file.exists() {
        return Ok(false);
    }
    if !mode.is_dry_run() {
        fs::remove_file(&skill_file).map_err(|source| InstallError::Io {
            path: Some(skill_file.clone()),
            context: "cannot remove Agent Skill file".to_owned(),
            source,
        })?;
        if let Some(parent) = skill_file.parent()
            && let Err(err) = fs::remove_dir(parent)
            && err.kind() != ErrorKind::DirectoryNotEmpty
            && err.kind() != ErrorKind::NotFound
        {
            tracing::debug!(path = %parent.display(), error = %err, "cannot remove skill folder");
        }
    }
    Ok(true)
}

/// Metadata for a versioned configuration history snapshot stored for multi-step rollback.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct HistorySnapshot {
    /// Snapshot identifier (`<unix_ms>-<label>`).
    pub id: String,
    /// Client ID (`antigravity`, `cursor`, etc.).
    pub client_id: &'static str,
    /// Path to the stored snapshot file.
    pub snapshot_path: PathBuf,
    /// Size of the snapshot in bytes.
    pub bytes: u64,
}

fn history_dir(env: &Env, client: Client) -> PathBuf {
    env.data_dir
        .join("mcp-dock-lib-rs")
        .join("history")
        .join(client.id())
}

/// Saves a timestamped snapshot of `client`'s current config in `scope` for multi-version rollback.
///
/// Returns `Ok(None)` when the client config does not exist yet.
///
/// # Errors
/// Returns [`InstallError`] if `label` is invalid or reading/writing the snapshot fails.
pub fn save_history_snapshot(
    env: &Env,
    client: Client,
    scope: Scope,
    label: &str,
) -> Result<Option<HistorySnapshot>, InstallError> {
    validate_safe_name(label)?;
    let Some(src) = client_config_path(env, client, scope) else {
        return Ok(None);
    };
    let bytes = match fs::read(&src) {
        Ok(data) => data,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(InstallError::Io {
                path: Some(src),
                context: "cannot read client config for snapshot".to_owned(),
                source,
            });
        }
    };
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let id = format!("{stamp}-{label}");
    let dest = history_dir(env, client).join(format!("{id}.bak"));
    fsx::replace(&dest, &bytes).map_err(|source| InstallError::Io {
        path: Some(dest.clone()),
        context: "cannot write config history snapshot".to_owned(),
        source,
    })?;
    Ok(Some(HistorySnapshot {
        id,
        client_id: client.id(),
        snapshot_path: dest,
        bytes: bytes.len() as u64,
    }))
}

/// Lists stored history snapshots for `client`, newest first.
#[must_use]
pub fn list_history_snapshots(env: &Env, client: Client) -> Vec<HistorySnapshot> {
    let dir = history_dir(env, client);
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == ErrorKind::NotFound => return Vec::new(),
        Err(err) => {
            tracing::debug!(path = %dir.display(), error = %err, "cannot read snapshot history dir");
            return Vec::new();
        }
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("bak") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let bytes = entry.metadata().map_or(0, |m| m.len());
        out.push(HistorySnapshot {
            id: stem.to_owned(),
            client_id: client.id(),
            snapshot_path: path,
            bytes,
        });
    }
    out.sort_by(|a, b| b.id.cmp(&a.id));
    out
}

/// Restores `client`'s config in `scope` from a named history snapshot (`snapshot_id`) atomically.
///
/// # Errors
/// Returns [`InstallError`] if the client has no config path, the snapshot is missing, or writing
/// fails.
pub fn rollback_to_snapshot(
    env: &Env,
    client: Client,
    scope: Scope,
    snapshot_id: &str,
) -> Result<PathBuf, InstallError> {
    validate_safe_name(snapshot_id)?;
    let target = client_config_path(env, client, scope).ok_or_else(|| {
        InstallError::ConfigRead(format!(
            "{} has no config path for scope {scope:?}",
            client.title()
        ))
    })?;
    let snap = history_dir(env, client).join(format!("{snapshot_id}.bak"));
    let data = fs::read(&snap).map_err(|source| InstallError::Io {
        path: Some(snap),
        context: "cannot read history snapshot".to_owned(),
        source,
    })?;
    fsx::replace(&target, &data).map_err(|source| InstallError::Io {
        path: Some(target.clone()),
        context: "cannot restore history snapshot".to_owned(),
        source,
    })?;
    Ok(target)
}

/// Checks whether a project-scoped install path is safe and installs `entries` only when zero
/// plaintext secrets exist.
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if any entry contains a plaintext secret in `env`.
pub fn safe_install_project(
    env: &Env,
    clients: &[Client],
    entries: &[Entry],
    overwrite: OverwriteMode,
    mode: DryRunMode,
) -> Result<Vec<ClientReport>, InstallError> {
    let leaks = guard_project_write(entries);
    if !leaks.is_empty() {
        let summary = leaks
            .iter()
            .map(|f| format!("{}: {}", f.entry_name, f.detail))
            .collect::<Vec<_>>()
            .join("; ");
        return Err(InstallError::ConfigRead(format!(
            "blocked project-scoped install containing plaintext secrets ({summary})"
        )));
    }
    let job = Job {
        env,
        scope: Scope::Project,
        dry_run: mode.is_dry_run(),
    };
    let task = Task::Install {
        entries,
        force: overwrite.is_overwrite(),
    };
    Ok(clients.iter().map(|&c| perform(&job, c, &task)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::entry::LaunchSpec;
    use crate::core::env::Os;

    #[test]
    fn syncs_servers_builds_workspace_overview_manages_skills_and_history() {
        let dir = tempfile::tempdir().expect("tempdir");
        let env = Env::rooted(dir.path(), Os::Mac);

        // Install into Antigravity, then sync to Cursor + Zed + Warp
        let d = crate::dock("demo-mcp", ["mcp"])
            .command("/opt/bin/demo-mcp")
            .with_env(env.clone());
        d.install_to([Client::Antigravity]).expect("install source");

        let synced = sync_clients(
            &env,
            Client::Antigravity,
            &[Client::Cursor, Client::Zed, Client::Warp],
            Scope::User,
            OverwriteMode::Overwrite,
            DryRunMode::Apply,
        )
        .expect("sync");
        assert_eq!(synced.source_client, "antigravity");
        assert_eq!(synced.scope, "user");
        assert_eq!(synced.synced_servers, vec!["demo-mcp"]);
        assert_eq!(synced.target_reports.len(), 3);

        // Versioned history snapshot + rollback
        let snap = save_history_snapshot(&env, Client::Cursor, Scope::User, "before-edit")
            .expect("snapshot")
            .expect("snapshot created");
        assert!(snap.bytes > 0);
        let history = list_history_snapshots(&env, Client::Cursor);
        assert_eq!(history.len(), 1);
        let cursor_path = client_config_path(&env, Client::Cursor, Scope::User).expect("path");
        fs::write(&cursor_path, "{}\n").expect("clobber");
        rollback_to_snapshot(&env, Client::Cursor, Scope::User, &snap.id).expect("rollback");
        assert!(
            fs::read_to_string(&cursor_path)
                .expect("read")
                .contains("demo-mcp")
        );

        // Unified .agents/skills/ standard
        let (skill_path, mirror) = install_agent_skill(
            &env,
            Scope::Project,
            "sbrs-testing",
            "---\nname: sbrs-testing\n---\n# Test\n",
            &[Client::Antigravity, Client::Cursor],
            DryRunMode::Apply,
        )
        .expect("install skill");
        assert!(skill_path.exists());
        assert_eq!(mirror.len(), 2);
        assert_eq!(
            list_agent_skills(&env, Scope::Project),
            vec!["sbrs-testing"]
        );

        // Safe project-write secret guard blocks plaintext API keys
        let leaky = [Entry {
            name: "leaky".to_owned(),
            spec: LaunchSpec {
                command: "/opt/bin/leaky".to_owned(),
                args: vec![],
                env: BTreeMap::from([(
                    "API_KEY".to_owned(),
                    "sk-plaintextsecret12345678".to_owned(),
                )]),
            },
        }];
        assert!(
            safe_install_project(
                &env,
                &[Client::Cursor],
                &leaky,
                OverwriteMode::Preserve,
                DryRunMode::Apply,
            )
            .is_err(),
            "plaintext secret must be blocked in project scope"
        );

        // Workspace overview merges global + project & flags shadowing
        let overview = workspace_overview(&env, &[Client::Antigravity, Client::Cursor]);
        assert_eq!(overview.project_agent_skills, vec!["sbrs-testing"]);
        assert_eq!(overview.clients[0].user_servers, vec!["demo-mcp"]);

        assert!(
            remove_agent_skill(&env, Scope::Project, "sbrs-testing", DryRunMode::Apply)
                .expect("remove skill")
        );
    }
}
