//! Explicit config backup, listing, and one-line restore helpers, plus binary install-method
//! detection and in-place entry upgrade across registered clients.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::core::apply::{Job, Scope, Task, perform, registered};
use crate::core::client::Client;
use crate::core::entry::Entry;
use crate::core::env::Env;
use crate::core::error::InstallError;
use crate::core::report::{ClientReport, Status};
use crate::storage::atomic::{BACKUP_SUFFIX, DryRunMode, backup_path};

/// Backup strategy applied before modifying a client configuration file.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum BackupPolicy {
    /// Maintain a single rolling `<file>.bak-mcp-install` backup beside each changed config (default).
    #[default]
    Rolling,
    /// Save a unique numbered backup `<file>.bak-mcp-install-<unix-secs>` without overwriting earlier backups.
    Timestamped,
    /// Do not create a backup file before replacing.
    Skip,
}

/// Information about an existing backup file found on disk.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct BackupInfo {
    /// Client ID that owns this config.
    pub client: &'static str,
    /// Live configuration file path.
    pub config_path: PathBuf,
    /// Backup file path on disk.
    pub backup_path: PathBuf,
}

/// Creates a backup copy of `config_path` according to `policy`. Returns `Ok(None)` when
/// `config_path` does not exist yet or `policy` is [`BackupPolicy::Skip`].
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if copying fails.
pub fn backup_config(
    config_path: &Path,
    policy: BackupPolicy,
) -> Result<Option<PathBuf>, InstallError> {
    if policy == BackupPolicy::Skip || !config_path.exists() {
        return Ok(None);
    }
    let dest = match policy {
        BackupPolicy::Rolling => backup_path(config_path),
        BackupPolicy::Timestamped => {
            let secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let mut name = config_path.file_name().unwrap_or_default().to_os_string();
            name.push(format!("{BACKUP_SUFFIX}-{secs}"));
            config_path.with_file_name(name)
        }
        BackupPolicy::Skip => return Ok(None),
    };
    if fs::symlink_metadata(&dest).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(InstallError::ConfigRead(format!(
            "refusing to write backup through symlink {}",
            dest.display()
        )));
    }
    fs::copy(config_path, &dest).map_err(|source| InstallError::Io {
        path: Some(dest.clone()),
        context: format!("cannot back up {}", config_path.display()),
        source,
    })?;
    Ok(Some(dest))
}

/// Restores `config_path` from its rolling backup `<config_path>.bak-mcp-install`.
/// Returns `Ok(true)` if restored, `Ok(false)` if no backup exists.
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if copying the backup back fails.
pub fn restore_backup(config_path: &Path) -> Result<bool, InstallError> {
    let src = backup_path(config_path);
    if !src.exists() {
        return Ok(false);
    }
    if fs::symlink_metadata(&src).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(InstallError::ConfigRead(format!(
            "refusing to restore backup from symlink {}",
            src.display()
        )));
    }
    fs::copy(&src, config_path).map_err(|source| InstallError::Io {
        path: Some(config_path.to_path_buf()),
        context: format!("cannot restore from {}", src.display()),
        source,
    })?;
    Ok(true)
}

/// Lists every rolling backup currently present for `clients` in `scope`.
#[must_use]
pub fn list_backups(env: &Env, clients: &[Client], scope: Scope) -> Vec<BackupInfo> {
    let mut out = Vec::new();
    for &client in clients {
        let Some(cfg) = (match scope {
            Scope::User => client.user_path(env),
            Scope::Project => client.project_path(env),
        }) else {
            continue;
        };
        let bak = backup_path(&cfg);
        if bak.exists() {
            out.push(BackupInfo {
                client: client.id(),
                config_path: cfg,
                backup_path: bak,
            });
        }
    }
    out
}

/// How an MCP server binary itself was installed on the host machine.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BinaryInstallMethod {
    /// Installed via Homebrew (`PREFIX/bin/` / Cellar).
    Homebrew,
    /// Installed via `mise` (`~/.local/share/mise/installs/...`).
    Mise,
    /// Installed via `cargo install` (`~/.cargo/bin/...`).
    Cargo,
    /// Downloaded standalone release archive or local custom path.
    Archive,
}

/// Detects how `exe_path` was installed (`homebrew`, `mise`, `cargo`, or `archive`).
#[must_use]
pub fn detect_binary_install_method(exe_path: &Path) -> BinaryInstallMethod {
    let text = exe_path.to_string_lossy();
    let is_linuxbrew = exe_path
        .components()
        .any(|c| c.as_os_str() == "linuxbrew" || c.as_os_str() == ".linuxbrew");
    if text.contains("/Cellar/") || text.contains("/opt/homebrew/") || is_linuxbrew {
        BinaryInstallMethod::Homebrew
    } else if text.contains("/mise/installs/") || text.contains("/.local/share/mise/") {
        BinaryInstallMethod::Mise
    } else if text.contains("/.cargo/bin/") || text.contains("\\.cargo\\bin\\") {
        BinaryInstallMethod::Cargo
    } else {
        BinaryInstallMethod::Archive
    }
}

/// Upgrades only already-registered entries named `names` in `clients`, rewriting their
/// executable command to `new_command` while preserving each entry's existing `args` and `env`.
#[must_use]
pub fn upgrade_registered_entries(
    env: &Env,
    clients: &[Client],
    scope: Scope,
    names: &[String],
    new_command: &str,
    mode: DryRunMode,
) -> Vec<ClientReport> {
    let mut reports = Vec::new();
    for &client in clients {
        let existing = match registered(env, client, scope) {
            Ok(existing) => existing,
            Err(error) => {
                tracing::debug!(client = client.id(), %error, "skipping unreadable client config during upgrade");
                continue;
            }
        };
        let to_upgrade: Vec<Entry> = names
            .iter()
            .filter_map(|name| {
                let spec = existing.get(name)?.as_ref()?;
                let mut updated = spec.clone();
                updated.command = new_command.to_owned();
                Some(Entry {
                    name: name.clone(),
                    spec: updated,
                })
            })
            .collect();
        if to_upgrade.is_empty() {
            continue;
        }
        let job = Job {
            env,
            scope,
            dry_run: mode.is_dry_run(),
        };
        let task = Task::Install {
            entries: &to_upgrade,
            force: true,
        };
        let report = perform(&job, client, &task);
        if report.problem.is_some()
            || report.entries.iter().any(|e| {
                matches!(
                    e.status,
                    Status::Replaced | Status::Added | Status::Unchanged
                )
            })
        {
            reports.push(report);
        }
    }
    reports
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::core::entry::LaunchSpec;
    use crate::core::env::Os;

    #[test]
    fn backs_up_restores_and_upgrades_existing_entries_preserving_args() {
        let dir = tempfile::tempdir().unwrap();
        let env = Env::rooted(dir.path(), Os::Mac);
        let original = Entry {
            name: "demo".to_owned(),
            spec: LaunchSpec {
                command: "/old/bin/demo".to_owned(),
                args: vec!["--custom".to_owned(), "fast".to_owned()],
                env: BTreeMap::from([("KEEP_ME".to_owned(), "yes".to_owned())]),
            },
        };
        let job = Job {
            env: &env,
            scope: Scope::User,
            dry_run: false,
        };
        let _ = perform(
            &job,
            Client::Cursor,
            &Task::Install {
                entries: &[original],
                force: true,
            },
        );

        let cfg = Client::Cursor.user_path(&env).unwrap();
        let bak = backup_config(&cfg, BackupPolicy::Rolling).unwrap().unwrap();
        assert!(bak.exists());
        assert_eq!(list_backups(&env, &[Client::Cursor], Scope::User).len(), 1);

        let upgraded = upgrade_registered_entries(
            &env,
            &[Client::Cursor],
            Scope::User,
            &["demo".to_owned()],
            "/new/bin/demo",
            DryRunMode::Apply,
        );
        assert_eq!(upgraded.len(), 1);
        assert_eq!(upgraded[0].entries[0].status, Status::Replaced);

        let after = registered(&env, Client::Cursor, Scope::User).unwrap();
        let spec = after.get("demo").unwrap().as_ref().unwrap();
        assert_eq!(spec.command, "/new/bin/demo");
        assert_eq!(spec.args, vec!["--custom", "fast"]);
        assert_eq!(spec.env.get("KEEP_ME").map(String::as_str), Some("yes"));

        assert!(restore_backup(&cfg).unwrap());
        let restored = registered(&env, Client::Cursor, Scope::User).unwrap();
        assert_eq!(
            restored.get("demo").unwrap().as_ref().unwrap().command,
            "/old/bin/demo"
        );
    }

    #[test]
    fn detects_binary_install_methods() {
        assert_eq!(
            detect_binary_install_method(Path::new("/opt/homebrew/Cellar/demo/1.0/bin/demo")),
            BinaryInstallMethod::Homebrew
        );
        assert_eq!(
            detect_binary_install_method(Path::new(
                "/Users/a/.local/share/mise/installs/demo/1.0/demo"
            )),
            BinaryInstallMethod::Mise
        );
        assert_eq!(
            detect_binary_install_method(Path::new("/Users/a/.cargo/bin/demo")),
            BinaryInstallMethod::Cargo
        );
        assert_eq!(
            detect_binary_install_method(Path::new("/usr/local/bin/demo")),
            BinaryInstallMethod::Archive
        );
    }
}
