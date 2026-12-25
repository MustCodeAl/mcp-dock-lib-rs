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
    run_doctor(
        env, clients, scope, desired, /* attempt_fix = */ false, /* dry_run = */ true,
    )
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
    run_doctor(
        env, clients, scope, desired, /* attempt_fix = */ true, dry_run,
    )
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

/// Severity level for zero-config automatic audit findings emitted by [`audit_all_clients`].
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum IssueSeverity {
    /// Informational hygiene note.
    Info,
    /// Low-risk drift or hygiene issue.
    Low,
    /// Moderate risk (e.g. unpinned runner, cross-client skew, shadowing).
    Medium,
    /// High-risk bug or security issue (missing binary, shell wrapper, insecure remote URL).
    High,
    /// Critical failure or leaked credential (plaintext secret, broken symlink, corrupt config).
    Critical,
}

/// Machine-readable issue code for [`AuditIssue`].
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum AuditIssueCode {
    /// Server binary path does not exist on disk.
    MissingBinary,
    /// Config file or server binary is a dangling symlink.
    BrokenSymlink,
    /// Config file cannot be parsed (JSON/TOML/YAML syntax error).
    MalformedConfig,
    /// JSON file uses the wrong top-level key (e.g. `mcpServers` in VS Code or Zed).
    WrongRootKey,
    /// Same server name appears in both user and project config (shadowing risk).
    DuplicateAcrossScopes,
    /// Client config uses a deprecated legacy path instead of the current path.
    LegacyPath,
    /// Hardcoded API key/token/password found in `env` or `args` (redacted in output).
    PlaintextSecret,
    /// Non-loopback remote URL uses cleartext `http://` or `ws://`.
    InsecureTransport,
    /// Unix config file containing env/headers is group- or world-readable.
    WorldReadableConfig,
    /// `npx` invocation lacks a pinned `@version`.
    UnpinnedNpx,
    /// `npx` invocation omits `-y`/`--yes`, which hangs stdio clients waiting for confirmation.
    NpxMissingYes,
    /// Entry wraps execution through a shell interpreter (`sh -c`, `cmd /c`, `powershell -Command`).
    ShellWrapper,
    /// Same server name is registered with different commands or args across clients.
    ConfigSkew,
    /// Client relies on a CLI binary that is missing from `PATH`.
    MissingCli,
    /// Executable path points into a versioned Homebrew Cellar directory.
    StaleHomebrewCellar,
    /// Config references a retired third-party hosted/CLI service (reported non-destructively; never auto-deleted).
    RetiredService,
}

/// One automatically detected problematic MCP install finding.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct AuditIssue {
    /// Finding severity.
    pub severity: IssueSeverity,
    /// Machine-readable issue code.
    pub code: AuditIssueCode,
    /// Affected client ID.
    pub client: &'static str,
    /// Scope inspected (`"user"` or `"project"`).
    pub scope: &'static str,
    /// Server name when scoped to one entry.
    pub server: Option<String>,
    /// Config path inspected.
    pub path: Option<PathBuf>,
    /// 1-based line number when parse error location was extracted.
    pub line: Option<usize>,
    /// 1-based column number when parse error location was extracted.
    pub column: Option<usize>,
    /// Concise summary of the problem.
    pub summary: String,
    /// Secret-redacted evidence detail.
    pub evidence: Option<String>,
    /// Concrete remediation guidance.
    pub suggestion: String,
    /// Whether an automated repair flow can safely fix this.
    pub auto_fixable: bool,
    /// Official client documentation URL.
    pub docs_url: &'static str,
}

/// Aggregated result returned by [`audit_all_clients`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct AuditReport {
    /// All detected issues sorted from most severe to least severe.
    pub issues: Vec<AuditIssue>,
    /// Number of clients scanned.
    pub clients_scanned: usize,
    /// Total server entries inspected across all readable configs.
    pub servers_scanned: usize,
    /// Count of `Critical` issues.
    pub critical_count: usize,
    /// Count of `High` issues.
    pub high_count: usize,
    /// Count of `Medium` issues.
    pub medium_count: usize,
    /// Count of `Low` or `Info` issues.
    pub low_count: usize,
}

impl AuditReport {
    /// Returns `true` when zero `Critical` or `High` issues were found.
    #[must_use]
    pub const fn is_healthy(&self) -> bool {
        self.critical_count == 0 && self.high_count == 0
    }

    /// Formats a compiler-style human-readable report highlighting every problem and fix.
    #[must_use]
    pub fn format_human(&self) -> String {
        let mut out = format!(
            "mcp-dock auto-audit: scanned {} clients, {} servers -> {} critical, {} high, {} medium, {} low/info\n",
            self.clients_scanned,
            self.servers_scanned,
            self.critical_count,
            self.high_count,
            self.medium_count,
            self.low_count,
        );
        for issue in &self.issues {
            let sev = match issue.severity {
                IssueSeverity::Critical => "CRITICAL",
                IssueSeverity::High => "HIGH",
                IssueSeverity::Medium => "MEDIUM",
                IssueSeverity::Low => "LOW",
                IssueSeverity::Info => "INFO",
            };
            let srv = issue
                .server
                .as_deref()
                .map_or_else(String::new, |s| format!(" (server: {s})"));
            out.push_str(&format!(
                "\n[{sev}] {:?} on {}{srv} [{}]\n  {}\n",
                issue.code, issue.client, issue.scope, issue.summary
            ));
            if let Some(ref p) = issue.path {
                match (issue.line, issue.column) {
                    (Some(l), Some(c)) => out.push_str(&format!("  --> {}:{l}:{c}\n", p.display())),
                    _ => out.push_str(&format!("  --> {}\n", p.display())),
                }
            }
            if let Some(ref ev) = issue.evidence {
                out.push_str(&format!("  evidence: {ev}\n"));
            }
            out.push_str(&format!("  fix: {}\n", issue.suggestion));
            out.push_str(&format!("  docs: {}\n", issue.docs_url));
        }
        out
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

        for name in user_entries.keys() {
            if project_entries.contains_key(name) {
                issues.push(AuditIssue {
                    severity: IssueSeverity::Medium,
                    code: AuditIssueCode::DuplicateAcrossScopes,
                    client: client.id(),
                    scope: "both",
                    server: Some(name.clone()),
                    path: project_path.clone(),
                    line: None,
                    column: None,
                    summary: format!(
                        "`{name}` is defined in both user and project configs (project may shadow user)"
                    ),
                    evidence: None,
                    suggestion: "Keep one canonical definition in either user or project scope."
                        .to_owned(),
                    auto_fixable: false,
                    docs_url: client.docs(),
                });
            }
        }
    }

    for (server_name, sightings) in cross_client {
        if sightings.len() < 2 {
            continue;
        }
        let first = &sightings[0].1;
        if sightings.iter().any(|(_, sig)| sig != first) {
            let detail = sightings
                .iter()
                .map(|(cid, sig)| format!("{cid}: {sig}"))
                .collect::<Vec<_>>()
                .join(" | ");
            issues.push(AuditIssue {
                severity: IssueSeverity::Medium,
                code: AuditIssueCode::ConfigSkew,
                client: sightings[0].0,
                scope: "user",
                server: Some(server_name.clone()),
                path: None,
                line: None,
                column: None,
                summary: format!(
                    "`{server_name}` has inconsistent command/args across {} clients",
                    sightings.len()
                ),
                evidence: Some(crate::security::redact_secrets(&detail)),
                suggestion: "Reinstall or run doctor repair so every client invokes the same binary and args.".to_owned(),
                auto_fixable: true,
                docs_url: "https://github.com/MustCodeAl/mcp-dock-lib-rs",
            });
        }
    }

    issues.sort_by(|a, b| {
        b.severity
            .cmp(&a.severity)
            .then_with(|| a.client.cmp(b.client))
    });
    let critical_count = issues
        .iter()
        .filter(|i| i.severity == IssueSeverity::Critical)
        .count();
    let high_count = issues
        .iter()
        .filter(|i| i.severity == IssueSeverity::High)
        .count();
    let medium_count = issues
        .iter()
        .filter(|i| i.severity == IssueSeverity::Medium)
        .count();
    let low_count = issues
        .iter()
        .filter(|i| matches!(i.severity, IssueSeverity::Low | IssueSeverity::Info))
        .count();

    AuditReport {
        issues,
        clients_scanned: clients.len(),
        servers_scanned,
        critical_count,
        high_count,
        medium_count,
        low_count,
    }
}

fn audit_scope_file(
    env: &Env,
    client: Client,
    scope: Scope,
    path_opt: Option<&Path>,
    issues: &mut Vec<AuditIssue>,
    servers_scanned: &mut usize,
    cross_client: &mut BTreeMap<String, Vec<(&'static str, String)>>,
) -> crate::entry::Existing {
    let scope_str = match scope {
        Scope::User => "user",
        Scope::Project => "project",
    };
    let Some(path) = path_opt else {
        return crate::entry::Existing::new();
    };

    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
        && !path.exists()
    {
        issues.push(AuditIssue {
            severity: IssueSeverity::Critical,
            code: AuditIssueCode::BrokenSymlink,
            client: client.id(),
            scope: scope_str,
            server: None,
            path: Some(path.to_path_buf()),
            line: None,
            column: None,
            summary: format!(
                "config symlink `{}` points to a missing target",
                path.display()
            ),
            evidence: match fs::read_link(path) {
                Ok(target) => Some(target.display().to_string()),
                Err(err) => {
                    tracing::debug!(path = %path.display(), error = %err, "cannot read dangling symlink target");
                    None
                }
            },
            suggestion: "Fix or remove the dangling symlink before reinstalling.".to_owned(),
            auto_fixable: false,
            docs_url: client.docs(),
        });
        return crate::entry::Existing::new();
    }

    if !path.exists() {
        return crate::entry::Existing::new();
    }

    if scope == Scope::User {
        let p_str = path.to_string_lossy();
        if p_str.contains(".codeium/windsurf")
            || (client == Client::Omp && p_str.ends_with(".omp/mcp.json"))
            || (client == Client::Kimi && p_str.contains(".kimi/mcp.json"))
        {
            issues.push(AuditIssue {
                severity: IssueSeverity::Low,
                code: AuditIssueCode::LegacyPath,
                client: client.id(),
                scope: scope_str,
                server: None,
                path: Some(path.to_path_buf()),
                line: None,
                column: None,
                summary: format!("using deprecated legacy config path `{}`", path.display()),
                evidence: None,
                suggestion: "Migrate this configuration to the client's current documented path."
                    .to_owned(),
                auto_fixable: false,
                docs_url: client.docs(),
            });
        }
    }

    if let Ok(raw) = fs::read_to_string(path) {
        if let Some(layout) = client.layout()
            && let Ok(serde_json::Value::Object(map)) =
                serde_json::from_str::<serde_json::Value>(&raw)
        {
            let expected_root = crate::client::key_segments(layout.key)[0];
            if expected_root != "mcpServers" && map.contains_key("mcpServers") {
                issues.push(AuditIssue {
                    severity: IssueSeverity::High,
                    code: AuditIssueCode::WrongRootKey,
                    client: client.id(),
                    scope: scope_str,
                    server: None,
                    path: Some(path.to_path_buf()),
                    line: None,
                    column: None,
                    summary: format!(
                        "`mcpServers` key found, but {} expects `{}`",
                        client.title(),
                        layout.key
                    ),
                    evidence: None,
                    suggestion: format!("Move entries from `mcpServers` under `{}`.", layout.key),
                    auto_fixable: false,
                    docs_url: client.docs(),
                });
            }
            inspect_raw_json_urls(&map, client, scope_str, path, issues);
        }
        check_world_readable(path, &raw, client, scope_str, issues);
    }

    let existing = match registered(env, client, scope) {
        Ok(map) => map,
        Err(err) => {
            let msg = err.to_string();
            let loc = crate::error::extract_line_col(&msg);
            issues.push(AuditIssue {
                severity: IssueSeverity::Critical,
                code: AuditIssueCode::MalformedConfig,
                client: client.id(),
                scope: scope_str,
                server: None,
                path: Some(path.to_path_buf()),
                line: loc.map(|(l, _)| l),
                column: loc.map(|(_, c)| c),
                summary: format!("failed to parse config: {msg}"),
                evidence: None,
                suggestion: "Fix the syntax error or restore from `.bak-mcp-install`.".to_owned(),
                auto_fixable: false,
                docs_url: client.docs(),
            });
            return crate::entry::Existing::new();
        }
    };

    if matches!(client.kind(), crate::client::Kind::ClaudeCli)
        && !existing.is_empty()
        && client
            .program()
            .is_some_and(|p| env.find_program(p).is_none())
    {
        issues.push(AuditIssue {
            severity: IssueSeverity::High,
            code: AuditIssueCode::MissingCli,
            client: client.id(),
            scope: scope_str,
            server: None,
            path: Some(path.to_path_buf()),
            line: None,
            column: None,
            summary: "`claude` CLI is not on PATH; automatic install/repair cannot run.".to_owned(),
            evidence: None,
            suggestion: "Install Claude Code CLI or add it to PATH.".to_owned(),
            auto_fixable: false,
            docs_url: client.docs(),
        });
    }

    for (name, spec_opt) in &existing {
        *servers_scanned += 1;
        let Some(spec) = spec_opt else { continue };
        if scope == Scope::User {
            cross_client.entry(name.clone()).or_default().push((
                client.id(),
                format!("{} {}", spec.command, spec.args.join(" ")),
            ));
        }

        let cmd_and_args = format!("{} {}", spec.command, spec.args.join(" "));
        let cmd_lower = cmd_and_args.to_ascii_lowercase();
        if cmd_lower.contains("@smithery/cli") || cmd_lower.contains("smithery.ai") {
            issues.push(AuditIssue {
                severity: IssueSeverity::Medium,
                code: AuditIssueCode::RetiredService,
                client: client.id(),
                scope: scope_str,
                server: Some(name.clone()),
                path: Some(path.to_path_buf()),
                line: None,
                column: None,
                summary: format!(
                    "`{name}` depends on a retired hosted MCP service (`smithery`); kept intact without auto-removal"
                ),
                evidence: Some(cmd_and_args),
                suggestion: "Replace with a direct local binary, npx/uvx package, or self-hosted endpoint when ready."
                    .to_owned(),
                auto_fixable: false,
                docs_url: client.docs(),
            });
        }

        let cmd_path = Path::new(&spec.command);
        let looks_like_path = spec.command.contains('/') || spec.command.contains('\\');
        if looks_like_path {
            if let Ok(m) = fs::symlink_metadata(cmd_path)
                && m.file_type().is_symlink()
                && !cmd_path.exists()
            {
                issues.push(AuditIssue {
                    severity: IssueSeverity::Critical,
                    code: AuditIssueCode::BrokenSymlink,
                    client: client.id(),
                    scope: scope_str,
                    server: Some(name.clone()),
                    path: Some(path.to_path_buf()),
                    line: None,
                    column: None,
                    summary: format!("binary symlink `{}` is broken", spec.command),
                    evidence: None,
                    suggestion: "Reinstall the MCP server binary and run doctor repair.".to_owned(),
                    auto_fixable: true,
                    docs_url: client.docs(),
                });
            } else if !cmd_path.exists() {
                issues.push(AuditIssue {
                    severity: IssueSeverity::High,
                    code: AuditIssueCode::MissingBinary,
                    client: client.id(),
                    scope: scope_str,
                    server: Some(name.clone()),
                    path: Some(path.to_path_buf()),
                    line: None,
                    column: None,
                    summary: format!("command `{}` does not exist on disk", spec.command),
                    evidence: None,
                    suggestion: "Update the path to an installed binary or remove the stale entry."
                        .to_owned(),
                    auto_fixable: true,
                    docs_url: client.docs(),
                });
            } else if homebrew_prefix(cmd_path).is_some() {
                issues.push(AuditIssue {
                    severity: IssueSeverity::Medium,
                    code: AuditIssueCode::StaleHomebrewCellar,
                    client: client.id(),
                    scope: scope_str,
                    server: Some(name.clone()),
                    path: Some(path.to_path_buf()),
                    line: None,
                    column: None,
                    summary: format!(
                        "points into versioned Homebrew Cellar `{}` instead of stable PREFIX/bin symlink",
                        spec.command
                    ),
                    evidence: None,
                    suggestion: "Repoint to the stable Homebrew `bin/` symlink.".to_owned(),
                    auto_fixable: true,
                    docs_url: client.docs(),
                });
            }
        }

        if crate::security::is_shell_wrapper(&spec.command, &spec.args) {
            issues.push(AuditIssue {
                severity: IssueSeverity::High,
                code: AuditIssueCode::ShellWrapper,
                client: client.id(),
                scope: scope_str,
                server: Some(name.clone()),
                path: Some(path.to_path_buf()),
                line: None,
                column: None,
                summary: format!(
                    "`{name}` launches through a shell wrapper (`{}`)",
                    spec.command
                ),
                evidence: None,
                suggestion: "Invoke the target executable directly without `sh -c` / `cmd /c`."
                    .to_owned(),
                auto_fixable: false,
                docs_url: client.docs(),
            });
        }

        let (missing_y, unpinned) = crate::security::inspect_npx_args(&spec.command, &spec.args);
        if missing_y {
            issues.push(AuditIssue {
                severity: IssueSeverity::High,
                code: AuditIssueCode::NpxMissingYes,
                client: client.id(),
                scope: scope_str,
                server: Some(name.clone()),
                path: Some(path.to_path_buf()),
                line: None,
                column: None,
                summary: format!("`{name}` runs `npx` without `-y`, which can hang stdio clients"),
                evidence: None,
                suggestion: "Insert `-y` before the package name.".to_owned(),
                auto_fixable: false,
                docs_url: client.docs(),
            });
        }
        if unpinned {
            issues.push(AuditIssue {
                severity: IssueSeverity::Medium,
                code: AuditIssueCode::UnpinnedNpx,
                client: client.id(),
                scope: scope_str,
                server: Some(name.clone()),
                path: Some(path.to_path_buf()),
                line: None,
                column: None,
                summary: format!(
                    "`{name}` runs an unpinned `npx` package (supply-chain/drift risk)"
                ),
                evidence: None,
                suggestion: "Pin an explicit version (e.g. `@scope/pkg@1.2.3`).".to_owned(),
                auto_fixable: false,
                docs_url: client.docs(),
            });
        }

        for (k, v) in &spec.env {
            if crate::security::looks_like_secret_value(k, v) {
                issues.push(AuditIssue {
                    severity: IssueSeverity::Critical,
                    code: AuditIssueCode::PlaintextSecret,
                    client: client.id(),
                    scope: scope_str,
                    server: Some(name.clone()),
                    path: Some(path.to_path_buf()),
                    line: None,
                    column: None,
                    summary: format!("plaintext secret detected in env key `{k}` for `{name}`"),
                    evidence: Some(format!("{k}=<REDACTED>")),
                    suggestion: format!(
                        "Rotate the credential and reference `${{{k}}}` from your OS keychain or shell environment."
                    ),
                    auto_fixable: false,
                    docs_url: client.docs(),
                });
            }
        }
    }

    existing
}

fn inspect_raw_json_urls(
    root: &serde_json::Map<String, serde_json::Value>,
    client: Client,
    scope_str: &'static str,
    path: &Path,
    issues: &mut Vec<AuditIssue>,
) {
    let Some(layout) = client.layout() else {
        return;
    };
    let mut cur = root;
    let segs = crate::client::key_segments(layout.key);
    for (idx, seg) in segs.iter().enumerate() {
        let Some(serde_json::Value::Object(obj)) = cur.get(*seg) else {
            return;
        };
        if idx + 1 == segs.len() {
            for (srv_name, entry_val) in obj {
                let Some(entry_obj) = entry_val.as_object() else {
                    continue;
                };
                for url_key in ["url", "serverUrl"] {
                    if let Some(url) = entry_obj.get(url_key).and_then(|v| v.as_str())
                        && crate::security::is_insecure_remote_url(url)
                    {
                        issues.push(AuditIssue {
                            severity: IssueSeverity::High,
                            code: AuditIssueCode::InsecureTransport,
                            client: client.id(),
                            scope: scope_str,
                            server: Some(srv_name.clone()),
                            path: Some(path.to_path_buf()),
                            line: None,
                            column: None,
                            summary: format!(
                                "`{srv_name}` uses cleartext remote URL `{url}` (no TLS)"
                            ),
                            evidence: None,
                            suggestion: "Switch remote endpoints to `https://` or `wss://` (use `http://` only for loopback `127.0.0.1`).".to_owned(),
                            auto_fixable: false,
                            docs_url: client.docs(),
                        });
                    }
                }
            }
            return;
        }
        cur = obj;
    }
}

#[cfg(unix)]
fn check_world_readable(
    path: &Path,
    raw: &str,
    client: Client,
    scope_str: &'static str,
    issues: &mut Vec<AuditIssue>,
) {
    use std::os::unix::fs::PermissionsExt;
    let has_env_or_headers =
        raw.contains("\"env\"") || raw.contains("\"headers\"") || raw.contains("env:");
    if !has_env_or_headers {
        return;
    }
    if let Ok(meta) = fs::metadata(path) {
        let mode = meta.permissions().mode();
        if mode & 0o044 != 0 {
            issues.push(AuditIssue {
                severity: IssueSeverity::Low,
                code: AuditIssueCode::WorldReadableConfig,
                client: client.id(),
                scope: scope_str,
                server: None,
                path: Some(path.to_path_buf()),
                line: None,
                column: None,
                summary: format!(
                    "config `{}` is readable by other users (mode {:04o})",
                    path.display(),
                    mode & 0o777
                ),
                evidence: None,
                suggestion: format!("Run `chmod 600 \"{}\"`.", path.display()),
                auto_fixable: true,
                docs_url: client.docs(),
            });
        }
    }
}

#[cfg(not(unix))]
fn check_world_readable(
    _path: &Path,
    _raw: &str,
    _client: Client,
    _scope_str: &'static str,
    _issues: &mut Vec<AuditIssue>,
) {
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
            false,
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
