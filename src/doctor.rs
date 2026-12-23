//! Doctor diagnostics and atomic repair across MCP client registrations.
//!
//! Detects missing binaries, stale Homebrew Cellar paths, drifted args/env, unparseable configs,
//! missing client CLIs, and non-stdio entries across all 33 supported clients, and can repair
//! drifted or stale stdio registrations atomically with `.bak-mcp-install` backups.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::apply::{Job, Scope, Task, perform, registered};
use crate::client::Client;
use crate::entry::Entry;
use crate::env::{Env, homebrew_prefix};
use crate::report::{Problem, Status};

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

/// Diagnoses all `desired` MCP entries across `clients` without modifying disk.
#[must_use]
pub fn diagnose(env: &Env, clients: &[Client], scope: Scope, desired: &[Entry]) -> DoctorReport {
    run_doctor(env, clients, scope, desired, false, true)
}

/// Diagnoses and repairs broken, stale-Cellar, or drifted stdio registrations across `clients`.
#[must_use]
pub fn doctor_fix(
    env: &Env,
    clients: &[Client],
    scope: Scope,
    desired: &[Entry],
    dry_run: bool,
) -> DoctorReport {
    run_doctor(env, clients, scope, desired, true, dry_run)
}

fn run_doctor(
    env: &Env,
    clients: &[Client],
    scope: Scope,
    desired: &[Entry],
    attempt_fix: bool,
    dry_run: bool,
) -> DoctorReport {
    let mut findings = Vec::new();
    let mut fixed_count = 0usize;

    for &client in clients {
        let config_path = match scope {
            Scope::User => client.user_path(env),
            Scope::Project => client.project_path(env),
        };
        let existing = match registered(env, client, scope) {
            Ok(map) => map,
            Err(err) => {
                findings.push(DoctorFinding {
                    client: client.id(),
                    entry_name: None,
                    severity: DoctorSeverity::Error,
                    kind: DoctorIssueKind::ConfigError,
                    config_path,
                    message: err.to_string(),
                    suggested_fix: Some(
                        "Fix the malformed config file and re-run doctor.".to_owned(),
                    ),
                    fixed: false,
                });
                continue;
            }
        };

        if existing.is_empty() {
            continue;
        }

        if matches!(client.kind(), crate::client::Kind::ClaudeCli)
            && client
                .program()
                .is_some_and(|p| env.find_program(p).is_none())
        {
            findings.push(DoctorFinding {
                client: client.id(),
                entry_name: None,
                severity: DoctorSeverity::Error,
                kind: DoctorIssueKind::MissingCli,
                config_path: config_path.clone(),
                message: "`claude` CLI is not on PATH, so registrations cannot be repaired automatically.".to_owned(),
                suggested_fix: Some("Install Claude Code CLI or add it to PATH.".to_owned()),
                fixed: false,
            });
        }

        for entry in desired {
            let Some(found) = existing.get(&entry.name) else {
                continue;
            };
            let finding = match found {
                None => DoctorFinding {
                    client: client.id(),
                    entry_name: Some(entry.name.clone()),
                    severity: DoctorSeverity::Warning,
                    kind: DoctorIssueKind::NonStdioEntry,
                    config_path: config_path.clone(),
                    message: format!(
                        "`{}` is registered as a non-stdio or unreadable entry",
                        entry.name
                    ),
                    suggested_fix: Some(format!(
                        "Reinstall with force if you want to replace `{}` with a stdio binary.",
                        entry.name
                    )),
                    fixed: false,
                },
                Some(spec) => {
                    let cmd_path = Path::new(&spec.command);
                    let looks_like_path = spec.command.contains('/') || spec.command.contains('\\');
                    let missing = looks_like_path && !cmd_path.exists();
                    let in_cellar = homebrew_prefix(cmd_path).is_some();

                    if missing || in_cellar || spec != &entry.spec {
                        let (severity, kind, message) = if missing {
                            (
                                DoctorSeverity::Error,
                                DoctorIssueKind::MissingBinary,
                                format!("command `{}` does not exist on disk", spec.command),
                            )
                        } else if in_cellar {
                            (
                                DoctorSeverity::Warning,
                                DoctorIssueKind::StaleHomebrewCellar,
                                format!(
                                    "command `{}` points into a versioned Homebrew Cellar folder instead of a stable PREFIX/bin symlink",
                                    spec.command
                                ),
                            )
                        } else {
                            (
                                DoctorSeverity::Warning,
                                DoctorIssueKind::DriftedEntry,
                                format!(
                                    "`{}` differs from the current binary/args/env",
                                    entry.name
                                ),
                            )
                        };

                        let mut fixed = false;
                        if attempt_fix {
                            let job = Job {
                                env,
                                scope,
                                dry_run,
                            };
                            let task = Task::Install {
                                entries: std::slice::from_ref(entry),
                                force: true,
                            };
                            let rep = perform(&job, client, &task);
                            let ok = rep.problem.is_none()
                                && rep.entries.iter().all(|e| {
                                    matches!(
                                        e.status,
                                        Status::Added | Status::Replaced | Status::Unchanged
                                    )
                                });
                            if ok && !dry_run {
                                fixed = true;
                                fixed_count += 1;
                            } else if let Some(
                                Problem::Failed(msg) | Problem::Refused { reason: msg, .. },
                            ) = rep.problem
                            {
                                findings.push(DoctorFinding {
                                    client: client.id(),
                                    entry_name: Some(entry.name.clone()),
                                    severity: DoctorSeverity::Error,
                                    kind: DoctorIssueKind::ConfigError,
                                    config_path: config_path.clone(),
                                    message: format!("repair failed: {msg}"),
                                    suggested_fix: None,
                                    fixed: false,
                                });
                                continue;
                            }
                        }

                        DoctorFinding {
                            client: client.id(),
                            entry_name: Some(entry.name.clone()),
                            severity: if fixed { DoctorSeverity::Ok } else { severity },
                            kind: if fixed {
                                DoctorIssueKind::Healthy
                            } else {
                                kind
                            },
                            config_path: config_path.clone(),
                            message: if fixed {
                                format!("repaired `{}` -> {}", entry.name, entry.spec.command)
                            } else {
                                message
                            },
                            suggested_fix: if fixed {
                                None
                            } else {
                                Some(
                                    "Run doctor with fix enabled to update this entry atomically."
                                        .to_owned(),
                                )
                            },
                            fixed,
                        }
                    } else {
                        DoctorFinding {
                            client: client.id(),
                            entry_name: Some(entry.name.clone()),
                            severity: DoctorSeverity::Ok,
                            kind: DoctorIssueKind::Healthy,
                            config_path: config_path.clone(),
                            message: format!("`{}` is healthy", entry.name),
                            suggested_fix: None,
                            fixed: false,
                        }
                    }
                }
            };
            findings.push(finding);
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::entry::LaunchSpec;
    use crate::env::Os;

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
            entries: &[broken],
            force: true,
        };
        let _ = perform(&job, Client::Cursor, &task);

        let diag = diagnose(
            &env,
            &[Client::Cursor],
            Scope::User,
            std::slice::from_ref(&desired),
        );
        assert!(!diag.is_ok());
        assert_eq!(diag.findings[0].kind, DoctorIssueKind::MissingBinary);

        let repaired = doctor_fix(&env, &[Client::Cursor], Scope::User, &[desired], false);
        assert!(repaired.is_ok());
        assert_eq!(repaired.fixed_count, 1);
        assert!(repaired.findings[0].fixed);
    }
}
