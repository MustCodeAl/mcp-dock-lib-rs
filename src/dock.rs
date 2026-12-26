//! Layer 4: high-level ergonomic [`Dock`] builder orchestrating installation, verification,
//! previewing, syncing, diagnostics, and repairs across all 46 supported MCP clients.
//!
//! ```no_run
//! use mcp_dock_lib_rs::prelude::*;
//!
//! // Registers the currently running binary as `my-tool` across every detected client:
//! let summary = dock("my-tool", ["mcp"]).install()?;
//! assert!(summary.is_ok());
//! # Ok::<(), InstallError>(())
//! ```

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::core::apply::{DockAction, InstallPlan, Scope, execute};
use crate::core::client::{Client, ClientCategory};
use crate::core::client_set::ClientSet;
use crate::core::dockable::{Dockable, sanitize_server_name};
use crate::core::entry::{OverwriteMode, ServerEntry, StdioSpec};
use crate::core::env::{Env, registration_binary};
use crate::core::error::InstallError;
use crate::core::paths::{
    ClientPaths, InstallVerification, client_config_path, client_install_info, install_to_path,
    verify_install_all,
};
use crate::core::protocol::{
    InstallMethod, InstallOptions, ServerKind, ServerTarget, install_target,
};
use crate::core::report::{ClientReport, DockSummary, ReportMode};
use crate::core::snippet::render_snippet;
use crate::core::status::{ClientStatus, inspect_all};
use crate::ecosystem::sync::{SyncReport, sync_clients};
use crate::health::backup::{BackupPolicy, backup_config};
use crate::health::doctor::{DoctorReport, RepairMode, diagnose, doctor_fix};
use crate::health::secrets::SecretRef;
use crate::storage::atomic::DryRunMode;

/// Lists every supported MCP client currently detected on the user's machine.
///
/// # Errors
/// Returns [`InstallError`] if the host environment cannot be inspected.
pub fn detected_clients() -> Result<Vec<Client>, InstallError> {
    let env = Env::detect()?;
    Ok(ClientSet::detected().resolve(&env))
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

/// Fluent builder for installing, verifying, previewing, syncing, diagnosing, or repairing an
/// MCP server across selected AI clients.
#[derive(Clone, Debug)]
pub struct Dock {
    name: String,
    command: Option<String>,
    args: Vec<String>,
    env_vars: BTreeMap<String, String>,
    remote_target: Option<ServerTarget>,
    extra_entries: Vec<ServerEntry>,
    clients: ClientSet,
    scope: Scope,
    workspace_root: Option<PathBuf>,
    overwrite: OverwriteMode,
    dry_run: DryRunMode,
    backup_policy: BackupPolicy,
    install_method: InstallMethod,
    env_override: Option<Env>,
}

impl Dock {
    /// Creates a new builder registering an entry named `name` pointing to the current binary.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: sanitize_server_name(&name.into()),
            command: None,
            args: Vec::new(),
            env_vars: BTreeMap::new(),
            remote_target: None,
            extra_entries: Vec::new(),
            clients: ClientSet::detected(),
            scope: Scope::User,
            workspace_root: None,
            overwrite: OverwriteMode::Preserve,
            dry_run: DryRunMode::Apply,
            backup_policy: BackupPolicy::Rolling,
            install_method: InstallMethod::Auto,
            env_override: None,
        }
    }

    /// Creates a new builder from any [`Dockable`] server descriptor (`&str`, [`ServerEntry`],
    /// `rmcp` `Implementation`/`ServerConfig`, or `rust-mcp-sdk` `ServerDetails`/`McpServer`).
    #[must_use]
    pub fn from_server<S: Dockable + ?Sized>(server: &S) -> Self {
        let desc = server.server_descriptor();
        let mut builder = Self::new(desc.name);
        if let Some(cmd) = desc.command {
            builder.command = Some(cmd);
        }
        if !desc.args.is_empty() {
            builder.args = desc.args;
        }
        if !desc.env.is_empty() {
            builder.env_vars = desc.env;
        }
        builder
    }

    /// Overrides the executable command path (defaults to [`registration_binary`]).
    #[must_use]
    pub fn command(mut self, command: impl Into<String>) -> Self {
        self.command = Some(command.into());
        self.remote_target = None;
        self
    }

    /// Configures this builder to register a remote Streamable HTTP endpoint instead of stdio.
    #[must_use]
    pub fn remote_http(mut self, url: impl Into<String>) -> Self {
        self.remote_target = Some(ServerTarget::streamable_http(url));
        self
    }

    /// Configures an explicit [`ServerTarget`] (stdio, Streamable HTTP, SSE, WebSocket, or Docker).
    #[must_use]
    pub fn target(mut self, target: ServerTarget) -> Self {
        match target {
            ServerTarget::Stdio { spec, .. } => {
                self.command = Some(spec.command);
                self.args = spec.args;
                self.env_vars = spec.env;
                self.remote_target = None;
            }
            other => {
                self.remote_target = Some(other);
            }
        }
        self
    }

    /// Attaches an HTTP header when registering a remote HTTP/SSE/WebSocket target.
    #[must_use]
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        if let Some(target) = self.remote_target.take() {
            self.remote_target = Some(target.with_header(name, value));
        }
        self
    }

    /// Replaces the arguments passed when a client spawns this stdio MCP server.
    #[must_use]
    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.args = args.into_iter().map(Into::into).collect();
        self
    }

    /// Appends one argument to the existing argument list.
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

    /// Adds an `${KEY}` environment placeholder so credentials stay out of config files.
    #[must_use]
    pub fn env_ref(mut self, key: impl Into<String>) -> Self {
        let key = key.into();
        let placeholder = format!("${{{key}}}");
        self.env_vars.insert(key, placeholder);
        self
    }

    /// Registers a validated [`SecretRef`] placeholder under `key`, keeping plaintext secrets out
    /// of client config files.
    ///
    /// # Errors
    /// Returns [`InstallError::ConfigRead`] if `key` or `secret` fails validation.
    pub fn secret(
        mut self,
        key: impl AsRef<str>,
        secret: &SecretRef,
    ) -> Result<Self, InstallError> {
        let (k, placeholder) = secret.env_entry(key.as_ref())?;
        self.env_vars.insert(k, placeholder);
        Ok(self)
    }

    /// Alias for [`Self::secret`].
    ///
    /// # Errors
    /// Returns [`InstallError::ConfigRead`] if `key` or `secret` fails validation.
    pub fn secret_env(
        self,
        key: impl AsRef<str>,
        secret: &SecretRef,
    ) -> Result<Self, InstallError> {
        self.secret(key, secret)
    }

    /// Adds an extra [`ServerEntry`] to register alongside the primary server.
    #[must_use]
    pub fn with_entry(mut self, entry: ServerEntry) -> Self {
        self.extra_entries.push(entry);
        self
    }

    /// Sets the target [`ClientSet`] (defaults to [`ClientSet::detected`]).
    #[must_use]
    pub fn clients(mut self, clients: impl Into<ClientSet>) -> Self {
        self.clients = clients.into();
        self
    }

    /// Targets only the specified `clients`.
    #[must_use]
    pub fn only<I>(mut self, clients: I) -> Self
    where
        I: IntoIterator<Item = Client>,
    {
        self.clients = ClientSet::only(clients);
        self
    }

    /// Excludes `clients` from the currently selected [`ClientSet`].
    #[must_use]
    pub fn except<I>(mut self, clients: I) -> Self
    where
        I: IntoIterator<Item = Client>,
    {
        self.clients = self.clients.except(clients);
        self
    }

    /// Selects every client belonging to `category`.
    #[must_use]
    pub fn category(mut self, category: ClientCategory) -> Self {
        self.clients = ClientSet::category(category);
        self
    }

    /// Selects [`Scope::User`] (default) or [`Scope::Project`].
    #[must_use]
    pub const fn scope(mut self, scope: Scope) -> Self {
        self.scope = scope;
        self
    }

    /// Selects user-level client configuration files ([`Scope::User`]).
    #[must_use]
    pub const fn user_scope(mut self) -> Self {
        self.scope = Scope::User;
        self
    }

    /// Selects project-level configuration files ([`Scope::Project`]).
    #[must_use]
    pub const fn project_scope(mut self) -> Self {
        self.scope = Scope::Project;
        self
    }

    /// Sets the project workspace directory used for [`Scope::Project`] configs.
    #[must_use]
    pub fn workspace_root(mut self, root: impl Into<PathBuf>) -> Self {
        self.workspace_root = Some(root.into());
        self
    }

    /// Controls whether an existing conflicting entry of the same name is overwritten.
    #[must_use]
    pub const fn overwrite(mut self, mode: OverwriteMode) -> Self {
        self.overwrite = mode;
        self
    }

    /// Alias for [`Self::overwrite`].
    #[must_use]
    pub const fn force(self, mode: OverwriteMode) -> Self {
        self.overwrite(mode)
    }

    /// Enables preview-only dry-run mode (no files written or client CLIs executed).
    #[must_use]
    pub const fn dry_run(mut self) -> Self {
        self.dry_run = DryRunMode::DryRun;
        self
    }

    /// Sets the [`BackupPolicy`] applied before writing existing client configs.
    #[must_use]
    pub const fn backup(mut self, policy: BackupPolicy) -> Self {
        self.backup_policy = policy;
        self
    }

    /// Sets the [`InstallMethod`] used for protocol-aware installs (`Auto`, `Cli`, `File`, `Snippet`, `Upgrade`).
    #[must_use]
    pub const fn method(mut self, method: InstallMethod) -> Self {
        self.install_method = method;
        self
    }

    /// Uses a custom [`Env`] (for hermetic temp-folder testing).
    #[must_use]
    pub fn with_env(mut self, env: Env) -> Self {
        self.env_override = Some(env);
        self
    }

    /// Resolves this builder into concrete stdio [`ServerEntry`] definitions.
    ///
    /// # Errors
    /// Returns [`InstallError`] if the running executable path cannot be resolved.
    pub fn build_entries(&self) -> Result<Vec<ServerEntry>, InstallError> {
        let command = match &self.command {
            Some(cmd) => cmd.clone(),
            None => registration_binary()?.to_string_lossy().into_owned(),
        };
        let mut entries = Vec::with_capacity(1 + self.extra_entries.len());
        entries.push(ServerEntry {
            name: self.name.clone(),
            spec: StdioSpec {
                command,
                args: self.args.clone(),
                env: self.env_vars.clone(),
            },
        });
        entries.extend(self.extra_entries.iter().cloned());
        Ok(entries)
    }

    fn resolve_env(&self) -> Result<Env, InstallError> {
        let mut env = match &self.env_override {
            Some(env) => env.clone(),
            None => Env::detect()?,
        };
        if let Some(root) = &self.workspace_root {
            env.cwd.clone_from(root);
        }
        Ok(env)
    }

    fn report_mode(&self) -> ReportMode {
        if self.dry_run.is_dry_run() {
            ReportMode::DryRun
        } else {
            ReportMode::Applied
        }
    }

    fn apply_backup_policy(&self, env: &Env, clients: &[Client]) -> Result<(), InstallError> {
        if self.dry_run.is_dry_run() || self.backup_policy != BackupPolicy::Timestamped {
            return Ok(());
        }
        for &client in clients {
            if let Some(path) = client_config_path(env, client, self.scope) {
                backup_config(&path, self.backup_policy)?;
            }
        }
        Ok(())
    }

    fn install_for_clients(
        &self,
        env: &Env,
        clients: &[Client],
        dry_run: DryRunMode,
    ) -> Result<Vec<ClientReport>, InstallError> {
        if !dry_run.is_dry_run() {
            self.apply_backup_policy(env, clients)?;
        }
        if let Some(target) = &self.remote_target {
            let options = InstallOptions {
                scope: self.scope,
                method: self.install_method,
                force: self.overwrite.is_overwrite(),
                dry_run: dry_run.is_dry_run(),
            };
            let mut reports = Vec::with_capacity(clients.len());
            for &client in clients {
                reports.push(install_target(env, client, &self.name, target, options)?);
            }
            return Ok(reports);
        }
        let entries = self.build_entries()?;
        if self.install_method != InstallMethod::Auto {
            let options = InstallOptions {
                scope: self.scope,
                method: self.install_method,
                force: self.overwrite.is_overwrite(),
                dry_run: dry_run.is_dry_run(),
            };
            let target = ServerTarget::Stdio {
                kind: ServerKind::LocalBinary,
                spec: entries[0].spec.clone(),
            };
            let mut reports = Vec::with_capacity(clients.len());
            for &client in clients {
                reports.push(install_target(env, client, &self.name, &target, options)?);
            }
            return Ok(reports);
        }
        let plan = InstallPlan {
            env,
            scope: self.scope,
            dry_run: dry_run.is_dry_run(),
        };
        let action = DockAction::Install {
            entries: &entries,
            force: self.overwrite.is_overwrite(),
        };
        Ok(clients
            .iter()
            .map(|&c| execute(&plan, c, &action))
            .collect())
    }

    fn uninstall_for_clients(
        &self,
        env: &Env,
        clients: &[Client],
        dry_run: DryRunMode,
    ) -> Vec<ClientReport> {
        let mut names = Vec::with_capacity(1 + self.extra_entries.len());
        names.push(self.name.clone());
        names.extend(self.extra_entries.iter().map(|e| e.name.clone()));
        let plan = InstallPlan {
            env,
            scope: self.scope,
            dry_run: dry_run.is_dry_run(),
        };
        let action = DockAction::Uninstall { names: &names };
        clients
            .iter()
            .map(|&c| execute(&plan, c, &action))
            .collect()
    }

    /// Installs this server into the configured [`ClientSet`] (defaults to detected clients).
    ///
    /// # Errors
    /// Returns [`InstallError`] if host environment, executable resolution, validation, or
    /// backup creation fails.
    pub fn install(&self) -> Result<DockSummary, InstallError> {
        let env = self.resolve_env()?;
        let clients = self.clients.resolve(&env);
        let reports = self.install_for_clients(&env, &clients, self.dry_run)?;
        Ok(DockSummary::new(self.report_mode(), reports))
    }

    /// Previews exact planned edits/commands across the configured [`ClientSet`] without
    /// modifying disk or invoking external CLIs.
    ///
    /// # Errors
    /// Returns [`InstallError`] if host environment or executable resolution fails.
    pub fn preview(&self) -> Result<DockSummary, InstallError> {
        let env = self.resolve_env()?;
        let clients = self.clients.resolve(&env);
        let reports = self.install_for_clients(&env, &clients, DryRunMode::DryRun)?;
        Ok(DockSummary::new(ReportMode::DryRun, reports))
    }

    /// Installs into the configured [`ClientSet`] and immediately verifies every written config.
    ///
    /// # Errors
    /// Returns [`InstallError`] if host environment or executable resolution fails.
    pub fn install_and_verify(
        &self,
    ) -> Result<(DockSummary, Vec<InstallVerification>), InstallError> {
        let env = self.resolve_env()?;
        let clients = self.clients.resolve(&env);
        let reports = self.install_for_clients(&env, &clients, self.dry_run)?;
        let entries = self.build_entries()?;
        let verifications = verify_install_all(&env, &clients, self.scope, &entries);
        Ok((DockSummary::new(self.report_mode(), reports), verifications))
    }

    /// Removes this server's entries from the configured [`ClientSet`].
    ///
    /// # Errors
    /// Returns [`InstallError`] if host environment resolution fails.
    pub fn uninstall(&self) -> Result<DockSummary, InstallError> {
        let env = self.resolve_env()?;
        let clients = self.clients.resolve(&env);
        let reports = self.uninstall_for_clients(&env, &clients, self.dry_run);
        Ok(DockSummary::new(self.report_mode(), reports))
    }

    /// Inspects registration status across the configured [`ClientSet`] without modifying disk.
    ///
    /// # Errors
    /// Returns [`InstallError`] if host environment or executable resolution fails.
    pub fn status(&self) -> Result<Vec<ClientStatus>, InstallError> {
        let env = self.resolve_env()?;
        let entries = self.build_entries()?;
        let clients = self.clients.resolve(&env);
        let plan = InstallPlan {
            env: &env,
            scope: self.scope,
            dry_run: true,
        };
        Ok(inspect_all(&plan, &clients, &entries))
    }

    /// Runs doctor diagnosis against this builder's entries across the configured [`ClientSet`].
    ///
    /// # Errors
    /// Returns [`InstallError`] if host environment or executable resolution fails.
    pub fn diagnose(&self) -> Result<DoctorReport, InstallError> {
        let env = self.resolve_env()?;
        let entries = self.build_entries()?;
        let clients = self.clients.resolve(&env);
        Ok(diagnose(&env, &clients, self.scope, &entries))
    }

    /// Repairs drifted or broken entries across the configured [`ClientSet`], honoring dry-run mode.
    ///
    /// # Errors
    /// Returns [`InstallError`] if host environment or executable resolution fails.
    pub fn repair(&self) -> Result<DoctorReport, InstallError> {
        let env = self.resolve_env()?;
        let entries = self.build_entries()?;
        let clients = self.clients.resolve(&env);
        let repair_mode = if self.dry_run.is_dry_run() {
            RepairMode::DryRun
        } else {
            RepairMode::Apply
        };
        Ok(doctor_fix(
            &env,
            &clients,
            self.scope,
            &entries,
            repair_mode,
        ))
    }

    /// Syncs registered stdio entries from `source` into the configured [`ClientSet`].
    ///
    /// # Errors
    /// Returns [`InstallError`] if reading `source` fails or project-scope secret guard triggers.
    pub fn sync_from(&self, source: Client) -> Result<SyncReport, InstallError> {
        let env = self.resolve_env()?;
        let targets: Vec<Client> = self
            .clients
            .resolve(&env)
            .into_iter()
            .filter(|&c| c != source)
            .collect();
        sync_clients(
            &env,
            source,
            &targets,
            self.scope,
            self.overwrite,
            self.dry_run,
        )
    }

    /// Installs this server into every MCP client currently detected on the user's machine.
    ///
    /// # Errors
    /// Returns [`InstallError`] if host environment or executable resolution fails.
    pub fn install_detected(&self) -> Result<Vec<ClientReport>, InstallError> {
        let env = self.resolve_env()?;
        let clients = ClientSet::detected().resolve(&env);
        self.install_for_clients(&env, &clients, self.dry_run)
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
        self.install_for_clients(&env, &list, self.dry_run)
    }

    /// Removes this server's entries from every MCP client detected on the user's machine.
    ///
    /// # Errors
    /// Returns [`InstallError`] if host environment resolution fails.
    pub fn uninstall_detected(&self) -> Result<Vec<ClientReport>, InstallError> {
        let env = self.resolve_env()?;
        let clients = ClientSet::detected().resolve(&env);
        Ok(self.uninstall_for_clients(&env, &clients, self.dry_run))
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
        Ok(self.uninstall_for_clients(&env, &list, self.dry_run))
    }

    /// Inspects registration status across every supported MCP client without writing anything.
    ///
    /// # Errors
    /// Returns [`InstallError`] if host environment or executable resolution fails.
    pub fn status_all(&self) -> Result<Vec<ClientStatus>, InstallError> {
        let env = self.resolve_env()?;
        let entries = self.build_entries()?;
        let plan = InstallPlan {
            env: &env,
            scope: self.scope,
            dry_run: true,
        };
        Ok(inspect_all(&plan, &Client::ALL, &entries))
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::env::Os;
    use crate::core::report::Status;

    #[test]
    fn fluent_dock_installs_previews_diagnoses_repairs_and_uninstalls_hermetically() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("demo");
        std::fs::write(&bin, "#!/bin/sh\n").unwrap();
        let env = Env::rooted(dir.path(), Os::Mac);
        let bin_str = bin.display().to_string();

        let builder = Dock::from_server("demo/tool")
            .command(bin_str)
            .args(["mcp"])
            .env("DEMO_FLAG", "1")
            .env_ref("DEMO_API_TOKEN")
            .only([Client::Cursor, Client::Antigravity])
            .with_env(env);

        let preview = builder.preview().unwrap();
        assert!(preview.is_ok());
        assert_eq!(preview.len(), 2);
        assert!(preview.format_human().contains("would be added"));

        let summary = builder.install().unwrap();
        assert!(summary.is_ok());
        assert_eq!(summary.changed().count(), 2);
        assert_eq!(summary[0].entries[0].status, Status::Added);

        let statuses = builder.status().unwrap();
        assert_eq!(statuses.len(), 2);
        assert_eq!(
            statuses[0].entries[0].state,
            crate::core::status::EntryState::Registered
        );

        let diag = builder.diagnose().unwrap();
        assert!(diag.is_ok());

        let synced = builder
            .clone()
            .only([Client::Vscode])
            .sync_from(Client::Cursor)
            .unwrap();
        assert_eq!(synced.synced_servers, vec!["demo-tool".to_owned()]);

        let removed = builder.uninstall().unwrap();
        assert!(removed.is_ok());
        assert_eq!(removed[0].entries[0].status, Status::Removed);
    }

    #[test]
    fn remote_http_dock_registers_and_renders_snippet() {
        let dir = tempfile::tempdir().unwrap();
        let env = Env::rooted(dir.path(), Os::Mac);

        let d = Dock::new("remote-api")
            .remote_http("https://mcp.example.com/mcp")
            .header("Authorization", "Bearer ${MCP_TOKEN}")
            .only([Client::Antigravity])
            .with_env(env);

        let snippet = d.snippet(Client::Antigravity).unwrap();
        assert!(snippet.contains("serverUrl"));
        assert!(snippet.contains("https://mcp.example.com/mcp"));

        let summary = d.install().unwrap();
        assert!(summary.is_ok());
    }
}
