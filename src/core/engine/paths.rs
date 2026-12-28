//! Path inspection, install-location discovery, and custom install-path APIs.
//!
//! Lets callers query a client's exact config path, backup path, CLI path, symlink target, and
//! permissions for either scope, or install directly into an explicit custom file path (such as
//! a VS Code named profile, portable config, or isolated CI file) while keeping atomic writes,
//! backups, JSONC comment safety, and Unix `0o600` new-file permissions.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::storage::atomic::{self, DryRunMode};
use crate::storage::codec::{ConflictPolicy, StorageOp};
use crate::storage::redact::{
    audit_env_secret_messages, check_endpoint_url, check_env_var_name, check_header,
    check_safe_name, is_insecure_remote_url,
};
use crate::storage::{jsonfile, tomlfile, yamlfile};

use crate::core::client::{Client, Kind};
use crate::core::env::{Env, Os};
use crate::core::error::InstallError;
use crate::core::report::{
    ClientReport, Preview, Problem, apply_storage_result, problem_from_storage,
};
use crate::core::spec::entry::{Entry, Existing, existing_from_storage};

use super::apply::{Job, Scope};
use super::protocol::{InstallMethod, InstallOptions, ServerTarget, install_target};
use super::remote_json::{RemoteConflictPolicy, write_remote_json};
use super::status::{EntryState, inspect_client};

/// Complete path and filesystem metadata for one [`Client`] in one [`Scope`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ClientPaths {
    /// Client ID (`antigravity`, `cursor`, `warp`, `crush`, etc.).
    pub id: &'static str,
    /// Human-readable display title.
    pub title: &'static str,
    /// Client category (`ide`, `neovim`, `editor`, `extension`, `cli`, `terminal`, `app`, `os`).
    pub category: &'static str,
    /// User-scope config file path, when documented on this OS.
    pub user_path: Option<PathBuf>,
    /// Project-scope config file path, when documented.
    pub project_path: Option<PathBuf>,
    /// Active config file path for the requested scope.
    pub active_path: Option<PathBuf>,
    /// Rolling backup path (`<active_path>.bak-mcp-install`) beside `active_path`.
    pub backup_path: Option<PathBuf>,
    /// First detected CLI executable path on `PATH`, when applicable.
    pub cli_path: Option<PathBuf>,
    /// Whether `active_path` currently exists on disk.
    pub exists: bool,
    /// Whether `active_path` is a symlink.
    pub is_symlink: bool,
    /// Resolved target path when `is_symlink` is `true`.
    pub symlink_target: Option<PathBuf>,
    /// Unix file mode formatted as octal (e.g. `"0600"`), `None` on non-Unix or if missing.
    pub permissions_octal: Option<String>,
    /// Config format (`json`, `toml`, `toml-array`, `yaml`, `goose-yaml`, `claude-cli`, `codex`).
    pub format: &'static str,
    /// JSON/TOML/YAML root key holding servers, when applicable.
    pub root_key: Option<&'static str>,
    /// Whether this client was detected as installed on `env`.
    pub detected: bool,
    /// Official client documentation URL.
    pub docs_url: &'static str,
}

/// Returns the documented config file path for `client` in `scope`, if supported on `env.os`.
#[must_use]
pub fn client_config_path(env: &Env, client: Client, scope: Scope) -> Option<PathBuf> {
    match scope {
        Scope::User => client.user_path(env),
        Scope::Project => client.project_path(env),
    }
}

/// Returns the rolling backup path beside `client`'s config file in `scope`.
#[must_use]
pub fn client_backup_path(env: &Env, client: Client, scope: Scope) -> Option<PathBuf> {
    client_config_path(env, client, scope).map(|p| atomic::backup_path(&p))
}

/// Returns the first detected CLI binary path on `env.path` for `client`.
#[must_use]
pub fn client_cli_path(env: &Env, client: Client) -> Option<PathBuf> {
    client
        .programs()
        .iter()
        .find_map(|prog| env.find_program(prog))
}

/// Collects full config, backup, CLI, symlink, and permission details for `client` in `scope`.
#[must_use]
pub fn client_install_info(env: &Env, client: Client, scope: Scope) -> ClientPaths {
    let user_path = client.user_path(env);
    let project_path = client.project_path(env);
    let active_path = match scope {
        Scope::User => user_path.clone(),
        Scope::Project => project_path.clone(),
    };
    let backup_path = active_path.as_deref().map(atomic::backup_path);
    let cli_path = client_cli_path(env, client);
    let exists = active_path.as_deref().is_some_and(Path::exists);
    let is_symlink = active_path
        .as_deref()
        .and_then(check_is_symlink)
        .unwrap_or(false);
    let symlink_target = if is_symlink {
        active_path.as_deref().and_then(read_symlink_target)
    } else {
        None
    };
    let permissions_octal = active_path.as_deref().and_then(file_mode_octal);
    let format = match client.kind() {
        Kind::Json => "json",
        Kind::ClaudeCli => "claude-cli",
        Kind::Codex => "codex",
        Kind::Toml => "toml",
        Kind::TomlArray => "toml-array",
        Kind::Yaml => "yaml",
        Kind::GooseYaml => "goose-yaml",
    };

    let root_key = match client.kind() {
        Kind::Json | Kind::ClaudeCli => client.layout().map(|l| l.key),
        Kind::Codex | Kind::Toml | Kind::TomlArray | Kind::Yaml => Some("mcp_servers"),
        Kind::GooseYaml => Some("extensions"),
    };

    ClientPaths {
        id: client.id(),
        title: client.title(),
        category: client.category().as_str(),
        user_path,
        project_path,
        active_path,
        backup_path,
        cli_path,
        exists,
        is_symlink,
        symlink_target,
        permissions_octal,
        format,
        root_key,
        detected: client.detected(env),
        docs_url: client.docs(),
    }
}

/// Collects [`ClientPaths`] for every client in [`Client::ALL`] for `scope`.
#[must_use]
pub fn all_client_paths(env: &Env, scope: Scope) -> Vec<ClientPaths> {
    Client::ALL
        .into_iter()
        .map(|client| client_install_info(env, client, scope))
        .collect()
}

pub(crate) fn read_existing_at_path(client: Client, path: &Path) -> Result<Existing, InstallError> {
    if !path.exists() {
        return Ok(Existing::new());
    }
    match client.kind() {
        Kind::Json | Kind::ClaudeCli => {
            let Some(layout) = client.layout() else {
                return Ok(Existing::new());
            };
            Ok(existing_from_storage(jsonfile::read_existing(
                path, &layout,
            )?))
        }
        Kind::Codex | Kind::Toml => Ok(existing_from_storage(tomlfile::read_existing(path)?)),
        Kind::TomlArray => Ok(existing_from_storage(tomlfile::read_existing_array(path)?)),
        Kind::Yaml => Ok(existing_from_storage(yamlfile::read_existing(path)?)),
        Kind::GooseYaml => Ok(existing_from_storage(yamlfile::read_existing_with(
            path,
            yamlfile::YamlSchema::Goose,
        )?)),
    }
}

pub(crate) fn apply_stdio_at_path(
    client: Client,
    custom_path: &Path,
    entry: &Entry,
    policy: ConflictPolicy,
    mode: DryRunMode,
) -> Result<ClientReport, InstallError> {
    let mut report = ClientReport::new(client);
    report.location = custom_path.display().to_string();
    let storage_entry = entry.to_storage();
    let ops = [StorageOp::Upsert {
        entry: &storage_entry,
        policy,
    }];
    let applied = match client.kind() {
        Kind::Json | Kind::ClaudeCli => {
            let layout = client.layout().ok_or_else(|| {
                InstallError::ConfigRead(format!("{} has no JSON layout", client.title()))
            })?;
            jsonfile::apply(custom_path, &layout, &ops, mode)
        }
        Kind::Codex | Kind::Toml => tomlfile::apply(custom_path, &ops, mode),
        Kind::TomlArray => tomlfile::apply_array(custom_path, &ops, mode),
        Kind::Yaml => yamlfile::apply_with(custom_path, &ops, mode, yamlfile::YamlSchema::Hermes),
        Kind::GooseYaml => {
            yamlfile::apply_with(custom_path, &ops, mode, yamlfile::YamlSchema::Goose)
        }
    };
    match applied {
        Ok(res) => apply_storage_result(&mut report, res),
        Err(problem) => report.problem = Some(problem_from_storage(problem)),
    }
    Ok(report)
}

/// Installs `target` under `name` using `client`'s schema into an explicit custom file path.
///
/// Supports stdio targets for every client format and remote HTTP/SSE/WebSocket targets for
/// JSON-backed clients. Useful for VS Code named profiles, Raycast Finder-located configs,
/// portable configs, XDG overrides, or isolated CI fixtures. Preserves atomic replacement,
/// `.bak-mcp-install` backups, JSONC refusal, TOML/YAML comments, security checks, and Unix
/// `0o600` mode for newly created files.
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if `name`, URL, or headers fail validation, or if the
/// target cannot be written.
pub fn install_to_path(
    client: Client,
    name: &str,
    target: &ServerTarget,
    custom_path: &Path,
    options: InstallOptions,
) -> Result<ClientReport, InstallError> {
    check_safe_name(name)?;
    let insecure_warning = match target {
        ServerTarget::StreamableHttp { url, headers }
        | ServerTarget::Sse { url, headers }
        | ServerTarget::WebSocket { url, headers } => {
            check_endpoint_url(url)?;
            for (k, v) in headers {
                check_header(k, v)?;
            }
            is_insecure_remote_url(url).then(|| {
                format!(
                    "security warning: `{url}` uses cleartext transport for a non-loopback host; prefer https:// or wss://"
                )
            })
        }
        ServerTarget::Stdio { .. } | ServerTarget::Docker { .. } => None,
    };

    if options.method == InstallMethod::Snippet {
        let env = Env::rooted(custom_path.parent().unwrap_or(custom_path), Os::current());
        return install_target(&env, client, name, target, options);
    }

    match target {
        ServerTarget::Stdio { spec, .. } => {
            for key in spec.env.keys() {
                check_env_var_name(key)?;
            }
            let entry = Entry {
                name: name.to_owned(),
                spec: spec.clone(),
            };
            let policy = if options.force {
                ConflictPolicy::Overwrite
            } else {
                ConflictPolicy::Preserve
            };
            let mode = if options.dry_run {
                DryRunMode::DryRun
            } else {
                DryRunMode::Apply
            };
            apply_stdio_at_path(client, custom_path, &entry, policy, mode)
        }
        ServerTarget::StreamableHttp { .. }
        | ServerTarget::Sse { .. }
        | ServerTarget::WebSocket { .. } => {
            let mut report = ClientReport::new(client);
            report.location = custom_path.display().to_string();
            if client.kind() == Kind::Json
                && let Some(layout) = client.layout()
                && let Some(remote_val) = target.to_remote_json_for(client)
            {
                if options.dry_run {
                    report.preview.push(Preview::Snippet {
                        heading: format!("would write remote entry to {}", custom_path.display()),
                        text: target.render_snippet(client, name),
                    });
                    return Ok(report);
                }
                let policy = if options.force {
                    RemoteConflictPolicy::Replace
                } else {
                    RemoteConflictPolicy::Preserve
                };
                write_remote_json(
                    custom_path,
                    layout.key,
                    name,
                    remote_val,
                    policy,
                    &mut report,
                )?;
                if let Some(warning) = insecure_warning {
                    report.warnings.push(warning);
                }
                return Ok(report);
            }
            report.problem = Some(Problem::Refused {
                reason: format!(
                    "direct custom-path install for {:?} requires a JSON-backed client; use Snippet for {}",
                    target.protocol(),
                    client.title()
                ),
                by_hand: Some(target.render_snippet(client, name)),
            });
            Ok(report)
        }
        ServerTarget::Docker { .. } => {
            let mut report = ClientReport::new(client);
            report.location = custom_path.display().to_string();
            report.problem = Some(Problem::Refused {
                reason:
                    "Docker targets are written to the Docker MCP catalog; use install_target or Snippet"
                        .to_owned(),
                by_hand: Some(target.render_snippet(client, name)),
            });
            Ok(report)
        }
    }
}

/// One verification check performed after installing into a client config.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct VerificationCheck {
    /// Short check identifier (`config_exists`, `config_readable`, `entry_registered`, `binary_executable`, `secret_hygiene`, `file_permissions`).
    pub check: &'static str,
    /// Whether the check passed.
    pub passed: bool,
    /// Human-readable explanation or remediation hint.
    pub detail: String,
}

/// Post-install verification report confirming that a client config was written, parses cleanly,
/// contains every expected entry with no drift, resolves an executable command, and avoids
/// plaintext secrets or world-readable permissions.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct InstallVerification {
    /// Client ID (`antigravity`, `cursor`, `warp`, etc.).
    pub client_id: &'static str,
    /// Human-readable client name.
    pub title: &'static str,
    /// Resolved config path verified, if supported on this OS and scope.
    pub config_path: Option<PathBuf>,
    /// True only when every required check passed.
    pub verified: bool,
    /// Ordered checks evaluated during verification.
    pub checks: Vec<VerificationCheck>,
}

/// Verifies an installation for one `client` in `scope` by re-reading its config from disk,
/// validating every expected [`Entry`] matches without drift, verifying command binaries exist
/// (and are executable on Unix), checking secret hygiene, and inspecting Unix file permissions.
#[must_use]
pub fn verify_install(
    env: &Env,
    client: Client,
    scope: Scope,
    entries: &[Entry],
) -> InstallVerification {
    let config_path = client_config_path(env, client, scope);
    let mut checks = Vec::new();

    let Some(path) = config_path.as_deref() else {
        checks.push(VerificationCheck {
            check: "config_exists",
            passed: false,
            detail: format!(
                "{} has no config path for scope {scope:?} on {:?}",
                client.title(),
                env.os
            ),
        });
        return InstallVerification {
            client_id: client.id(),
            title: client.title(),
            config_path,
            verified: false,
            checks,
        };
    };

    let exists = path.exists();
    checks.push(VerificationCheck {
        check: "config_exists",
        passed: exists,
        detail: if exists {
            format!("config present at {}", path.display())
        } else {
            format!("expected config missing at {}", path.display())
        },
    });

    let job = Job {
        env,
        scope,
        dry_run: true,
    };
    let status = inspect_client(&job, client, entries);
    if let Some(err) = &status.error {
        checks.push(VerificationCheck {
            check: "config_readable",
            passed: false,
            detail: format!("config failed to parse after install: {err}"),
        });
    } else {
        checks.push(VerificationCheck {
            check: "config_readable",
            passed: true,
            detail: "config parsed cleanly".to_owned(),
        });
    }

    for entry in entries {
        let matched = status
            .entries
            .iter()
            .find(|e| e.name == entry.name)
            .map(|e| &e.state);
        let entry_ok = matches!(matched, Some(EntryState::Registered));
        checks.push(VerificationCheck {
            check: "entry_registered",
            passed: entry_ok,
            detail: match matched {
                Some(EntryState::Registered) => format!("entry `{}` matches on disk", entry.name),
                Some(EntryState::Drifted) => {
                    format!("entry `{}` drifted from expected LaunchSpec", entry.name)
                }
                Some(EntryState::NotRegistered) | None => {
                    format!("entry `{}` is missing from {}", entry.name, path.display())
                }
            },
        });

        let binary_ok = command_is_executable(env, &entry.spec.command);
        checks.push(VerificationCheck {
            check: "binary_executable",
            passed: binary_ok,
            detail: if binary_ok {
                format!(
                    "command `{}` resolves and is executable",
                    entry.spec.command
                )
            } else {
                format!(
                    "command `{}` does not exist or is not executable on PATH",
                    entry.spec.command
                )
            },
        });

        let invalid_env_keys: Vec<String> = entry
            .spec
            .env
            .keys()
            .filter_map(|k| check_env_var_name(k).err().map(|e| e.to_string()))
            .collect();
        checks.push(VerificationCheck {
            check: "env_var_names",
            passed: invalid_env_keys.is_empty(),
            detail: if invalid_env_keys.is_empty() {
                format!(
                    "entry `{}` has valid environment variable names",
                    entry.name
                )
            } else {
                invalid_env_keys.join("; ")
            },
        });

        let secret_hits = audit_env_secret_messages(&entry.spec.env);
        checks.push(VerificationCheck {
            check: "secret_hygiene",
            passed: secret_hits.is_empty(),
            detail: if secret_hits.is_empty() {
                format!("entry `{}` contains no plaintext secrets", entry.name)
            } else {
                secret_hits.join("; ")
            },
        });
    }

    #[cfg(unix)]
    if exists {
        let perms_ok = file_mode_bits(path).is_none_or(|mode| mode & 0o077 == 0);
        checks.push(VerificationCheck {
            check: "file_permissions",
            passed: perms_ok,
            detail: if perms_ok {
                "config permissions are owner-only (0600)".to_owned()
            } else {
                format!(
                    "config {} is group/world readable ({}); consider chmod 600",
                    path.display(),
                    file_mode_octal(path).unwrap_or_else(|| "unknown".to_owned())
                )
            },
        });
    }

    let verified = checks.iter().all(|c| c.passed);
    InstallVerification {
        client_id: client.id(),
        title: client.title(),
        config_path,
        verified,
        checks,
    }
}

/// Runs [`verify_install`] across every client in `clients`.
#[must_use]
pub fn verify_install_all(
    env: &Env,
    clients: &[Client],
    scope: Scope,
    entries: &[Entry],
) -> Vec<InstallVerification> {
    clients
        .iter()
        .map(|&client| verify_install(env, client, scope, entries))
        .collect()
}

/// Verifies an installation stored at an explicit custom file path `custom_path` using `client`'s
/// schema (for VS Code named profiles, Raycast Finder-located configs, or portable configs).
#[must_use]
pub fn verify_install_at_path(
    env: &Env,
    client: Client,
    custom_path: &Path,
    entries: &[Entry],
) -> InstallVerification {
    let exists = custom_path.exists();
    let mut checks = vec![VerificationCheck {
        check: "config_exists",
        passed: exists,
        detail: if exists {
            format!("config present at {}", custom_path.display())
        } else {
            format!("expected config missing at {}", custom_path.display())
        },
    }];

    let existing = match read_existing_at_path(client, custom_path) {
        Ok(map) => {
            checks.push(VerificationCheck {
                check: "config_readable",
                passed: true,
                detail: "config parsed cleanly".to_owned(),
            });
            Some(map)
        }
        Err(err) => {
            checks.push(VerificationCheck {
                check: "config_readable",
                passed: false,
                detail: format!("config failed to parse after install: {err}"),
            });
            None
        }
    };

    for entry in entries {
        let state = existing.as_ref().map(|map| match map.get(&entry.name) {
            None => EntryState::NotRegistered,
            Some(Some(spec)) if spec == &entry.spec => EntryState::Registered,
            Some(_) => EntryState::Drifted,
        });
        let entry_ok = matches!(state, Some(EntryState::Registered));
        checks.push(VerificationCheck {
            check: "entry_registered",
            passed: entry_ok,
            detail: match state {
                Some(EntryState::Registered) => format!("entry `{}` matches on disk", entry.name),
                Some(EntryState::Drifted) => {
                    format!("entry `{}` drifted from expected LaunchSpec", entry.name)
                }
                Some(EntryState::NotRegistered) | None => format!(
                    "entry `{}` is missing from {}",
                    entry.name,
                    custom_path.display()
                ),
            },
        });

        let binary_ok = command_is_executable(env, &entry.spec.command);
        checks.push(VerificationCheck {
            check: "binary_executable",
            passed: binary_ok,
            detail: if binary_ok {
                format!(
                    "command `{}` resolves and is executable",
                    entry.spec.command
                )
            } else {
                format!(
                    "command `{}` does not exist or is not executable on PATH",
                    entry.spec.command
                )
            },
        });

        let invalid_env_keys: Vec<String> = entry
            .spec
            .env
            .keys()
            .filter_map(|k| check_env_var_name(k).err().map(|e| e.to_string()))
            .collect();
        checks.push(VerificationCheck {
            check: "env_var_names",
            passed: invalid_env_keys.is_empty(),
            detail: if invalid_env_keys.is_empty() {
                format!(
                    "entry `{}` has valid environment variable names",
                    entry.name
                )
            } else {
                invalid_env_keys.join("; ")
            },
        });

        let secret_hits = audit_env_secret_messages(&entry.spec.env);
        checks.push(VerificationCheck {
            check: "secret_hygiene",
            passed: secret_hits.is_empty(),
            detail: if secret_hits.is_empty() {
                format!("entry `{}` contains no plaintext secrets", entry.name)
            } else {
                secret_hits.join("; ")
            },
        });
    }

    #[cfg(unix)]
    if exists {
        let perms_ok = file_mode_bits(custom_path).is_none_or(|mode| mode & 0o077 == 0);
        checks.push(VerificationCheck {
            check: "file_permissions",
            passed: perms_ok,
            detail: if perms_ok {
                "config permissions are owner-only (0600)".to_owned()
            } else {
                format!(
                    "config {} is group/world readable ({}); consider chmod 600",
                    custom_path.display(),
                    file_mode_octal(custom_path).unwrap_or_else(|| "unknown".to_owned())
                )
            },
        });
    }

    let verified = checks.iter().all(|c| c.passed);
    InstallVerification {
        client_id: client.id(),
        title: client.title(),
        config_path: Some(custom_path.to_path_buf()),
        verified,
        checks,
    }
}

fn command_is_executable(env: &Env, command: &str) -> bool {
    let candidate = Path::new(command);
    let resolved = if candidate.is_absolute() || command.contains('/') || command.contains('\\') {
        candidate.is_file().then(|| candidate.to_path_buf())
    } else {
        env.find_program(command).filter(|p| p.is_file())
    };
    let Some(path) = resolved else {
        return false;
    };
    #[cfg(unix)]
    {
        file_mode_bits(&path).is_some_and(|mode| mode & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

fn check_is_symlink(path: &Path) -> Option<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Some(meta.file_type().is_symlink()),
        Err(err) if err.kind() == ErrorKind::NotFound => None,
        Err(err) => {
            tracing::debug!(path = %path.display(), error = %err, "cannot read symlink metadata");
            None
        }
    }
}

fn read_symlink_target(path: &Path) -> Option<PathBuf> {
    match fs::read_link(path) {
        Ok(target) => Some(target),
        Err(err) if err.kind() == ErrorKind::NotFound => None,
        Err(err) => {
            tracing::debug!(path = %path.display(), error = %err, "cannot read symlink target");
            None
        }
    }
}

#[cfg(unix)]
fn file_mode_bits(path: &Path) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    match fs::metadata(path) {
        Ok(meta) => Some(meta.permissions().mode() & 0o777),
        Err(err) if err.kind() == ErrorKind::NotFound => None,
        Err(err) => {
            tracing::debug!(path = %path.display(), error = %err, "cannot read file permissions");
            None
        }
    }
}

#[cfg(unix)]
fn file_mode_octal(path: &Path) -> Option<String> {
    file_mode_bits(path).map(|mode| format!("{mode:04o}"))
}

#[cfg(not(unix))]
fn file_mode_octal(_path: &Path) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries_paths_and_installs_to_custom_file_path() {
        let dir = tempfile::tempdir().expect("tempdir");
        let env = Env::rooted(dir.path(), Os::Mac);
        let info = client_install_info(&env, Client::Antigravity, Scope::User);
        assert_eq!(info.id, "antigravity");
        assert_eq!(
            info.user_path,
            Some(env.home.join(".gemini/config/mcp_config.json"))
        );
        assert_eq!(
            info.project_path,
            Some(env.cwd.join(".agents/mcp_config.json"))
        );
        assert!(!info.exists);

        let custom = dir.path().join("profiles/portable/mcp.json");
        let target = ServerTarget::local_binary("/usr/local/bin/demo-mcp", ["mcp"]);
        let report = install_to_path(
            Client::Cursor,
            "demo",
            &target,
            &custom,
            InstallOptions::default(),
        )
        .expect("install_to_path");
        assert!(report.problem.is_none());
        assert!(custom.exists());
        assert!(custom.read_to_string_checked().contains("\"demo\""));
    }

    #[test]
    fn verifies_installed_entry_and_catches_missing_binary() {
        let dir = tempfile::tempdir().expect("tempdir");
        let bin = dir.path().join("demo-mcp");
        fs::write(&bin, "#!/bin/sh\n").expect("write bin");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).expect("chmod");
        }
        let env = Env::rooted(dir.path(), Os::Mac);
        let d = crate::dock("demo", ["mcp"])
            .command(bin.display().to_string())
            .with_env(env.clone());
        let reports = d.install_to([Client::Antigravity]).expect("install");
        assert!(reports[0].problem.is_none());

        let entries = d.build_entries().expect("entries");
        let ok = verify_install(&env, Client::Antigravity, Scope::User, &entries);
        assert!(ok.verified, "expected verified install: {:#?}", ok.checks);

        let missing_entries = [Entry {
            name: "demo".to_owned(),
            spec: crate::core::entry::LaunchSpec {
                command: "/nonexistent/demo-mcp".to_owned(),
                args: vec!["mcp".to_owned()],
                env: Default::default(),
            },
        }];
        let bad = verify_install(&env, Client::Antigravity, Scope::User, &missing_entries);
        assert!(!bad.verified);
    }

    trait ReadHelper {
        fn read_to_string_checked(&self) -> String;
    }

    impl ReadHelper for PathBuf {
        fn read_to_string_checked(&self) -> String {
            fs::read_to_string(self).expect("read custom config")
        }
    }
}
