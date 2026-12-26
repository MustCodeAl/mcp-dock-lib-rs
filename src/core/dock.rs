//! High-level, few-line builder for docking or undocking an MCP server into detected clients.
//!
//! ```no_run
//! // Registers the currently running binary as `my-tool` across every detected client:
//! let reports = mcp_dock_lib_rs::dock("my-tool", ["mcp"]).install_detected()?;
//! # Ok::<(), mcp_dock_lib_rs::InstallError>(())
//! ```

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::apply::{Job, Scope, Task, perform};
use crate::client::Client;
use crate::entry::{Entry, LaunchSpec, OverwriteMode};
use crate::env::{Env, registration_binary};
use crate::error::InstallError;
use crate::paths::{
    ClientPaths, InstallVerification, client_config_path, client_install_info, install_to_path,
    verify_install_all,
};
use crate::protocol::{InstallOptions, ServerKind, ServerTarget};
use crate::report::ClientReport;
use crate::secrets::SecretRef;
use crate::snippet::render_snippet;
use crate::status::{ClientStatus, inspect_all};

/// Ergonomic builder for registering, inspecting, previewing, or removing an MCP server
/// without manually assembling [`Env`], [`Job`], [`Task`], or [`LaunchSpec`].
#[derive(Clone, Debug)]
pub struct Dock {
    name: String,
    command: Option<String>,
    args: Vec<String>,
    env_vars: BTreeMap<String, String>,
    extra_entries: Vec<Entry>,
    scope: Scope,
    force: bool,
    dry_run: bool,
    env_override: Option<Env>,
}

/// Lists every supported MCP client currently detected on the user's machine.
///
/// # Errors
/// Returns [`InstallError`] if the host environment cannot be inspected.
pub fn detected_clients() -> Result<Vec<Client>, InstallError> {
    let env = Env::detect()?;
    Ok(Client::ALL
        .into_iter()
        .filter(|c| c.detected(&env))
        .collect())
}

/// Runs [`crate::doctor::audit_all_clients`] against every supported client on the current host.
///
/// # Errors
/// Returns [`InstallError`] if the host environment cannot be inspected.
pub fn audit_detected() -> Result<crate::doctor::AuditReport, InstallError> {
    let env = Env::detect()?;
    Ok(crate::doctor::audit_all_clients(&env, &Client::ALL))
}

/// Starts a [`Dock`] targeting the currently running executable (preserving Homebrew symlinks)
/// under `name` with `args`.
#[must_use]
pub fn dock<I, S>(name: impl Into<String>, args: I) -> Dock
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    Dock::new(name).args(args)
}

impl Dock {
    /// Creates a new builder registering an entry named `name` pointing to the current binary.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: sanitize_name(&name.into()),
            command: None,
            args: Vec::new(),
            env_vars: BTreeMap::new(),
            extra_entries: Vec::new(),
            scope: Scope::User,
            force: false,
            dry_run: false,
            env_override: None,
        }
    }

    /// Overrides the executable command path (defaults to [`registration_binary`]).
    #[must_use]
    pub fn command(mut self, command: impl Into<String>) -> Self {
        self.command = Some(command.into());
        self
    }

    /// Sets the arguments passed when a client spawns this MCP server.
    #[must_use]
    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.args = args.into_iter().map(Into::into).collect();
        self
    }

    /// Adds one argument to the existing argument list.
    #[must_use]
    pub fn arg(mut self, arg: impl Into<String>) -> Self {
        self.args.push(arg.into());
        self
    }

    /// Adds multiple environment variables passed to the server process.
    #[must_use]
    pub fn envs<I, K, V>(mut self, vars: I) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
        K: Into<String>,
        V: Into<String>,
    {
        for (k, v) in vars {
            self.env_vars.insert(k.into(), v.into());
        }
        self
    }

    /// Removes a previously configured environment variable from this builder.
    #[must_use]
    pub fn unset_env(mut self, key: &str) -> Self {
        self.env_vars.remove(key);
        self
    }

    /// Adds one environment variable passed to the server process.
    #[must_use]
    pub fn env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env_vars.insert(key.into(), value.into());
        self
    }

    /// Registers a secret environment variable placeholder (`${VAR}`) validated from `secret`,
    /// keeping plaintext credentials out of client config files.
    ///
    /// # Errors
    /// Returns [`InstallError::ConfigRead`] if `key` or `secret` fails validation.
    pub fn secret_env(
        mut self,
        key: impl AsRef<str>,
        secret: &SecretRef,
    ) -> Result<Self, InstallError> {
        let (k, placeholder) = secret.env_entry(key.as_ref())?;
        self.env_vars.insert(k, placeholder);
        Ok(self)
    }

    /// Adds an extra entry to register alongside the primary server (e.g. a companion server).
    #[must_use]
    pub fn with_entry(mut self, entry: Entry) -> Self {
        self.extra_entries.push(entry);
        self
    }

    /// Selects [`Scope::User`] (default) or [`Scope::Project`].
    #[must_use]
    pub const fn scope(mut self, scope: Scope) -> Self {
        self.scope = scope;
        self
    }

    /// Controls whether an existing conflicting entry of the same name is overwritten.
    #[must_use]
    pub const fn force(mut self, mode: OverwriteMode) -> Self {
        self.force = mode.is_overwrite();
        self
    }

    /// Enables preview-only dry-run mode (no files written or client CLIs executed).
    #[must_use]
    pub const fn dry_run(mut self) -> Self {
        self.dry_run = true;
        self
    }

    /// Uses a custom [`Env`] (for hermetic temp-folder testing).
    #[must_use]
    pub fn with_env(mut self, env: Env) -> Self {
        self.env_override = Some(env);
        self
    }

    /// Resolves this builder into concrete [`Entry`] definitions.
    ///
    /// # Errors
    /// Returns [`InstallError`] if the running executable path cannot be resolved.
    pub fn build_entries(&self) -> Result<Vec<Entry>, InstallError> {
        let command = match &self.command {
            Some(cmd) => cmd.clone(),
            None => registration_binary()?.to_string_lossy().into_owned(),
        };
        let mut entries = Vec::with_capacity(1 + self.extra_entries.len());
        entries.push(Entry {
            name: self.name.clone(),
            spec: LaunchSpec {
                command,
                args: self.args.clone(),
                env: self.env_vars.clone(),
            },
        });
        entries.extend(self.extra_entries.iter().cloned());
        Ok(entries)
    }

    fn resolve_env(&self) -> Result<Env, InstallError> {
        match &self.env_override {
            Some(env) => Ok(env.clone()),
            None => Env::detect(),
        }
    }

    /// Installs this server into every MCP client currently detected on the user's machine.
    ///
    /// # Errors
    /// Returns [`InstallError`] if host environment or executable resolution fails.
    pub fn install_detected(&self) -> Result<Vec<ClientReport>, InstallError> {
        let env = self.resolve_env()?;
        let clients: Vec<Client> = Client::ALL
            .into_iter()
            .filter(|c| c.detected(&env))
            .collect();
        self.install_into(&env, &clients)
    }

    /// Installs this server into the specified `clients`.
    ///
    /// # Errors
    /// Returns [`InstallError`] if host environment or executable resolution fails.
    pub fn install_to<I>(&self, clients: I) -> Result<Vec<ClientReport>, InstallError>
    where
        I: IntoIterator<Item = Client>,
    {
        let env = self.resolve_env()?;
        let list: Vec<Client> = clients.into_iter().collect();
        self.install_into(&env, &list)
    }

    fn install_into(
        &self,
        env: &Env,
        clients: &[Client],
    ) -> Result<Vec<ClientReport>, InstallError> {
        let entries = self.build_entries()?;
        let job = Job {
            env,
            scope: self.scope,
            dry_run: self.dry_run,
        };
        let task = Task::Install {
            entries: &entries,
            force: self.force,
        };
        Ok(clients.iter().map(|&c| perform(&job, c, &task)).collect())
    }

    /// Removes this server's entries from every MCP client detected on the user's machine.
    ///
    /// # Errors
    /// Returns [`InstallError`] if host environment resolution fails.
    pub fn uninstall_detected(&self) -> Result<Vec<ClientReport>, InstallError> {
        let env = self.resolve_env()?;
        let clients: Vec<Client> = Client::ALL
            .into_iter()
            .filter(|c| c.detected(&env))
            .collect();
        self.uninstall_from(&env, &clients)
    }

    /// Removes this server's entries from the specified `clients`.
    ///
    /// # Errors
    /// Returns [`InstallError`] if host environment resolution fails.
    pub fn uninstall_to<I>(&self, clients: I) -> Result<Vec<ClientReport>, InstallError>
    where
        I: IntoIterator<Item = Client>,
    {
        let env = self.resolve_env()?;
        let list: Vec<Client> = clients.into_iter().collect();
        self.uninstall_from(&env, &list)
    }

    fn uninstall_from(
        &self,
        env: &Env,
        clients: &[Client],
    ) -> Result<Vec<ClientReport>, InstallError> {
        let mut names = Vec::with_capacity(1 + self.extra_entries.len());
        names.push(self.name.clone());
        names.extend(self.extra_entries.iter().map(|e| e.name.clone()));
        let job = Job {
            env,
            scope: self.scope,
            dry_run: self.dry_run,
        };
        let task = Task::Uninstall { names: &names };
        Ok(clients.iter().map(|&c| perform(&job, c, &task)).collect())
    }

    /// Inspects registration status across every supported MCP client without writing anything.
    ///
    /// # Errors
    /// Returns [`InstallError`] if host environment or executable resolution fails.
    pub fn status_all(&self) -> Result<Vec<ClientStatus>, InstallError> {
        let env = self.resolve_env()?;
        let entries = self.build_entries()?;
        let job = Job {
            env: &env,
            scope: self.scope,
            dry_run: true,
        };
        Ok(inspect_all(&job, &Client::ALL, &entries))
    }

    /// Returns the resolved config file path for `client` in this builder's configured [`Scope`].
    ///
    /// # Errors
    /// Returns [`InstallError`] if the host environment cannot be inspected.
    pub fn config_path(&self, client: Client) -> Result<Option<PathBuf>, InstallError> {
        let env = self.resolve_env()?;
        Ok(client_config_path(&env, client, self.scope))
    }

    /// Collects full path, backup, CLI, symlink, and permission details for `client`.
    ///
    /// # Errors
    /// Returns [`InstallError`] if the host environment cannot be inspected.
    pub fn install_info(&self, client: Client) -> Result<ClientPaths, InstallError> {
        let env = self.resolve_env()?;
        Ok(client_install_info(&env, client, self.scope))
    }

    /// Installs this builder's primary server into an explicit custom file path using `client`'s
    /// schema (for VS Code named profiles, Raycast Finder-located configs, or portable configs).
    ///
    /// # Errors
    /// Returns [`InstallError`] if executable resolution or validation fails.
    pub fn install_to_path(
        &self,
        client: Client,
        custom_path: &Path,
    ) -> Result<ClientReport, InstallError> {
        let entries = self.build_entries()?;
        let Some(primary) = entries.first() else {
            return Err(InstallError::ConfigRead(
                "no MCP entries configured on Dock builder".to_owned(),
            ));
        };
        let target = ServerTarget::Stdio {
            kind: ServerKind::LocalBinary,
            spec: primary.spec.clone(),
        };
        let options = InstallOptions {
            scope: self.scope,
            force: self.force,
            dry_run: self.dry_run,
            ..InstallOptions::default()
        };
        install_to_path(client, &primary.name, &target, custom_path, options)
    }

    /// Re-reads and verifies registrations for `clients` (config exists, parses cleanly, matches
    /// expected entries without drift, executable resolves, no plaintext secrets, owner-only perms).
    ///
    /// # Errors
    /// Returns [`InstallError`] if host environment or executable resolution fails.
    pub fn verify_to<I>(&self, clients: I) -> Result<Vec<InstallVerification>, InstallError>
    where
        I: IntoIterator<Item = Client>,
    {
        let env = self.resolve_env()?;
        let entries = self.build_entries()?;
        let list: Vec<Client> = clients.into_iter().collect();
        Ok(verify_install_all(&env, &list, self.scope, &entries))
    }

    /// Re-reads and verifies registrations for every detected client on this machine.
    ///
    /// # Errors
    /// Returns [`InstallError`] if host environment or executable resolution fails.
    pub fn verify_detected(&self) -> Result<Vec<InstallVerification>, InstallError> {
        let env = self.resolve_env()?;
        let entries = self.build_entries()?;
        let clients: Vec<Client> = Client::ALL
            .into_iter()
            .filter(|c| c.detected(&env))
            .collect();
        Ok(verify_install_all(&env, &clients, self.scope, &entries))
    }

    /// Installs into `clients` and immediately runs [`Self::verify_to`] on the same target list.
    ///
    /// # Errors
    /// Returns [`InstallError`] if host environment or executable resolution fails.
    pub fn install_and_verify_to<I>(
        &self,
        clients: I,
    ) -> Result<(Vec<ClientReport>, Vec<InstallVerification>), InstallError>
    where
        I: IntoIterator<Item = Client>,
    {
        let env = self.resolve_env()?;
        let entries = self.build_entries()?;
        let list: Vec<Client> = clients.into_iter().collect();
        let reports = self.install_into(&env, &list)?;
        let verifications = verify_install_all(&env, &list, self.scope, &entries);
        Ok((reports, verifications))
    }

    /// Installs into every detected client and immediately runs post-install verification on each.
    ///
    /// # Errors
    /// Returns [`InstallError`] if host environment or executable resolution fails.
    pub fn install_and_verify_detected(
        &self,
    ) -> Result<(Vec<ClientReport>, Vec<InstallVerification>), InstallError> {
        let env = self.resolve_env()?;
        let entries = self.build_entries()?;
        let clients: Vec<Client> = Client::ALL
            .into_iter()
            .filter(|c| c.detected(&env))
            .collect();
        let reports = self.install_into(&env, &clients)?;
        let verifications = verify_install_all(&env, &clients, self.scope, &entries);
        Ok((reports, verifications))
    }

    /// Renders a ready-to-paste configuration snippet or CLI command for `client`.
    ///
    /// # Errors
    /// Returns [`InstallError`] if the running executable path cannot be resolved.
    pub fn snippet(&self, client: Client) -> Result<String, InstallError> {
        let entries = self.build_entries()?;
        Ok(render_snippet(client, &entries))
    }
}

pub(crate) fn sanitize_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('-');
    if trimmed.is_empty() {
        "mcp-server".to_owned()
    } else {
        trimmed.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::env::Os;
    use crate::report::Status;

    #[test]
    fn one_line_dock_installs_checks_and_uninstalls_cursor_hermetically() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let env = Env::rooted(dir.path(), Os::Mac);
        let d = dock("demo-tool", ["mcp"])
            .command("/opt/bin/demo")
            .env("DEMO_FLAG", "1")
            .with_env(env);

        let installed = d
            .install_to([Client::Cursor])
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(installed.len(), 1);
        assert_eq!(installed[0].entries[0].status, Status::Added);

        let statuses = d.status_all().unwrap_or_else(|e| panic!("{e}"));
        let cursor = statuses
            .iter()
            .find(|s| s.id == "cursor")
            .unwrap_or_else(|| panic!("cursor missing"));
        assert_eq!(
            cursor.entries[0].state,
            crate::status::EntryState::Registered
        );

        let removed = d
            .uninstall_to([Client::Cursor])
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(removed[0].entries[0].status, Status::Removed);
    }
}
