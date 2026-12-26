//! Cross-platform secret references and OS keychain storage helpers.
//!
//! Keeps raw API keys and tokens out of `mcp.json`, `config.toml`, and `config.yaml`:
//! - [`SecretRef::EnvVar`]: emit `${NAME}` placeholders resolved from the environment.
//! - [`SecretRef::Keychain`]: store/read credentials via macOS Keychain (`security`), Linux
//!   FreeDesktop Secret Service (`secret-tool`), or Windows Credential Manager guidance.
//! - [`SecretRef::File`]: read a secret from an owner-only file (warns on Unix modes wider than
//!   `0o600`).
//! - [`SecretRef::Command`]: resolve a secret from a vault CLI such as `op`, `pass`, or `bw`.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

use super::security::{looks_like_secret_value, validate_env_var_name, validate_safe_name};
use crate::core::error::InstallError;

/// Source describing where an MCP server credential should be loaded from instead of writing a
/// plaintext secret into a client configuration file.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SecretRef {
    /// Read from an environment variable (`${VAR}`).
    EnvVar {
        /// Variable name (`[A-Za-z_][A-Za-z0-9_]*`).
        name: String,
    },
    /// Read from the operating system keychain (`security` on macOS, `secret-tool` on Linux).
    Keychain {
        /// Keychain service identifier (e.g. `mcp-dock.my-server`).
        service: String,
        /// Keychain account / key name (e.g. `API_KEY`).
        account: String,
    },
    /// Read trimmed text from an owner-only file (`0o600` recommended on Unix).
    File {
        /// Path to the secret file.
        path: PathBuf,
    },
    /// Run a local secret-manager CLI (without a shell) and read stdout trimmed.
    Command {
        /// Executable name or path (e.g. `op`, `pass`, `bw`).
        program: String,
        /// Arguments passed directly without a shell interpreter.
        args: Vec<String>,
    },
}

impl SecretRef {
    /// Validates the secret reference (rejecting raw tokens passed as env var names or unsafe
    /// keychain service/account names).
    ///
    /// # Errors
    /// Returns [`InstallError::ConfigRead`] if the reference is invalid.
    pub fn validate(&self) -> Result<(), InstallError> {
        match self {
            Self::EnvVar { name } => validate_env_var_name(name),
            Self::Keychain { service, account } => {
                validate_safe_name(&service.replace('.', "-"))?;
                validate_safe_name(&account.replace(['.', '@'], "-"))
            }
            Self::File { path } => {
                if path.as_os_str().is_empty() {
                    Err(InstallError::ConfigRead(
                        "secret file path cannot be empty".to_owned(),
                    ))
                } else {
                    Ok(())
                }
            }
            Self::Command { program, .. } => {
                if program.trim().is_empty() {
                    Err(InstallError::ConfigRead(
                        "secret command program cannot be empty".to_owned(),
                    ))
                } else {
                    Ok(())
                }
            }
        }
    }

    /// Returns the safe config placeholder to embed in `env` or `headers` (never a raw secret).
    #[must_use]
    pub fn config_placeholder(&self, fallback_env_var: &str) -> String {
        match self {
            Self::EnvVar { name } => format!("${{{name}}}"),
            Self::Keychain { .. } | Self::File { .. } | Self::Command { .. } => {
                format!("${{{fallback_env_var}}}")
            }
        }
    }

    /// Builds a `KEY -> ${KEY}` env map without writing any plaintext credential.
    ///
    /// # Errors
    /// Returns [`InstallError::ConfigRead`] if `env_var` is invalid or `self` fails validation.
    pub fn env_entry(&self, env_var: &str) -> Result<(String, String), InstallError> {
        validate_env_var_name(env_var)?;
        self.validate()?;
        Ok((env_var.to_owned(), self.config_placeholder(env_var)))
    }
}

/// Checks an `env` map for hardcoded secrets and returns remediation hints pointing at
/// [`SecretRef::EnvVar`] or [`SecretRef::Keychain`].
#[must_use]
pub fn audit_env_secrets(env: &BTreeMap<String, String>) -> Vec<String> {
    let mut findings = Vec::new();
    for (k, v) in env {
        if looks_like_secret_value(k, v) {
            findings.push(format!(
                "key `{k}` holds a plaintext secret (<REDACTED>); move it to OS keychain or reference `${{{k}}}`"
            ));
        }
    }
    findings
}

/// Stores `secret_value` in the OS keychain (`security` on macOS, `secret-tool` on Linux).
///
/// On Linux, passes the secret on stdin so it never appears in process arguments (`ps`). On
/// Windows, returns a clear error guiding callers to Windows Credential Manager / `EnvVar`.
///
/// # Errors
/// Returns [`InstallError`] if validation fails, the OS keychain CLI is missing, or storing fails.
pub fn store_keychain_secret(
    service: &str,
    account: &str,
    secret_value: &str,
) -> Result<(), InstallError> {
    SecretRef::Keychain {
        service: service.to_owned(),
        account: account.to_owned(),
    }
    .validate()?;
    if secret_value.is_empty() {
        return Err(InstallError::ConfigRead(
            "secret value cannot be empty".to_owned(),
        ));
    }
    #[cfg(target_os = "macos")]
    {
        let output = Command::new("security")
            .args([
                "add-generic-password",
                "-U",
                "-s",
                service,
                "-a",
                account,
                "-w",
                secret_value,
            ])
            .stdin(Stdio::null())
            .output()
            .map_err(|source| InstallError::CommandSpawn {
                command: "security add-generic-password".to_owned(),
                source,
            })?;
        if !output.status.success() {
            return Err(InstallError::CommandFailed {
                command: "security add-generic-password".to_owned(),
                status: output.status,
                detail: "macOS Keychain refused storing the entry".to_owned(),
            });
        }
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        let mut child = Command::new("secret-tool")
            .args([
                "store", "--label", service, "service", service, "account", account,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|source| InstallError::CommandSpawn {
                command: "secret-tool store".to_owned(),
                source,
            })?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(secret_value.as_bytes())
                .map_err(|source| InstallError::Io {
                    path: None,
                    context: "cannot pipe secret to secret-tool".to_owned(),
                    source,
                })?;
        }
        let output = child
            .wait_with_output()
            .map_err(|source| InstallError::CommandSpawn {
                command: "secret-tool store".to_owned(),
                source,
            })?;
        if !output.status.success() {
            return Err(InstallError::CommandFailed {
                command: "secret-tool store".to_owned(),
                status: output.status,
                detail: "secret-tool failed to store entry".to_owned(),
            });
        }
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = (service, account, secret_value);
        Err(InstallError::ConfigRead(
            "OS keychain CLI storage is implemented for macOS (security) and Linux (secret-tool); on Windows store credentials in Credential Manager or pass a ${ENV_VAR} placeholder".to_owned(),
        ))
    }
}

/// Resolves a [`SecretRef`] at runtime without writing the secret value into any config file.
///
/// # Errors
/// Returns [`InstallError`] if validation fails, the env var/file/keychain entry is missing, or
/// the configured secret command fails.
pub fn resolve_secret(secret_ref: &SecretRef) -> Result<String, InstallError> {
    secret_ref.validate()?;
    match secret_ref {
        SecretRef::EnvVar { name } => std::env::var(name).map_err(|source| InstallError::EnvVar {
            name: name.clone(),
            source,
        }),
        SecretRef::File { path } => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if let Ok(meta) = fs::metadata(path)
                    && meta.permissions().mode() & 0o077 != 0
                {
                    tracing::warn!(
                        path = %path.display(),
                        mode = format!("{:04o}", meta.permissions().mode() & 0o777),
                        "secret file is accessible by group/others; run chmod 600"
                    );
                }
            }
            let raw = fs::read_to_string(path).map_err(|source| InstallError::Io {
                path: Some(path.clone()),
                context: "cannot read secret file".to_owned(),
                source,
            })?;
            Ok(raw.trim().to_owned())
        }
        SecretRef::Command { program, args } => {
            let output = Command::new(program)
                .args(args)
                .output()
                .map_err(|source| InstallError::CommandSpawn {
                    command: program.clone(),
                    source,
                })?;
            if !output.status.success() {
                return Err(InstallError::CommandFailed {
                    command: program.clone(),
                    status: output.status,
                    detail: "secret helper command exited non-zero".to_owned(),
                });
            }
            String::from_utf8(output.stdout)
                .map(|s| s.trim().to_owned())
                .map_err(|source| InstallError::Io {
                    path: None,
                    context: "secret command emitted non-UTF-8 output".to_owned(),
                    source: std::io::Error::new(std::io::ErrorKind::InvalidData, source),
                })
        }
        SecretRef::Keychain { service, account } => read_keychain_secret(service, account),
    }
}

fn read_keychain_secret(service: &str, account: &str) -> Result<String, InstallError> {
    #[cfg(target_os = "macos")]
    let (prog, args) = (
        "security",
        vec!["find-generic-password", "-s", service, "-a", account, "-w"],
    );
    #[cfg(target_os = "linux")]
    let (prog, args) = (
        "secret-tool",
        vec!["lookup", "service", service, "account", account],
    );
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        let output = Command::new(prog).args(&args).output().map_err(|source| {
            InstallError::CommandSpawn {
                command: prog.to_owned(),
                source,
            }
        })?;
        if !output.status.success() {
            return Err(InstallError::CommandFailed {
                command: prog.to_owned(),
                status: output.status,
                detail: format!("keychain entry `{service}/{account}` not found"),
            });
        }
        String::from_utf8(output.stdout)
            .map(|s| s.trim().to_owned())
            .map_err(|source| InstallError::Io {
                path: None,
                context: "keychain returned non-UTF-8 output".to_owned(),
                source: std::io::Error::new(std::io::ErrorKind::InvalidData, source),
            })
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = (service, account);
        Err(InstallError::ConfigRead(
            "OS keychain lookup is implemented for macOS and Linux; use SecretRef::EnvVar or SecretRef::File on Windows".to_owned(),
        ))
    }
}

/// Writes a secret to an owner-only file (`0o600` on Unix) via atomic replacement.
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if `secret_value` is empty or writing fails.
pub fn write_secret_file(path: &std::path::Path, secret_value: &str) -> Result<(), InstallError> {
    if secret_value.is_empty() {
        return Err(InstallError::ConfigRead(
            "secret value cannot be empty".to_owned(),
        ));
    }
    let parent = path.parent().unwrap_or_else(|| ".".as_ref());
    let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|source| InstallError::Io {
        path: Some(path.to_path_buf()),
        context: "cannot create temp secret file".to_owned(),
        source,
    })?;
    tmp.write_all(secret_value.as_bytes())
        .map_err(|source| InstallError::Io {
            path: Some(path.to_path_buf()),
            context: "cannot write secret file".to_owned(),
            source,
        })?;
    tmp.as_file()
        .sync_all()
        .map_err(|source| InstallError::Io {
            path: Some(path.to_path_buf()),
            context: "cannot fsync secret file".to_owned(),
            source,
        })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o600)).map_err(|source| {
            InstallError::Io {
                path: Some(path.to_path_buf()),
                context: "cannot chmod 0600 secret file".to_owned(),
                source,
            }
        })?;
    }
    tmp.persist(path).map_err(|err| InstallError::Io {
        path: Some(path.to_path_buf()),
        context: "cannot persist secret file".to_owned(),
        source: err.error,
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_secret_refs_and_writes_owner_only_secret_file() {
        let env_ref = SecretRef::EnvVar {
            name: "MY_API_TOKEN".to_owned(),
        };
        assert_eq!(
            env_ref.env_entry("MY_API_TOKEN").expect("entry"),
            ("MY_API_TOKEN".to_owned(), "${MY_API_TOKEN}".to_owned())
        );

        let bad_ref = SecretRef::EnvVar {
            name: "sk-plaintext123456".to_owned(),
        };
        assert!(bad_ref.validate().is_err());

        let dir = tempfile::tempdir().expect("tempdir");
        let secret_path = dir.path().join("api.token");
        write_secret_file(&secret_path, "super-secret-value\n").expect("write secret");
        let loaded = resolve_secret(&SecretRef::File {
            path: secret_path.clone(),
        })
        .expect("resolve secret");
        assert_eq!(loaded, "super-secret-value");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&secret_path)
                .expect("meta")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        let env_map = BTreeMap::from([("API_KEY".to_owned(), "sk-plaintext1234567890".to_owned())]);
        let hits = audit_env_secrets(&env_map);
        assert_eq!(hits.len(), 1);
        assert!(!hits[0].contains("sk-plaintext1234567890"));
        assert!(hits[0].contains("<REDACTED>"));
    }
}
