//! Full environment and client diagnostic bundle for bug reports, CI, and self-checks.

use std::fs;
use std::path::PathBuf;

use serde::Serialize;

use crate::core::apply::Scope;
use crate::core::client::Client;
use crate::core::entry::Entry;
use crate::core::env::Env;

use super::backup::list_backups;
use super::doctor::{DoctorReport, DoctorSeverity, diagnose};

/// Per-client diagnostic probe summarizing config existence, symlink target, readability,
/// and presence of client CLI binaries.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ClientDiagnostic {
    /// Client ID.
    pub id: &'static str,
    /// Client category (`ide`, `neovim`, `editor`, `extension`, `cli`, `app`).
    pub category: &'static str,
    /// Whether this client was detected on the machine.
    pub detected: bool,
    /// Config path for the requested scope.
    pub config_path: Option<PathBuf>,
    /// Whether `config_path` exists.
    pub config_exists: bool,
    /// Whether `config_path` is a symlink (e.g. dotfile manager).
    pub is_symlink: bool,
    /// Resolved symlink target when `is_symlink` is `true`.
    pub symlink_target: Option<PathBuf>,
    /// Whether a rolling backup file exists beside `config_path`.
    pub has_backup: bool,
    /// Whether the config file is readable as UTF-8.
    pub readable: bool,
    /// First detected CLI program path on `PATH`, when applicable.
    pub cli_path: Option<PathBuf>,
}

/// Complete machine + client diagnostic bundle (serializable to JSON or Markdown).
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct DiagnosticsBundle {
    /// Operating system target string (`macos`, `linux`, `windows`).
    pub os: &'static str,
    /// Target CPU architecture (`aarch64`, `x86_64`, etc.).
    pub arch: &'static str,
    /// Resolved home directory.
    pub home: PathBuf,
    /// Resolved working directory.
    pub cwd: PathBuf,
    /// Number of clients detected out of total inspected.
    pub detected_count: usize,
    /// Total number of rolling backup files discovered.
    pub backup_count: usize,
    /// Per-client filesystem and CLI diagnostics.
    pub clients: Vec<ClientDiagnostic>,
    /// Doctor entry-level findings (missing binaries, stale Cellar, drifted args/env).
    pub doctor: DoctorReport,
}

impl DiagnosticsBundle {
    /// Renders a concise Markdown report suitable for pasting into an issue or terminal.
    #[must_use]
    pub fn to_markdown(&self) -> String {
        let mut out = String::new();
        out.push_str("# mcp-dock Diagnostics\n\n");
        out.push_str(&format!(
            "- OS / Arch: `{}` / `{}`\n- Detected clients: `{}` / `{}`\n- Backups found: `{}`\n- Doctor: `{}` ok, `{}` warnings, `{}` errors\n\n",
            self.os,
            self.arch,
            self.detected_count,
            self.clients.len(),
            self.backup_count,
            self.doctor.healthy_count,
            self.doctor.warning_count,
            self.doctor.error_count,
        ));
        out.push_str("| Client | Category | Detected | Config | Backup | CLI |\n");
        out.push_str("| --- | --- | --- | --- | --- | --- |\n");
        for c in &self.clients {
            if !c.detected && !c.config_exists {
                continue;
            }
            let cfg = c
                .config_path
                .as_ref()
                .map_or_else(|| "-".to_owned(), |p| p.display().to_string());
            let cli = c
                .cli_path
                .as_ref()
                .map_or_else(|| "-".to_owned(), |p| p.display().to_string());
            out.push_str(&format!(
                "| `{}` | `{}` | `{}` | `{cfg}` | `{}` | `{cli}` |\n",
                c.id,
                c.category,
                if c.detected { "yes" } else { "no" },
                if c.has_backup { "yes" } else { "no" },
            ));
        }
        if !self.doctor.findings.is_empty() {
            out.push_str("\n## Doctor findings\n\n");
            for f in &self.doctor.findings {
                out.push_str(&format!(
                    "- **{}** `{}`: {}\n",
                    match f.severity {
                        DoctorSeverity::Ok => "ok",
                        DoctorSeverity::Warning => "warn",
                        DoctorSeverity::Error => "error",
                    },
                    f.client,
                    f.message
                ));
            }
        }
        out
    }
}

/// Collects a full read-only [`DiagnosticsBundle`] across `clients` without touching disk.
#[must_use]
pub fn collect_diagnostics(
    env: &Env,
    clients: &[Client],
    scope: Scope,
    entries: &[Entry],
) -> DiagnosticsBundle {
    let backups = list_backups(env, clients, scope);
    let mut client_diags = Vec::with_capacity(clients.len());
    let mut detected_count = 0usize;

    for &client in clients {
        let detected = client.detected(env);
        if detected {
            detected_count += 1;
        }
        let config_path = match scope {
            Scope::User => client.user_path(env),
            Scope::Project => client.project_path(env),
        };
        let (config_exists, is_symlink, symlink_target, readable, has_backup) = if let Some(ref p) =
            config_path
        {
            let exists = p.exists();
            let is_sym = fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink());
            let sym_tgt = if is_sym {
                match fs::read_link(p) {
                    Ok(target) => Some(target),
                    Err(err) => {
                        tracing::debug!(path = %p.display(), error = %err, "cannot resolve symlink target");
                        None
                    }
                }
            } else {
                None
            };
            let read_ok = if exists {
                fs::read_to_string(p).is_ok()
            } else {
                true
            };
            let bak = backups.iter().any(|b| b.client == client.id());
            (exists, is_sym, sym_tgt, read_ok, bak)
        } else {
            (false, false, None, true, false)
        };
        let cli_path = client
            .programs()
            .iter()
            .find_map(|prog| env.find_program(prog));
        client_diags.push(ClientDiagnostic {
            id: client.id(),
            category: client.category().as_str(),
            detected,
            config_path,
            config_exists,
            is_symlink,
            symlink_target,
            has_backup,
            readable,
            cli_path,
        });
    }

    let doctor = diagnose(env, clients, scope, entries);
    DiagnosticsBundle {
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        home: env.home.clone(),
        cwd: env.cwd.clone(),
        detected_count,
        backup_count: backups.len(),
        clients: client_diags,
        doctor,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::env::Os;

    #[test]
    fn collects_diagnostics_and_renders_markdown() {
        let dir = tempfile::tempdir().unwrap();
        let env = Env::rooted(dir.path(), Os::Mac);
        let cursor_dir = dir.path().join("home").join(".cursor");
        fs::create_dir_all(&cursor_dir).unwrap();
        fs::write(cursor_dir.join("mcp.json"), "{}\n").unwrap();

        let bundle =
            collect_diagnostics(&env, &[Client::Cursor, Client::Jetbrains], Scope::User, &[]);
        assert_eq!(bundle.detected_count, 1);
        let md = bundle.to_markdown();
        assert!(md.contains("# mcp-dock Diagnostics"));
        assert!(md.contains("cursor"));
    }
}
