//! Error types and compiler-style diagnostic formatting across `mcp-dock`.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use serde::Serialize;

use crate::storage::redact::redact_secrets;

/// Structured, human-friendly diagnostic report with error code, file location, redacted source
/// excerpt with caret pointer, plain-English explanation, remediation steps, and docs URL.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ErrorReport {
    /// Stable diagnostic identifier (e.g. `MCPDOCK-E005`).
    pub code: &'static str,
    /// One-line summary of what failed.
    pub title: String,
    /// Optional client identifier (`antigravity`, `cursor`, `claude`, etc.).
    pub client: Option<&'static str>,
    /// Optional server entry name.
    pub server: Option<String>,
    /// Path related to the failure, when known.
    pub path: Option<PathBuf>,
    /// 1-based line number inside `path`, when known.
    pub line: Option<usize>,
    /// 1-based column number inside `path`, when known.
    pub column: Option<usize>,
    /// Secret-redacted source snippet showing context around `line:column`.
    pub excerpt: Option<String>,
    /// Plain-English explanation of why this happened.
    pub why: Option<String>,
    /// Concrete, ordered remediation actions.
    pub fixes: Vec<String>,
    /// Official documentation link, when applicable.
    pub docs_url: Option<&'static str>,
}

impl ErrorReport {
    /// Renders a crisp multi-line diagnostic inspired by `rustc`/`miette` output.
    #[must_use]
    pub fn render_human(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("error[{}]: {}\n", self.code, self.title));
        if let Some(ref path) = self.path {
            match (self.line, self.column) {
                (Some(line), Some(col)) => {
                    out.push_str(&format!("  --> {}:{line}:{col}\n", path.display()));
                }
                (Some(line), None) => {
                    out.push_str(&format!("  --> {}:{line}\n", path.display()));
                }
                _ => {
                    out.push_str(&format!("  --> {}\n", path.display()));
                }
            }
        }
        if let Some(client) = self.client {
            out.push_str(&format!("  client: {client}"));
            if let Some(ref srv) = self.server {
                out.push_str(&format!(" (server: {srv})"));
            }
            out.push('\n');
        }
        if let Some(ref excerpt) = self.excerpt {
            out.push_str(excerpt);
            if !excerpt.ends_with('\n') {
                out.push('\n');
            }
        }
        if let Some(ref why) = self.why {
            out.push_str(&format!("  why: {why}\n"));
        }
        for (idx, fix) in self.fixes.iter().enumerate() {
            if self.fixes.len() == 1 {
                out.push_str(&format!("  fix: {fix}\n"));
            } else {
                out.push_str(&format!("  fix {}: {fix}\n", idx + 1));
            }
        }
        if let Some(docs) = self.docs_url {
            out.push_str(&format!("  docs: {docs}\n"));
        }
        out
    }

    /// Serializes this diagnostic as pretty JSON.
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self)
            .unwrap_or_else(|_| format!("{{\"code\":\"{}\"}}", self.code))
    }
}

/// Extracts `(line, column)` from `serde_json` (`at line N column M`) or TOML error strings.
#[must_use]
pub fn extract_line_col(message: &str) -> Option<(usize, usize)> {
    if let Some(idx) = message.find("line ") {
        let after = &message[idx + 5..];
        let line_digits: String = after.chars().take_while(char::is_ascii_digit).collect();
        let line = line_digits.parse::<usize>().ok()?;
        let col = after
            .find("column ")
            .and_then(|c| {
                let digits: String = after[c + 7..]
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .collect();
                digits.parse::<usize>().ok()
            })
            .unwrap_or(1);
        return Some((line, col));
    }
    None
}

/// Builds a secret-redacted numbered source excerpt centered on `line` with a caret at `col`.
#[must_use]
pub fn build_source_excerpt(path: &Path, line: usize, col: usize) -> Option<String> {
    let raw = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return None,
        Err(err) => {
            tracing::debug!(path = %path.display(), error = %err, "cannot read source excerpt");
            return None;
        }
    };
    let lines: Vec<&str> = raw.lines().collect();
    if line == 0 || line > lines.len() {
        return None;
    }
    let start = line.saturating_sub(2).max(1);
    let end = (line + 1).min(lines.len());
    let width = end.to_string().len();
    let mut out = String::new();
    out.push_str(&format!("{:>width$} |\n", ""));
    for n in start..=end {
        let safe_line = redact_secrets(lines[n - 1]);
        out.push_str(&format!("{n:>width$} | {safe_line}\n"));
        if n == line {
            let caret_pad = col.saturating_sub(1).min(safe_line.len());
            out.push_str(&format!(
                "{:>width$} | {}^ here\n",
                "",
                " ".repeat(caret_pad)
            ));
        }
    }
    Some(out)
}

/// Failure returned while inspecting the host environment, reading an existing client config,
/// or running a client CLI command.
#[derive(Debug)]
pub enum InstallError {
    /// Home directory could not be determined from the environment.
    MissingHomeDir,
    /// Reading the process working directory failed.
    CurrentDir(io::Error),
    /// Resolving the current executable path failed.
    CurrentExe(io::Error),
    /// Canonicalizing the executable path failed.
    CanonicalizeExe {
        /// Path that failed to canonicalize.
        path: PathBuf,
        /// Underlying filesystem error.
        source: io::Error,
    },
    /// Reading or parsing an existing JSON, TOML, or YAML client config failed.
    ConfigRead(String),
    /// Spawning an external client CLI failed.
    CommandSpawn {
        /// Human-readable command line that failed to launch.
        command: String,
        /// Underlying spawn error.
        source: io::Error,
    },
    /// An external client CLI exited with a non-zero status.
    CommandFailed {
        /// Human-readable command line that failed.
        command: String,
        /// Non-zero exit status reported by the child process.
        status: ExitStatus,
        /// First non-empty stderr or stdout diagnostic from the child process.
        detail: String,
    },
    /// A filesystem I/O operation failed while reading or writing a file.
    Io {
        /// Optional path involved in the operation.
        path: Option<PathBuf>,
        /// Operation context (e.g. `"read secret file"`).
        context: String,
        /// Underlying OS I/O error.
        source: io::Error,
    },
    /// A required environment variable was missing or contained invalid Unicode.
    EnvVar {
        /// Environment variable name.
        name: String,
        /// Underlying [`std::env::VarError`].
        source: std::env::VarError,
    },
    /// A serialization, parsing, or adapter error preserving the underlying typed source error.
    External {
        /// Operation context describing what failed.
        context: String,
        /// Underlying typed error source.
        source: Box<dyn std::error::Error + Send + Sync>,
    },
}

impl InstallError {
    /// Stable diagnostic code (`MCPDOCK-E001`..`MCPDOCK-E007`).
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::MissingHomeDir => "MCPDOCK-E001",
            Self::CurrentDir(_) => "MCPDOCK-E002",
            Self::CurrentExe(_) => "MCPDOCK-E003",
            Self::CanonicalizeExe { .. } => "MCPDOCK-E004",
            Self::ConfigRead(_) => "MCPDOCK-E005",
            Self::CommandSpawn { .. } => "MCPDOCK-E006",
            Self::CommandFailed { .. } => "MCPDOCK-E007",
            Self::Io { .. } => "MCPDOCK-E008",
            Self::EnvVar { .. } => "MCPDOCK-E009",
            Self::External { .. } => "MCPDOCK-E010",
        }
    }

    /// Converts this error into a rich, secret-redacted [`ErrorReport`].
    #[must_use]
    pub fn diagnostic(&self) -> ErrorReport {
        match self {
            Self::MissingHomeDir => ErrorReport {
                code: self.code(),
                title: "cannot find the user home directory".to_owned(),
                client: None,
                server: None,
                path: None,
                line: None,
                column: None,
                excerpt: None,
                why: Some(
                    "HOME (macOS/Linux) or USERPROFILE (Windows) is missing or empty in the process environment."
                        .to_owned(),
                ),
                fixes: vec![
                    "Set `HOME` (Unix) or `USERPROFILE` (Windows) before running the installer."
                        .to_owned(),
                    "Or pass an explicit `Env::rooted(...)` when calling `mcp-dock` programmatically."
                        .to_owned(),
                ],
                docs_url: None,
            },
            Self::CurrentDir(source) => ErrorReport {
                code: self.code(),
                title: format!("cannot read the current working directory: {source}"),
                client: None,
                server: None,
                path: None,
                line: None,
                column: None,
                excerpt: None,
                why: Some("The directory may have been deleted, moved, or lack read permission.".to_owned()),
                fixes: vec!["`cd` into an existing readable project directory and retry.".to_owned()],
                docs_url: None,
            },
            Self::CurrentExe(source) => ErrorReport {
                code: self.code(),
                title: format!("cannot determine the path of this executable: {source}"),
                client: None,
                server: None,
                path: None,
                line: None,
                column: None,
                excerpt: None,
                why: Some("The operating system did not expose the running binary path.".to_owned()),
                fixes: vec!["Pass an explicit binary path via `ServerTarget::local_binary(...)`.".to_owned()],
                docs_url: None,
            },
            Self::CanonicalizeExe { path, source } => ErrorReport {
                code: self.code(),
                title: format!("cannot resolve executable path `{}`: {source}", path.display()),
                client: None,
                server: None,
                path: Some(path.clone()),
                line: None,
                column: None,
                excerpt: None,
                why: Some("The binary or a parent symlink may be dangling or unreadable.".to_owned()),
                fixes: vec![
                    format!("Check the symlink target with `ls -la \"{}\"`.", path.display()),
                    "Reinstall the server binary or run `mcp-dock` doctor repair.".to_owned(),
                ],
                docs_url: None,
            },
            Self::ConfigRead(message) => {
                let safe_msg = redact_secrets(message);
                let loc = extract_line_col(&safe_msg);
                let path = extract_path(&safe_msg);
                let excerpt = match (&path, loc) {
                    (Some(p), Some((l, c))) => build_source_excerpt(p, l, c),
                    _ => None,
                };
                let mut fixes = Vec::new();
                if safe_msg.contains("JSONC") || safe_msg.contains("comments") {
                    fixes.push(
                        "Use the printed snippet to add the entry manually without stripping comments."
                            .to_owned(),
                    );
                } else if safe_msg.contains("not valid JSON") || safe_msg.contains("trailing comma")
                {
                    fixes.push(
                        "Fix the JSON syntax error (common causes: trailing comma, missing quote, or unescaped backslash)."
                            .to_owned(),
                    );
                } else if safe_msg.contains("not valid TOML") {
                    fixes.push("Validate TOML syntax and ensure `[mcp_servers.<name>]` headers are unique.".to_owned());
                } else if safe_msg.contains("YAML") || safe_msg.contains("tab indentation") {
                    fixes.push("Replace tabs with 2-space indentation in `config.yaml` and verify mapping colons.".to_owned());
                } else {
                    fixes.push("Inspect the file permissions and content, or restore from `<file>.bak-mcp-install`.".to_owned());
                }
                fixes.push("Run automatic doctor audit to inspect all detected clients at once.".to_owned());
                ErrorReport {
                    code: self.code(),
                    title: safe_msg,
                    client: None,
                    server: None,
                    path,
                    line: loc.map(|(l, _)| l),
                    column: loc.map(|(_, c)| c),
                    excerpt,
                    why: Some(
                        "mcp-dock refused to overwrite the file so existing user settings and comments cannot be lost."
                            .to_owned(),
                    ),
                    fixes,
                    docs_url: None,
                }
            }
            Self::CommandSpawn { command, source } => {
                let safe_cmd = redact_secrets(command);
                ErrorReport {
                    code: self.code(),
                    title: format!("cannot run `{safe_cmd}`: {source}"),
                    client: None,
                    server: None,
                    path: None,
                    line: None,
                    column: None,
                    excerpt: None,
                    why: Some(
                        if source.kind() == io::ErrorKind::NotFound {
                            "The executable was not found on `PATH`.".to_owned()
                        } else {
                            "The operating system denied or failed to launch the child process.".to_owned()
                        },
                    ),
                    fixes: vec![
                        "Install the client CLI or verify it is executable and present on `PATH`.".to_owned(),
                        "Or use `InstallMethod::File` / `InstallMethod::Snippet` to bypass the CLI.".to_owned(),
                    ],
                    docs_url: None,
                }
            }
            Self::CommandFailed {
                command,
                status,
                detail,
            } => {
                let safe_cmd = redact_secrets(command);
                let safe_detail = redact_secrets(detail);
                ErrorReport {
                    code: self.code(),
                    title: format!("`{safe_cmd}` exited with {status}: {safe_detail}"),
                    client: None,
                    server: None,
                    path: None,
                    line: None,
                    column: None,
                    excerpt: None,
                    why: Some("The client CLI rejected the arguments or encountered an internal error.".to_owned()),
                    fixes: vec![
                        format!("Re-run `{safe_cmd}` directly in a terminal to see the full output."),
                        "If the client CLI version is outdated, upgrade it or switch to `InstallMethod::Snippet`.".to_owned(),
                    ],
                    docs_url: None,
                }
            }
            Self::Io {
                path,
                context,
                source,
            } => ErrorReport {
                code: self.code(),
                title: match path {
                    Some(p) => format!("{context} ({}): {source}", p.display()),
                    None => format!("{context}: {source}"),
                },
                client: None,
                server: None,
                path: path.clone(),
                line: None,
                column: None,
                excerpt: None,
                why: Some("The filesystem operation returned an OS error.".to_owned()),
                fixes: vec![
                    "Verify the parent directory exists and permissions allow access.".to_owned(),
                ],
                docs_url: None,
            },
            Self::EnvVar { name, source } => ErrorReport {
                code: self.code(),
                title: format!("environment variable `{name}` unavailable: {source}"),
                client: None,
                server: None,
                path: None,
                line: None,
                column: None,
                excerpt: None,
                why: Some(
                    "The referenced secret environment variable is not exported or not valid UTF-8."
                        .to_owned(),
                ),
                fixes: vec![format!(
                    "Export `{name}` in your shell or configure it in your OS keychain."
                )],
                docs_url: None,
            },
            Self::External { context, source } => ErrorReport {
                code: self.code(),
                title: redact_secrets(&format!("{context}: {source}")),
                client: None,
                server: None,
                path: None,
                line: None,
                column: None,
                excerpt: None,
                why: Some("An underlying parser, serializer, or MCP transport returned an error.".to_owned()),
                fixes: vec!["Inspect the underlying error cause and re-run with tracing enabled.".to_owned()],
                docs_url: None,
            },
        }
    }

    /// Formats this error as a multi-line human-readable diagnostic report.
    #[must_use]
    pub fn render_pretty(&self) -> String {
        self.diagnostic().render_human()
    }
}

fn extract_path(message: &str) -> Option<PathBuf> {
    let candidate = message.split(':').next()?.trim();
    let trimmed = candidate
        .strip_prefix("cannot read ")
        .or_else(|| candidate.strip_prefix("cannot write "))
        .unwrap_or(candidate)
        .trim();
    if trimmed.contains('/') || trimmed.contains('\\') {
        Some(PathBuf::from(trimmed.split_whitespace().next()?))
    } else {
        None
    }
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingHomeDir => f.write_str("cannot find the home folder"),
            Self::CurrentDir(source) => write!(f, "cannot read the current folder: {source:#}"),
            Self::CurrentExe(source) => {
                write!(f, "cannot find the path of this program: {source:#}")
            }
            Self::CanonicalizeExe { path, source } => {
                write!(f, "cannot resolve {}: {source:#}", path.display())
            }
            Self::ConfigRead(message) => f.write_str(&redact_secrets(message)),
            Self::CommandSpawn { command, source } => {
                write!(f, "cannot run `{}`: {source:#}", redact_secrets(command))
            }
            Self::CommandFailed {
                command,
                status,
                detail,
            } => write!(
                f,
                "`{}` exited with {status}: {}",
                redact_secrets(command),
                redact_secrets(detail)
            ),
            Self::Io {
                path: Some(path),
                context,
                source,
            } => write!(f, "{context} ({}): {source:#}", path.display()),
            Self::Io {
                path: None,
                context,
                source,
            } => write!(f, "{context}: {source:#}"),
            Self::EnvVar { name, source } => {
                write!(f, "environment variable `{name}` unavailable: {source:#}")
            }
            Self::External { context, source } => {
                f.write_str(&redact_secrets(&format!("{context}: {source:#}")))
            }
        }
    }
}

impl From<crate::storage::StorageError> for InstallError {
    fn from(error: crate::storage::StorageError) -> Self {
        Self::ConfigRead(error.to_string())
    }
}

impl From<crate::storage::ValidationError> for InstallError {
    fn from(error: crate::storage::ValidationError) -> Self {
        Self::ConfigRead(error.to_string())
    }
}

impl std::error::Error for InstallError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::CurrentDir(source)
            | Self::CurrentExe(source)
            | Self::CanonicalizeExe { source, .. }
            | Self::CommandSpawn { source, .. }
            | Self::Io { source, .. } => Some(source),
            Self::EnvVar { source, .. } => Some(source),
            Self::External { source, .. } => Some(source.as_ref()),
            Self::MissingHomeDir | Self::ConfigRead(_) | Self::CommandFailed { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_pretty_diagnostic_with_excerpt_caret_and_redaction() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("mcp.json");
        fs::write(
            &path,
            "{\n  \"API_KEY\": \"sk-secretvalue123456789\",\n  \"mcpServers\": {},\n}\n",
        )
        .expect("write");
        let err = InstallError::ConfigRead(format!(
            "{}: is not valid JSON (trailing comma at line 4 column 1)",
            path.display()
        ));
        let rendered = err.render_pretty();
        assert!(rendered.contains("error[MCPDOCK-E005]"));
        assert!(rendered.contains(":4:1"));
        assert!(rendered.contains("^ here"));
        assert!(rendered.contains("<REDACTED>"));
        assert!(!rendered.contains("sk-secretvalue123456789"));
        assert!(rendered.contains("fix 1:"));
    }
}
