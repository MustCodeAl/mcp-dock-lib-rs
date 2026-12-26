//! Zero-config audit report types and pure inspection helpers for [`super::doctor::audit_all_clients`].

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::core::client::Client;
use crate::core::entry::LaunchSpec;
use crate::core::env::homebrew_prefix;
use crate::storage::redact::{looks_like_secret_value, redact_secrets};

/// Severity level for zero-config automatic audit findings emitted by [`super::doctor::audit_all_clients`].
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

impl AuditIssue {
    pub(crate) fn with_server(mut self, server: &str) -> Self {
        self.server = Some(server.to_owned());
        self
    }

    pub(crate) fn with_evidence(mut self, evidence: Option<String>) -> Self {
        self.evidence = evidence;
        self
    }

    pub(crate) fn with_location(mut self, loc: Option<(usize, usize)>) -> Self {
        self.line = loc.map(|(l, _)| l);
        self.column = loc.map(|(_, c)| c);
        self
    }

    pub(crate) const fn mark_auto_fixable(mut self) -> Self {
        self.auto_fixable = true;
        self
    }
}

#[derive(Clone, Copy)]
pub(crate) struct AuditContext<'a> {
    pub(crate) client: Client,
    pub(crate) scope: &'static str,
    pub(crate) path: Option<&'a Path>,
}

impl AuditContext<'_> {
    pub(crate) fn issue(
        self,
        severity: IssueSeverity,
        code: AuditIssueCode,
        summary: impl Into<String>,
        suggestion: impl Into<String>,
    ) -> AuditIssue {
        AuditIssue {
            severity,
            code,
            client: self.client.id(),
            scope: self.scope,
            server: None,
            path: self.path.map(Path::to_path_buf),
            line: None,
            column: None,
            summary: summary.into(),
            evidence: None,
            suggestion: suggestion.into(),
            auto_fixable: false,
            docs_url: self.client.docs(),
        }
    }
}

/// Precomputed command security findings passed from [`crate::health::doctor`] to avoid module cycles.
#[derive(Clone, Copy, Debug)]
pub(crate) struct EntrySecurityFlags {
    pub(crate) shell_wrapper: bool,
    pub(crate) npx_missing_yes: bool,
    pub(crate) npx_unpinned: bool,
}

/// Aggregated result returned by [`crate::health::doctor::audit_all_clients`].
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
            append_issue_human(&mut out, issue);
        }
        out
    }
}

fn severity_label(severity: IssueSeverity) -> &'static str {
    match severity {
        IssueSeverity::Critical => "CRITICAL",
        IssueSeverity::High => "HIGH",
        IssueSeverity::Medium => "MEDIUM",
        IssueSeverity::Low => "LOW",
        IssueSeverity::Info => "INFO",
    }
}

fn append_issue_human(out: &mut String, issue: &AuditIssue) {
    let sev = severity_label(issue.severity);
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

pub(crate) fn finalize_audit_report(
    mut issues: Vec<AuditIssue>,
    clients_scanned: usize,
    servers_scanned: usize,
) -> AuditReport {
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
        clients_scanned,
        servers_scanned,
        critical_count,
        high_count,
        medium_count,
        low_count,
    }
}

pub(crate) fn record_cross_client_skew(
    cross_client: BTreeMap<String, Vec<(&'static str, String)>>,
    issues: &mut Vec<AuditIssue>,
) {
    for (server_name, sightings) in cross_client {
        let Some((_, first)) = sightings.first() else {
            continue;
        };
        if sightings.len() < 2 || sightings.iter().all(|(_, sig)| sig == first) {
            continue;
        }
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
            evidence: Some(redact_secrets(&detail)),
            suggestion:
                "Reinstall or run doctor repair so every client invokes the same binary and args."
                    .to_owned(),
            auto_fixable: true,
            docs_url: "https://github.com/MustCodeAl/mcp-dock-lib-rs",
        });
    }
}

pub(crate) fn audit_server_entry(
    ctx: AuditContext<'_>,
    name: &str,
    spec: &LaunchSpec,
    cmd_and_args: &str,
    security_flags: EntrySecurityFlags,
    issues: &mut Vec<AuditIssue>,
) {
    check_retired_service(ctx, name, cmd_and_args, issues);
    check_binary_path(ctx, name, spec, issues);
    record_security_flags(ctx, name, &spec.command, security_flags, issues);
    check_env_secrets(ctx, name, spec, issues);
}

fn check_retired_service(
    ctx: AuditContext<'_>,
    name: &str,
    cmd_and_args: &str,
    issues: &mut Vec<AuditIssue>,
) {
    let cmd_lower = cmd_and_args.to_ascii_lowercase();
    if cmd_lower.contains("@smithery/cli") || cmd_lower.contains("smithery.ai") {
        issues.push(
            ctx.issue(
                IssueSeverity::Medium,
                AuditIssueCode::RetiredService,
                format!(
                    "`{name}` depends on a retired hosted MCP service (`smithery`); kept intact without auto-removal"
                ),
                "Replace with a direct local binary, npx/uvx package, or self-hosted endpoint when ready.",
            )
            .with_server(name)
            .with_evidence(Some(cmd_and_args.to_owned())),
        );
    }
}

fn is_dangling_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink()) && !path.exists()
}

fn check_binary_path(
    ctx: AuditContext<'_>,
    name: &str,
    spec: &LaunchSpec,
    issues: &mut Vec<AuditIssue>,
) {
    if !spec.command.contains('/') && !spec.command.contains('\\') {
        return;
    }
    let cmd_path = Path::new(&spec.command);
    if is_dangling_symlink(cmd_path) {
        issues.push(
            ctx.issue(
                IssueSeverity::Critical,
                AuditIssueCode::BrokenSymlink,
                format!("binary symlink `{}` is broken", spec.command),
                "Reinstall the MCP server binary and run doctor repair.",
            )
            .with_server(name)
            .mark_auto_fixable(),
        );
        return;
    }
    if !cmd_path.exists() {
        issues.push(
            ctx.issue(
                IssueSeverity::High,
                AuditIssueCode::MissingBinary,
                format!("command `{}` does not exist on disk", spec.command),
                "Update the path to an installed binary or remove the stale entry.",
            )
            .with_server(name)
            .mark_auto_fixable(),
        );
        return;
    }
    if homebrew_prefix(cmd_path).is_some() {
        issues.push(
            ctx.issue(
                IssueSeverity::Medium,
                AuditIssueCode::StaleHomebrewCellar,
                format!(
                    "points into versioned Homebrew Cellar `{}` instead of stable PREFIX/bin symlink",
                    spec.command
                ),
                "Repoint to the stable Homebrew `bin/` symlink.",
            )
            .with_server(name)
            .mark_auto_fixable(),
        );
    }
}

fn record_security_flags(
    ctx: AuditContext<'_>,
    name: &str,
    command: &str,
    flags: EntrySecurityFlags,
    issues: &mut Vec<AuditIssue>,
) {
    if flags.shell_wrapper {
        issues.push(
            ctx.issue(
                IssueSeverity::High,
                AuditIssueCode::ShellWrapper,
                format!("`{name}` launches through a shell wrapper (`{command}`)"),
                "Invoke the target executable directly without `sh -c` / `cmd /c`.",
            )
            .with_server(name),
        );
    }
    if flags.npx_missing_yes {
        issues.push(
            ctx.issue(
                IssueSeverity::High,
                AuditIssueCode::NpxMissingYes,
                format!("`{name}` runs `npx` without `-y`, which can hang stdio clients"),
                "Insert `-y` before the package name.",
            )
            .with_server(name),
        );
    }
    if flags.npx_unpinned {
        issues.push(
            ctx.issue(
                IssueSeverity::Medium,
                AuditIssueCode::UnpinnedNpx,
                format!("`{name}` runs an unpinned `npx` package (supply-chain/drift risk)"),
                "Pin an explicit version (e.g. `@scope/pkg@1.2.3`).",
            )
            .with_server(name),
        );
    }
}

fn check_env_secrets(
    ctx: AuditContext<'_>,
    name: &str,
    spec: &LaunchSpec,
    issues: &mut Vec<AuditIssue>,
) {
    for (k, v) in &spec.env {
        if looks_like_secret_value(k, v) {
            issues.push(
                ctx.issue(
                    IssueSeverity::Critical,
                    AuditIssueCode::PlaintextSecret,
                    format!("plaintext secret detected in env key `{k}` for `{name}`"),
                    format!(
                        "Rotate the credential and reference `${{{k}}}` from your OS keychain or shell environment."
                    ),
                )
                .with_server(name)
                .with_evidence(Some(format!("{k}=<REDACTED>"))),
            );
        }
    }
}

pub(crate) fn inspect_raw_config(
    path: &Path,
    ctx: AuditContext<'_>,
    is_insecure_url: fn(&str) -> bool,
    issues: &mut Vec<AuditIssue>,
) {
    let raw = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == ErrorKind::NotFound => return,
        Err(err) => {
            tracing::debug!(path = %path.display(), error = %err, "cannot read raw client config during audit");
            return;
        }
    };
    if let Some(layout) = ctx.client.layout()
        && let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(&raw)
    {
        let expected_root = crate::storage::jsonedit::key_segments(layout.key)[0];
        if expected_root != "mcpServers" && map.contains_key("mcpServers") {
            issues.push(ctx.issue(
                IssueSeverity::High,
                AuditIssueCode::WrongRootKey,
                format!(
                    "`mcpServers` key found, but {} expects `{}`",
                    ctx.client.title(),
                    layout.key
                ),
                format!("Move entries from `mcpServers` under `{}`.", layout.key),
            ));
        }
        inspect_raw_json_urls(&map, ctx, is_insecure_url, issues);
    }
    check_world_readable(path, &raw, ctx, issues);
}

fn inspect_raw_json_urls(
    root: &serde_json::Map<String, serde_json::Value>,
    ctx: AuditContext<'_>,
    is_insecure_url: fn(&str) -> bool,
    issues: &mut Vec<AuditIssue>,
) {
    let Some(layout) = ctx.client.layout() else {
        return;
    };
    let mut cur = root;
    for seg in crate::storage::jsonedit::key_segments(layout.key) {
        let Some(serde_json::Value::Object(obj)) = cur.get(seg) else {
            return;
        };
        cur = obj;
    }
    for (srv_name, entry_val) in cur {
        let Some(entry_obj) = entry_val.as_object() else {
            continue;
        };
        check_entry_urls(ctx, srv_name, entry_obj, is_insecure_url, issues);
    }
}

fn check_entry_urls(
    ctx: AuditContext<'_>,
    srv_name: &str,
    entry_obj: &serde_json::Map<String, serde_json::Value>,
    is_insecure_url: fn(&str) -> bool,
    issues: &mut Vec<AuditIssue>,
) {
    for url_key in ["url", "serverUrl"] {
        if let Some(url) = entry_obj.get(url_key).and_then(|v| v.as_str())
            && is_insecure_url(url)
        {
            issues.push(
                ctx.issue(
                    IssueSeverity::High,
                    AuditIssueCode::InsecureTransport,
                    format!("`{srv_name}` uses cleartext remote URL `{url}` (no TLS)"),
                    "Switch remote endpoints to `https://` or `wss://` (use `http://` only for loopback `127.0.0.1`).",
                )
                .with_server(srv_name),
            );
        }
    }
}

#[cfg(unix)]
fn check_world_readable(
    path: &Path,
    raw: &str,
    ctx: AuditContext<'_>,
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
            issues.push(
                ctx.issue(
                    IssueSeverity::Low,
                    AuditIssueCode::WorldReadableConfig,
                    format!(
                        "config `{}` is readable by other users (mode {:04o})",
                        path.display(),
                        mode & 0o777
                    ),
                    format!("Run `chmod 600 \"{}\"`.", path.display()),
                )
                .mark_auto_fixable(),
            );
        }
    }
}

#[cfg(not(unix))]
fn check_world_readable(
    _path: &Path,
    _raw: &str,
    _ctx: AuditContext<'_>,
    _issues: &mut Vec<AuditIssue>,
) {
}
