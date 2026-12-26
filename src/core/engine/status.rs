//! Structured registration status inspection across MCP clients.

use std::path::PathBuf;

use serde::Serialize;

use crate::core::client::Client;
use crate::core::spec::entry::Entry;

use super::apply::{Job, Scope, registered};

/// Registration state for a single expected MCP entry inside a client config.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum EntryState {
    /// Entry exists and matches the desired [`crate::core::entry::LaunchSpec`] exactly.
    Registered,
    /// Entry exists under the same name, but its command, args, or env differ (or it is non-stdio).
    Drifted,
    /// Entry is not present in the client config.
    NotRegistered,
}

/// Status of one expected entry inside a client config.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct EntryStatus {
    /// Server entry name.
    pub name: String,
    /// Registration match state.
    pub state: EntryState,
    /// Recorded executable command when a readable stdio entry exists.
    pub command: Option<String>,
    /// Recorded arguments when a readable stdio entry exists.
    pub args: Option<Vec<String>>,
}

/// Full status report for one MCP client.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ClientStatus {
    /// Stable client identifier (e.g. `cursor`, `claude-code`, `antigravity`, `raycast`).
    pub id: &'static str,
    /// Human-readable client display name.
    pub title: &'static str,
    /// Whether this client is detected as present on the machine.
    pub detected: bool,
    /// Resolved config path for the requested scope, when applicable.
    pub config_path: Option<PathBuf>,
    /// Per-entry registration status.
    pub entries: Vec<EntryStatus>,
    /// Diagnostic reason if the client cannot be inspected in the requested scope.
    pub error: Option<String>,
}

/// Inspects `client` for each entry in `desired` under `job` without modifying disk.
#[must_use]
pub fn inspect_client(job: &Job<'_>, client: Client, desired: &[Entry]) -> ClientStatus {
    let detected = client.detected(job.env);
    let config_path = match job.scope {
        Scope::User => client.user_path(job.env),
        Scope::Project => client.project_path(job.env),
    };
    match registered(job.env, client, job.scope) {
        Ok(existing) => {
            let entries = desired
                .iter()
                .map(|entry| {
                    let (state, spec) = match existing.get(&entry.name) {
                        None => (EntryState::NotRegistered, None),
                        Some(Some(spec)) if spec == &entry.spec => {
                            (EntryState::Registered, Some(spec))
                        }
                        Some(Some(spec)) => (EntryState::Drifted, Some(spec)),
                        Some(None) => (EntryState::Drifted, None),
                    };
                    EntryStatus {
                        name: entry.name.clone(),
                        state,
                        command: spec.map(|s| s.command.clone()),
                        args: spec.map(|s| s.args.clone()),
                    }
                })
                .collect();
            ClientStatus {
                id: client.id(),
                title: client.title(),
                detected,
                config_path: config_path.filter(|p| p.exists()),
                entries,
                error: None,
            }
        }
        Err(err) => ClientStatus {
            id: client.id(),
            title: client.title(),
            detected,
            config_path,
            entries: Vec::new(),
            error: Some(err.to_string()),
        },
    }
}

/// Inspects every client in `clients` for `desired` entries under `job`.
#[must_use]
pub fn inspect_all(job: &Job<'_>, clients: &[Client], desired: &[Entry]) -> Vec<ClientStatus> {
    clients
        .iter()
        .copied()
        .map(|client| inspect_client(job, client, desired))
        .collect()
}
