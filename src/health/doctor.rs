//! Doctor diagnostics, automatic zero-config audit, and atomic repair across MCP clients.
//!
//! Provides two workflows:
//! - [`diagnose`] / [`doctor_fix`]: validate and repair known desired [`Entry`] definitions.
//! - [`audit_all_clients`]: **automatic problematic-install detection** requiring zero prior
//!   server list. Flags missing binaries, broken symlinks, malformed configs (with line/col),
//!   wrong root keys, duplicate user/project shadowing, legacy config paths, hardcoded plaintext
//!   secrets (always redacted), insecure cleartext remote URLs, overly permissive Unix file modes,
//!   unpinned `npx` packages / missing `-y`, shell wrapper injection risks, and cross-client skew.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

pub use super::doctor_audit::{AuditIssue, AuditIssueCode, AuditReport, IssueSeverity};

use crate::core::apply::{Job, Scope, Task, perform, registered};
use crate::core::client::{Client, Kind};
use crate::core::entry::{Entry, Existing, LaunchSpec};
use crate::core::env::{Env, homebrew_prefix};
use crate::core::error::{InstallError, extract_line_col};
use crate::core::report::{Problem, Status};

use super::doctor_audit::{
    AuditContext, EntrySecurityFlags, audit_server_entry, finalize_audit_report,
    inspect_raw_config, record_cross_client_skew,
};
use super::security::{inspect_npx_args, is_insecure_remote_url, is_shell_wrapper};

/// Severity of one [`DoctorFinding`].
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DoctorSeverity {
    /// Entry is valid and matches the desired spec.
    Ok,
    /// Non-blocking issue (e.g. drifted arguments, stale Homebrew Cellar path).
    Warning,
    /// Broken install (missing binary, unreadable/corrupt config, or missing client CLI).
    Error,
}

/// Machine-readable category of a [`DoctorFinding`].
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum DoctorIssueKind {
    /// Entry is registered and its executable exists.
    Healthy,
    /// Entry's command points to a path that does not exist on disk.
    MissingBinary,
    /// Entry points inside a Homebrew Cellar folder instead of the stable `PREFIX/bin/` symlink.
    StaleHomebrewCellar,
    /// Entry exists, but its command, args, or env differ from the desired [`Entry`].
    DriftedEntry,
    /// Client config file failed to parse or cannot be read.
    ConfigError,
    /// Client relies on a CLI tool (e.g. `claude`) that was not found on `PATH`.
    MissingCli,
    /// Entry exists in the config but is not a readable stdio server (e.g. remote URL).
    NonStdioEntry,
}

/// Single diagnostic finding emitted by [`diagnose`] or [`doctor_fix`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct DoctorFinding {
    /// Client identifier (`cursor`, `jetbrains`, `mcphub-nvim`, `claude`, etc.).
    pub client: &'static str,
    /// Entry name inspected, if scoped to one server entry.
    pub entry_name: Option<String>,
    /// Diagnostic severity.
    pub severity: DoctorSeverity,
    /// Specific issue classification.
    pub kind: DoctorIssueKind,
    /// Config path inspected, when known.
    pub config_path: Option<PathBuf>,
    /// Human-readable explanation.
    pub message: String,
    /// Suggested remediation step.
    pub suggested_fix: Option<String>,
    /// `true` when [`doctor_fix`] repaired this finding.
    pub fixed: bool,
}

/// Aggregated result from [`diagnose`] or [`doctor_fix`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct DoctorReport {
    /// All findings across inspected clients.
    pub findings: Vec<DoctorFinding>,
    /// Number of entries verified healthy (or successfully repaired).
    pub healthy_count: usize,
    /// Number of warning findings remaining.
    pub warning_count: usize,
    /// Number of error findings remaining.
    pub error_count: usize,
    /// Number of entries automatically repaired by [`doctor_fix`].
    pub fixed_count: usize,
}

impl DoctorReport {
    /// Returns `true` when zero errors remain.
    #[must_use]
    pub const fn is_ok(&self) -> bool {
        self.error_count == 0
    }
}

/// Controls whether [`doctor_fix`] persists repairs or only previews them.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum RepairMode {
    /// Persist configuration repairs atomically to disk.
    #[default]
    Apply,
    /// Preview planned repairs without modifying disk or running client CLIs.
    DryRun,
}

impl RepairMode {
    /// Returns `true` when operating in preview-only dry-run mode.
    #[must_use]
    pub const fn is_preview(self) -> bool {
        matches!(self, Self::DryRun)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DoctorRunMode {
    DiagnoseOnly,
    Fix(RepairMode),
}

#[derive(Clone, Copy)]
struct FindingContext<'a> {
    client: Client,
    config_path: Option<&'a Path>,
}

impl FindingContext<'_> {
    fn build(
        self,
        entry_name: Option<&str>,
        severity: DoctorSeverity,
        kind: DoctorIssueKind,
        message: impl Into<String>,
        suggested_fix: Option<String>,
    ) -> DoctorFinding {
        DoctorFinding {
            client: self.client.id(),
            entry_name: entry_name.map(str::to_owned),
            severity,
            kind,
            config_path: self.config_path.map(Path::to_path_buf),
            message: message.into(),
            suggested_fix,
            fixed: false,
        }
    }
}

/// Diagnoses all `desired` MCP entries across `clients` without modifying disk.
#[must_use]
pub fn diagnose(env: &Env, clients: &[Client], scope: Scope, desired: &[Entry]) -> DoctorReport {
    run_doctor(env, clients, scope, desired, DoctorRunMode::DiagnoseOnly)
}

/// Diagnoses and repairs broken, stale-Cellar, or drifted stdio registrations across `clients`.
#[must_use]
pub fn doctor_fix(
    env: &Env,
    clients: &[Client],
    scope: Scope,
    desired: &[Entry],
    mode: RepairMode,
) -> DoctorReport {
    run_doctor(env, clients, scope, desired, DoctorRunMode::Fix(mode))
}

fn classify_entry_issue(
    entry: &Entry,
    spec: &LaunchSpec,
) -> Option<(DoctorSeverity, DoctorIssueKind, String)> {
    let cmd_path = Path::new(&spec.command);
    let looks_like_path = spec.command.contains('/') || spec.command.contains('\\');
    if looks_like_path && !cmd_path.exists() {
        return Some((
            DoctorSeverity::Error,
            DoctorIssueKind::MissingBinary,
            format!("command `{}` does not exist on disk", spec.command),
        ));
    }
    if homebrew_prefix(cmd_path).is_some() {
        return Some((
            DoctorSeverity::Warning,
            DoctorIssueKind::StaleHomebrewCellar,
            format!(
                "command `{}` points into a versioned Homebrew Cellar folder instead of a stable PREFIX/bin symlink",
                spec.command
            ),
        ));
    }
    if spec != &entry.spec {
        return Some((
            DoctorSeverity::Warning,
            DoctorIssueKind::DriftedEntry,
            format!("`{}` differs from the current binary/args/env", entry.name),
        ));
    }
    None
}

fn inspect_desired_entry(
    env: &Env,
    scope: Scope,
    ctx: FindingContext<'_>,
    entry: &Entry,
    found: Option<&LaunchSpec>,
    run_mode: DoctorRunMode,
    fixed_count: &mut usize,
) -> DoctorFinding {
    let Some(spec) = found else {
        return ctx.build(
            Some(&entry.name),
            DoctorSeverity::Warning,
            DoctorIssueKind::NonStdioEntry,
            format!(
                "`{}` is registered as a non-stdio or unreadable entry",
                entry.name
            ),
            Some(format!(
                "Reinstall with force if you want to replace `{}` with a stdio binary.",
                entry.name
            )),
        );
    };
    let Some((severity, kind, message)) = classify_entry_issue(entry, spec) else {
        return ctx.build(
            Some(&entry.name),
            DoctorSeverity::Ok,
            DoctorIssueKind::Healthy,
            format!("`{}` is healthy", entry.name),
            None,
        );
    };
    if let DoctorRunMode::Fix(repair_mode) = run_mode {
        let preview_only = repair_mode.is_preview();
        let job = Job {
            env,
            scope,
            dry_run: preview_only,
        };
        let task = Task::Install {
            entries: std::slice::from_ref(entry),
            force: true,
        };
        let rep = perform(&job, ctx.client, &task);
        let ok = rep.problem.is_none()
            && rep.entries.iter().all(|e| {
                matches!(
                    e.status,
                    Status::Added | Status::Replaced | Status::Unchanged
                )
            });
        if ok && !preview_only {
            *fixed_count += 1;
            let mut repaired = ctx.build(
                Some(&entry.name),
                DoctorSeverity::Ok,
                DoctorIssueKind::Healthy,
                format!("repaired `{}` -> {}", entry.name, entry.spec.command),
                None,
            );
            repaired.fixed = true;
            return repaired;
        }
        if let Some(Problem::Failed(msg) | Problem::Refused { reason: msg, .. }) = rep.problem {
            return ctx.build(
                Some(&entry.name),
                DoctorSeverity::Error,
                DoctorIssueKind::ConfigError,
                format!("repair failed: {msg}"),
                None,
            );
        }
    }
    ctx.build(
        Some(&entry.name),
        severity,
        kind,
        message,
        Some("Run doctor with fix enabled to update this entry atomically.".to_owned()),
    )
}

fn run_doctor(
    env: &Env,
    clients: &[Client],
    scope: Scope,
    desired: &[Entry],
    run_mode: DoctorRunMode,
) -> DoctorReport {
    let mut findings = Vec::new();
    let mut fixed_count = 0usize;

    for &client in clients {
        let config_path = match scope {
            Scope::User => client.user_path(env),
            Scope::Project => client.project_path(env),
        };
        let ctx = FindingContext {
            client,
            config_path: config_path.as_deref(),
        };
        let existing = match registered(env, client, scope) {
            Ok(map) => map,
            Err(err) => {
                findings.push(ctx.build(
                    None,
                    DoctorSeverity::Error,
                    DoctorIssueKind::ConfigError,
                    err.to_string(),
                    Some("Fix the malformed config file and re-run doctor.".to_owned()),
                ));
                continue;
            }
        };
        if existing.is_empty() {
            continue;
        }
        if matches!(client.kind(), Kind::ClaudeCli)
            && client
                .program()
                .is_some_and(|p| env.find_program(p).is_none())
        {
            findings.push(ctx.build(
                None,
                DoctorSeverity::Error,
                DoctorIssueKind::MissingCli,
                "`claude` CLI is not on PATH, so registrations cannot be repaired automatically.",
                Some("Install Claude Code CLI or add it to PATH.".to_owned()),
            ));
        }
        for entry in desired {
            let Some(found) = existing.get(&entry.name) else {
                continue;
            };
            findings.push(inspect_desired_entry(
                env,
                scope,
                ctx,
                entry,
                found.as_ref(),
                run_mode,
                &mut fixed_count,
            ));
        }
    }

    let healthy_count = findings
        .iter()
        .filter(|f| f.severity == DoctorSeverity::Ok)
        .count();
    let warning_count = findings
        .iter()
        .filter(|f| f.severity == DoctorSeverity::Warning)
        .count();
    let error_count = findings
        .iter()
        .filter(|f| f.severity == DoctorSeverity::Error)
        .count();

    DoctorReport {
        findings,
        healthy_count,
        warning_count,
        error_count,
        fixed_count,
    }
}

/// Automatically scans `clients` without requiring a prior list of expected server entries.
///
/// Checks broken symlinks, malformed configs (with line/column), wrong JSON root keys, legacy
/// paths, missing binaries, stale Homebrew Cellar paths, shell wrappers, unpinned `npx` /
/// missing `-y`, plaintext secrets (always redacted), insecure remote URLs, overly permissive
/// Unix file modes, user/project shadowing, and cross-client configuration skew.
#[must_use]
pub fn audit_all_clients(env: &Env, clients: &[Client]) -> AuditReport {
    let mut issues = Vec::new();
    let mut servers_scanned = 0usize;
    let mut cross_client: BTreeMap<String, Vec<(&'static str, String)>> = BTreeMap::new();

    for &client in clients {
        let user_path = client.user_path(env);
        let project_path = client.project_path(env);

        let user_entries = audit_scope_file(
            env,
            client,
            Scope::User,
            user_path.as_deref(),
            &mut issues,
            &mut servers_scanned,
            &mut cross_client,
        );
        let project_entries = audit_scope_file(
            env,
            client,
            Scope::Project,
            project_path.as_deref(),
            &mut issues,
            &mut servers_scanned,
            &mut cross_client,
        );

        let dup_ctx = AuditContext {
            client,
            scope: "both",
            path: project_path.as_deref(),
        };
        for name in user_entries.keys() {
            if project_entries.contains_key(name) {
                issues.push(
                    dup_ctx
                        .issue(
                            IssueSeverity::Medium,
                            AuditIssueCode::DuplicateAcrossScopes,
                            format!(
                                "`{name}` is defined in both user and project configs (project may shadow user)"
                            ),
                            "Keep one canonical definition in either user or project scope.",
                        )
                        .with_server(name),
                );
            }
        }
    }

    record_cross_client_skew(cross_client, &mut issues);
    finalize_audit_report(issues, clients.len(), servers_scanned)
}

fn check_config_path_health(
    client: Client,
    scope: Scope,
    path: &Path,
    ctx: AuditContext<'_>,
    issues: &mut Vec<AuditIssue>,
) -> bool {
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
        && !path.exists()
    {
        let target = match fs::read_link(path) {
            Ok(target) => Some(target.display().to_string()),
            Err(err) => {
                tracing::debug!(path = %path.display(), error = %err, "cannot read dangling symlink target");
                None
            }
        };
        issues.push(
            ctx.issue(
                IssueSeverity::Critical,
                AuditIssueCode::BrokenSymlink,
                format!(
                    "config symlink `{}` points to a missing target",
                    path.display()
                ),
                "Fix or remove the dangling symlink before reinstalling.",
            )
            .with_evidence(target),
        );
        return false;
    }
    if !path.exists() {
        return false;
    }
    if scope == Scope::User {
        let p_str = path.to_string_lossy();
        if p_str.contains(".codeium/windsurf")
            || (client == Client::Omp && p_str.ends_with(".omp/mcp.json"))
            || (client == Client::Kimi && p_str.contains(".kimi/mcp.json"))
        {
            issues.push(ctx.issue(
                IssueSeverity::Low,
                AuditIssueCode::LegacyPath,
                format!("using deprecated legacy config path `{}`", path.display()),
                "Migrate this configuration to the client's current documented path.",
            ));
        }
    }
    true
}

fn audit_scope_file(
    env: &Env,
    client: Client,
    scope: Scope,
    path_opt: Option<&Path>,
    issues: &mut Vec<AuditIssue>,
    servers_scanned: &mut usize,
    cross_client: &mut BTreeMap<String, Vec<(&'static str, String)>>,
) -> Existing {
    let scope_str = match scope {
        Scope::User => "user",
        Scope::Project => "project",
    };
    let Some(path) = path_opt else {
        return Existing::new();
    };
    let ctx = AuditContext {
        client,
        scope: scope_str,
        path: Some(path),
    };
    if !check_config_path_health(client, scope, path, ctx, issues) {
        return Existing::new();
    }
    inspect_raw_config(path, ctx, is_insecure_remote_url, issues);

    let existing = match registered(env, client, scope) {
        Ok(map) => map,
        Err(err) => {
            let msg = err.to_string();
            let loc = extract_line_col(&msg);
            issues.push(
                ctx.issue(
                    IssueSeverity::Critical,
                    AuditIssueCode::MalformedConfig,
                    format!("failed to parse config: {msg}"),
                    "Fix the syntax error or restore from `.bak-mcp-install`.",
                )
                .with_location(loc),
            );
            return Existing::new();
        }
    };

    if matches!(client.kind(), Kind::ClaudeCli)
        && !existing.is_empty()
        && client
            .program()
            .is_some_and(|p| env.find_program(p).is_none())
    {
        issues.push(ctx.issue(
            IssueSeverity::High,
            AuditIssueCode::MissingCli,
            "`claude` CLI is not on PATH; automatic install/repair cannot run.",
            "Install Claude Code CLI or add it to PATH.",
        ));
    }

    for (name, spec_opt) in &existing {
        *servers_scanned += 1;
        let Some(spec) = spec_opt else { continue };
        let cmd_and_args = format!("{} {}", spec.command, spec.args.join(" "));
        if scope == Scope::User {
            cross_client
                .entry(name.clone())
                .or_default()
                .push((client.id(), cmd_and_args.clone()));
        }
        let (npx_missing_yes, npx_unpinned) = inspect_npx_args(&spec.command, &spec.args);
        let security_flags = EntrySecurityFlags {
            shell_wrapper: is_shell_wrapper(&spec.command, &spec.args),
            npx_missing_yes,
            npx_unpinned,
        };
        audit_server_entry(ctx, name, spec, &cmd_and_args, security_flags, issues);
    }

    existing
}

/// Runs [`audit_all_clients`] against every supported client on the current host.
///
/// # Errors
/// Returns [`InstallError`] if the host environment cannot be inspected.
pub fn audit_detected() -> Result<AuditReport, InstallError> {
    let env = Env::detect()?;
    Ok(audit_all_clients(&env, &Client::ALL))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::core::entry::LaunchSpec;
    use crate::core::env::Os;

    #[test]
    fn doctor_detects_and_repairs_missing_binary_path() {
        let dir = tempfile::tempdir().unwrap();
        let env = Env::rooted(dir.path(), Os::Mac);
        let good_bin = dir.path().join("demo-mcp");
        std::fs::write(&good_bin, b"#!/bin/sh\n").unwrap();

        let broken = Entry {
            name: "demo".to_owned(),
            spec: LaunchSpec {
                command: "/nonexistent/old/demo-mcp".to_owned(),
                args: vec!["mcp".to_owned()],
                env: BTreeMap::new(),
            },
        };
        let desired = Entry {
            name: "demo".to_owned(),
            spec: LaunchSpec {
                command: good_bin.to_string_lossy().into_owned(),
                args: vec!["mcp".to_owned()],
                env: BTreeMap::new(),
            },
        };

        let job = Job {
            env: &env,
            scope: Scope::User,
            dry_run: false,
        };
        let task = Task::Install {
            entries: std::slice::from_ref(&broken),
            force: true,
        };
        let _ = perform(&job, Client::Cursor, &task);

        let before = diagnose(
            &env,
            &[Client::Cursor],
            Scope::User,
            std::slice::from_ref(&desired),
        );
        assert_eq!(before.error_count, 1);

        let after = doctor_fix(
            &env,
            &[Client::Cursor],
            Scope::User,
            std::slice::from_ref(&desired),
            RepairMode::Apply,
        );
        assert_eq!(after.error_count, 0);
        assert_eq!(after.fixed_count, 1);
    }

    #[test]
    fn auto_audit_detects_secrets_wrong_key_shell_npx_and_insecure_url() {
        let dir = tempfile::tempdir().expect("tempdir");
        let env = Env::rooted(dir.path(), Os::Mac);
        let cursor_cfg = Client::Cursor.user_path(&env).expect("cursor path");
        fs::create_dir_all(cursor_cfg.parent().expect("parent")).expect("mkdir");
        fs::write(
            &cursor_cfg,
            r#"{
  "mcpServers": {
    "bad-shell": { "command": "sh", "args": ["-c", "echo hi"], "env": { "API_KEY": "sk-secret1234567890" } },
    "bad-npx": { "command": "npx", "args": ["@scope/pkg"] },
    "bad-url": { "type": "http", "url": "http://remote.example.com/mcp" }
  }
}"#,
        )
        .expect("write cursor");

        let vscode_cfg = Client::Vscode.user_path(&env).expect("vscode path");
        fs::create_dir_all(vscode_cfg.parent().expect("parent")).expect("mkdir");
        fs::write(
            &vscode_cfg,
            r#"{ "mcpServers": { "x": { "command": "echo" } } }"#,
        )
        .expect("write vscode");

        let report = audit_all_clients(&env, &[Client::Cursor, Client::Vscode]);
        let codes: Vec<AuditIssueCode> = report.issues.iter().map(|i| i.code).collect();
        assert!(codes.contains(&AuditIssueCode::ShellWrapper));
        assert!(codes.contains(&AuditIssueCode::PlaintextSecret));
        assert!(codes.contains(&AuditIssueCode::NpxMissingYes));
        assert!(codes.contains(&AuditIssueCode::UnpinnedNpx));
        assert!(codes.contains(&AuditIssueCode::InsecureTransport));
        assert!(codes.contains(&AuditIssueCode::WrongRootKey));

        let human = report.format_human();
        assert!(!human.contains("sk-secret1234567890"));
        assert!(human.contains("<REDACTED>"));
    }
}
