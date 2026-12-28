//! Environment-variable mutation helpers for already-installed MCP server entries.
//!
//! Unlike full reinstalls (which either conflict or replace the entire entry), these helpers
//! read an existing stdio entry, merge or remove specific `env` keys while preserving the
//! registered `command`, `args`, and untouched environment variables, and write back atomically.

use std::collections::BTreeMap;
use std::path::Path;

use crate::core::client::Client;
use crate::core::error::InstallError;
use crate::core::report::{ClientReport, EntryReport, Problem, Status};
use crate::core::spec::entry::{Entry, OverwriteMode, StdioSpec};
use crate::storage::atomic::DryRunMode;
use crate::storage::codec::ConflictPolicy;
use crate::storage::redact::{audit_env_secret_messages, check_env_var_name, check_safe_name};

use super::apply::{DockAction, InstallPlan, Scope, execute, registered};
use super::paths::{apply_stdio_at_path, client_config_path, read_existing_at_path};

fn validate_env_mutation(
    name: &str,
    set: &BTreeMap<String, String>,
    remove: &[String],
) -> Result<(), InstallError> {
    check_safe_name(name)?;
    for key in set.keys() {
        check_env_var_name(key)?;
    }
    for key in remove {
        check_env_var_name(key)?;
    }
    Ok(())
}

fn mutate_env_map(
    existing: &StdioSpec,
    set: &BTreeMap<String, String>,
    remove: &[String],
    overwrite: OverwriteMode,
) -> Option<StdioSpec> {
    let mut updated = existing.clone();
    for key in remove {
        updated.env.remove(key);
    }
    for (key, value) in set {
        if overwrite.is_overwrite() || !updated.env.contains_key(key) {
            updated.env.insert(key.clone(), value.clone());
        }
    }
    (updated.env != existing.env).then_some(updated)
}

fn missing_entry_report(client: Client, location: &Path, name: &str) -> ClientReport {
    let mut report = ClientReport::new(client);
    report.location = location.display().to_string();
    report.problem = Some(Problem::refused(format!(
        "entry `{name}` is not registered in {} ({}); install it first before updating env vars",
        client.title(),
        location.display()
    )));
    report
}

fn non_stdio_entry_report(client: Client, location: &Path, name: &str) -> ClientReport {
    let mut report = ClientReport::new(client);
    report.location = location.display().to_string();
    report.problem = Some(Problem::refused(format!(
        "entry `{name}` in {} is not a stdio entry, so process env variables cannot be updated",
        client.title()
    )));
    report
}

fn unchanged_report(client: Client, location: &Path, name: &str) -> ClientReport {
    let mut report = ClientReport::new(client);
    report.location = location.display().to_string();
    report.entries.push(EntryReport {
        name: name.to_owned(),
        status: Status::Unchanged,
    });
    report
}

/// Adds, updates, or removes environment variables on an already-installed MCP server entry in
/// `client`'s config for `plan.scope`, preserving its existing `command`, `args`, and untouched
/// environment variables.
///
/// With [`OverwriteMode::Preserve`], only keys not already present in the installed entry's `env`
/// map are added. With [`OverwriteMode::Overwrite`], existing keys named in `set` are updated to
/// their new values. Keys in `remove` are deleted before `set` is applied.
///
/// # Errors
/// Returns [`InstallError`] if `name` or any environment variable name fails validation, or if
/// the existing client config cannot be parsed.
pub fn update_entry_env(
    plan: &InstallPlan<'_>,
    client: Client,
    name: &str,
    set: &BTreeMap<String, String>,
    remove: &[String],
    overwrite: OverwriteMode,
) -> Result<ClientReport, InstallError> {
    validate_env_mutation(name, set, remove)?;
    let Some(path) = client_config_path(plan.env, client, plan.scope) else {
        let mut report = ClientReport::new(client);
        let reason = match plan.scope {
            Scope::User => format!("{} has no user config path on this OS", client.title()),
            Scope::Project => format!(
                "{} has no project config ({})",
                client.title(),
                client.no_project_reason()
            ),
        };
        report.problem = Some(Problem::refused(reason));
        return Ok(report);
    };

    let existing = registered(plan.env, client, plan.scope)?;
    let Some(entry_opt) = existing.get(name) else {
        return Ok(missing_entry_report(client, &path, name));
    };
    let Some(current) = entry_opt else {
        return Ok(non_stdio_entry_report(client, &path, name));
    };
    let Some(updated_spec) = mutate_env_map(current, set, remove, overwrite) else {
        return Ok(unchanged_report(client, &path, name));
    };

    let updated = Entry {
        name: name.to_owned(),
        spec: updated_spec,
    };
    let entries = [updated];
    let action = DockAction::Install {
        entries: &entries,
        force: true,
    };
    let mut report = execute(plan, client, &action);
    report.warnings.extend(audit_env_secret_messages(set));
    Ok(report)
}

/// Adds, updates, or removes environment variables on an already-installed MCP server entry inside
/// an explicit custom config file `custom_path`, using `client`'s config schema.
///
/// # Errors
/// Returns [`InstallError`] if `name` or any environment variable name fails validation, or if
/// `custom_path` cannot be parsed.
pub fn update_entry_env_at_path(
    client: Client,
    custom_path: &Path,
    name: &str,
    set: &BTreeMap<String, String>,
    remove: &[String],
    overwrite: OverwriteMode,
    dry_run: DryRunMode,
) -> Result<ClientReport, InstallError> {
    validate_env_mutation(name, set, remove)?;
    let existing = read_existing_at_path(client, custom_path)?;
    let Some(entry_opt) = existing.get(name) else {
        return Ok(missing_entry_report(client, custom_path, name));
    };
    let Some(current) = entry_opt else {
        return Ok(non_stdio_entry_report(client, custom_path, name));
    };
    let Some(updated_spec) = mutate_env_map(current, set, remove, overwrite) else {
        return Ok(unchanged_report(client, custom_path, name));
    };

    let updated = Entry {
        name: name.to_owned(),
        spec: updated_spec,
    };
    let mut report = apply_stdio_at_path(
        client,
        custom_path,
        &updated,
        ConflictPolicy::Overwrite,
        dry_run,
    )?;
    report.warnings.extend(audit_env_secret_messages(set));
    Ok(report)
}
