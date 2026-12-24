//! Optional `rust-mcp-sdk` integration providing 1-line MCP client docking for servers built
//! with [`rust_mcp_sdk`](https://github.com/rust-mcp-stack/rust-mcp-sdk) `2.x`.
//!
//! ```no_run
//! # use rust_mcp_sdk::{ServerDetails, schema::{Implementation, ServerCapabilities}};
//! # let server_details = ServerDetails {
//! #     server_info: Implementation { name: "my-tool".into(), version: "0.1.0".into(), ..Default::default() },
//! #     capabilities: ServerCapabilities::default(),
//! #     instructions: None,
//! #     meta: None,
//! # };
//! let reports = mcp_dock_lib_rs::rust_mcp_sdk::install_detected(&server_details, ["mcp"])?;
//! # Ok::<(), mcp_dock_lib_rs::InstallError>(())
//! ```

use std::collections::BTreeMap;

use rust_mcp_sdk::schema::Implementation;
use rust_mcp_sdk::{McpServer, ServerDetails};

use crate::dock::{Dock, sanitize_name};
use crate::entry::{Entry, LaunchSpec};
use crate::env::registration_binary;
use crate::error::InstallError;
use crate::report::ClientReport;

/// Starts a [`Dock`] builder directly from a `rust-mcp-sdk` [`Implementation`].
#[must_use]
pub fn for_implementation(implementation: &Implementation) -> Dock {
    Dock::new(implementation.name.clone())
}

/// Starts a [`Dock`] builder directly from a `rust-mcp-sdk` [`ServerDetails`].
#[must_use]
pub fn for_server_details(details: &ServerDetails) -> Dock {
    for_implementation(&details.server_info)
}

/// Starts a [`Dock`] builder directly from a running `rust-mcp-sdk` [`McpServer`] runtime.
#[must_use]
pub fn for_server(server: &dyn McpServer) -> Dock {
    for_server_details(server.server_details())
}

/// One-line install: derives the server name from `details.server_info.name` and registers the
/// currently running executable with `args` in every detected MCP client on this machine.
///
/// # Errors
/// Returns [`InstallError`] if host environment or executable resolution fails.
pub fn install_detected<I, S>(
    details: &ServerDetails,
    args: I,
) -> Result<Vec<ClientReport>, InstallError>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    for_server_details(details).args(args).install_detected()
}

/// One-line install for a live [`McpServer`] runtime.
///
/// # Errors
/// Returns [`InstallError`] if host environment or executable resolution fails.
pub fn install_server_detected<I, S>(
    server: &dyn McpServer,
    args: I,
) -> Result<Vec<ClientReport>, InstallError>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    for_server(server).args(args).install_detected()
}

/// Builds an [`Entry`] from a `rust-mcp-sdk` [`Implementation`] descriptor and launch parameters.
#[must_use]
pub fn entry_from_implementation(
    implementation: &Implementation,
    command: impl Into<String>,
    args: Vec<String>,
    env: BTreeMap<String, String>,
) -> Entry {
    Entry {
        name: sanitize_name(&implementation.name),
        spec: LaunchSpec {
            command: command.into(),
            args,
            env,
        },
    }
}

/// Builds an [`Entry`] from a `rust-mcp-sdk` [`ServerDetails`] descriptor and launch parameters.
#[must_use]
pub fn entry_from_server_details(
    details: &ServerDetails,
    command: impl Into<String>,
    args: Vec<String>,
    env: BTreeMap<String, String>,
) -> Entry {
    entry_from_implementation(&details.server_info, command, args, env)
}

/// Builds an [`Entry`] pointing to the current running executable (preserving Homebrew symlinks).
///
/// # Errors
/// Returns [`InstallError`] if the running executable path cannot be determined or canonicalized.
pub fn entry_from_current_exe(
    implementation: &Implementation,
    args: Vec<String>,
    env: BTreeMap<String, String>,
) -> Result<Entry, InstallError> {
    let exe = registration_binary()?;
    Ok(entry_from_implementation(
        implementation,
        exe.to_string_lossy().into_owned(),
        args,
        env,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::Client;
    use crate::env::{Env, Os};
    use crate::report::Status;
    use rust_mcp_sdk::schema::ServerCapabilities;

    #[test]
    fn docks_from_server_details_hermetically() {
        let dir = tempfile::tempdir().unwrap();
        let env = Env::rooted(dir.path(), Os::Mac);
        let details = ServerDetails {
            server_info: Implementation {
                name: "acme/sdk-tool".into(),
                version: "2.2.0".into(),
                ..Default::default()
            },
            capabilities: ServerCapabilities::default(),
            instructions: None,
            meta: None,
        };

        let reports = for_server_details(&details)
            .command("/opt/bin/sdk-tool")
            .args(["mcp"])
            .with_env(env)
            .install_to([Client::Cursor])
            .unwrap();
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].entries[0].name, "acme-sdk-tool");
        assert_eq!(reports[0].entries[0].status, Status::Added);
    }
}
