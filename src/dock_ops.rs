//! Environment-variable mutation and custom-path verification methods for [`Dock`].

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::core::apply::InstallPlan;
use crate::core::client::Client;
use crate::core::client_set::ClientSet;
use crate::core::env_ops::{update_entry_env, update_entry_env_at_path};
use crate::core::error::InstallError;
use crate::core::paths::{
    ClientPaths, InstallVerification, client_config_path, client_install_info, install_to_path,
    verify_install_all, verify_install_at_path,
};
use crate::core::protocol::{InstallOptions, ServerKind, ServerTarget};
use crate::core::report::{ClientReport, DockSummary};
use crate::core::snippet::render_snippet;

use super::Dock;

impl Dock {
    /// Returns the resolved config file path for `client` in this builder's configured
    /// [`Scope`](crate::Scope).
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
        let target = if let Some(remote) = &self.remote_target {
            remote.clone()
        } else {
            let entries = self.build_entries()?;
            let Some(primary) = entries.first() else {
                return Err(InstallError::ConfigRead(
                    "no MCP entries configured on Dock builder".to_owned(),
                ));
            };
            ServerTarget::Stdio {
                kind: ServerKind::LocalBinary,
                spec: primary.spec.clone(),
            }
        };
        let options = InstallOptions {
            scope: self.scope,
            method: self.install_method,
            force: self.overwrite.is_overwrite(),
            dry_run: self.dry_run.is_dry_run(),
        };
        install_to_path(client, &self.name, &target, custom_path, options)
    }

    /// Re-reads and verifies registrations across the configured [`ClientSet`].
    ///
    /// # Errors
    /// Returns [`InstallError`] if host environment or executable resolution fails.
    pub fn verify(&self) -> Result<Vec<InstallVerification>, InstallError> {
        let env = self.resolve_env()?;
        let entries = self.build_entries()?;
        let clients = self.clients.resolve(&env);
        Ok(verify_install_all(&env, &clients, self.scope, &entries))
    }

    /// Re-reads and verifies registrations for `clients`.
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
        let clients = ClientSet::detected().resolve(&env);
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
        let reports = self.install_for_clients(&env, &list, self.dry_run)?;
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
        let clients = ClientSet::detected().resolve(&env);
        let reports = self.install_for_clients(&env, &clients, self.dry_run)?;
        let verifications = verify_install_all(&env, &clients, self.scope, &entries);
        Ok((reports, verifications))
    }

    /// Renders a ready-to-paste configuration snippet or CLI command for `client`.
    ///
    /// # Errors
    /// Returns [`InstallError`] if the running executable path cannot be resolved.
    pub fn snippet(&self, client: Client) -> Result<String, InstallError> {
        if let Some(target) = &self.remote_target {
            return Ok(target.render_snippet(client, &self.name));
        }
        let entries = self.build_entries()?;
        Ok(render_snippet(client, &entries))
    }
    /// Adds or merges this builder's configured environment variables into already-installed
    /// entries for this server across the selected [`ClientSet`] and
    /// [`Scope`](crate::Scope), preserving each client's existing `command`, `args`, and
    /// untouched environment variables.
    ///
    /// Honors [`Self::overwrite`] (`Preserve` only adds missing keys; `Overwrite` also updates
    /// existing keys) and [`Self::dry_run`].
    ///
    /// # Errors
    /// Returns [`InstallError`] if host environment inspection, env validation, or config reading fails.
    pub fn add_env_to_installed(&self) -> Result<DockSummary, InstallError> {
        let env = self.resolve_env()?;
        let clients = self.clients.resolve(&env);
        if !self.dry_run.is_dry_run() {
            self.apply_backup_policy(&env, &clients)?;
        }
        let plan = InstallPlan {
            env: &env,
            scope: self.scope,
            dry_run: self.dry_run.is_dry_run(),
        };
        let mut reports = Vec::with_capacity(clients.len());
        for &client in &clients {
            reports.push(update_entry_env(
                &plan,
                client,
                &self.name,
                &self.env_vars,
                &[],
                self.overwrite,
            )?);
        }
        Ok(DockSummary::new(self.report_mode(), reports))
    }

    /// Removes the named environment variable keys from already-installed entries for this server
    /// across the selected [`ClientSet`] and [`Scope`](crate::Scope),
    /// preserving `command`, `args`, and other environment variables.
    ///
    /// # Errors
    /// Returns [`InstallError`] if host environment inspection, env validation, or config reading fails.
    pub fn remove_env_from_installed<I, S>(&self, keys: I) -> Result<DockSummary, InstallError>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let remove: Vec<String> = keys.into_iter().map(Into::into).collect();
        let empty = BTreeMap::new();
        let env = self.resolve_env()?;
        let clients = self.clients.resolve(&env);
        if !self.dry_run.is_dry_run() {
            self.apply_backup_policy(&env, &clients)?;
        }
        let plan = InstallPlan {
            env: &env,
            scope: self.scope,
            dry_run: self.dry_run.is_dry_run(),
        };
        let mut reports = Vec::with_capacity(clients.len());
        for &client in &clients {
            reports.push(update_entry_env(
                &plan,
                client,
                &self.name,
                &empty,
                &remove,
                self.overwrite,
            )?);
        }
        Ok(DockSummary::new(self.report_mode(), reports))
    }

    /// Adds or merges this builder's configured environment variables into an already-installed
    /// entry at an explicit custom file path `custom_path` using `client`'s schema.
    ///
    /// # Errors
    /// Returns [`InstallError`] if env validation or config reading fails.
    pub fn add_env_to_path(
        &self,
        client: Client,
        custom_path: &Path,
    ) -> Result<ClientReport, InstallError> {
        update_entry_env_at_path(
            client,
            custom_path,
            &self.name,
            &self.env_vars,
            &[],
            self.overwrite,
            self.dry_run,
        )
    }

    /// Removes the named environment variable keys from an already-installed entry at an explicit
    /// custom file path `custom_path` using `client`'s schema.
    ///
    /// # Errors
    /// Returns [`InstallError`] if env validation or config reading fails.
    pub fn remove_env_from_path<I, S>(
        &self,
        client: Client,
        custom_path: &Path,
        keys: I,
    ) -> Result<ClientReport, InstallError>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let remove: Vec<String> = keys.into_iter().map(Into::into).collect();
        let empty = BTreeMap::new();
        update_entry_env_at_path(
            client,
            custom_path,
            &self.name,
            &empty,
            &remove,
            self.overwrite,
            self.dry_run,
        )
    }

    /// Re-reads and verifies registrations stored at an explicit custom file path `custom_path`.
    ///
    /// # Errors
    /// Returns [`InstallError`] if host environment or executable resolution fails.
    pub fn verify_at_path(
        &self,
        client: Client,
        custom_path: &Path,
    ) -> Result<InstallVerification, InstallError> {
        let env = self.resolve_env()?;
        let entries = self.build_entries()?;
        Ok(verify_install_at_path(&env, client, custom_path, &entries))
    }
}
