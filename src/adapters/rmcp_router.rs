//! Optional [`rmcp_router`](https://github.com/driftcell/rmcp-router) integration.
//!
//! Nest `mcp-dock`'s client discovery, status, snippet, preview, and opt-in install/remove
//! tools directly under any namespace in your `rmcp-router` server:
//!
//! ```no_run
//! # use mcp_dock_lib_rs::rmcp::McpInstallerConfig;
//! # fn run(config: McpInstallerConfig) -> Result<(), rmcp_router::RouterError> {
//! let server = rmcp_router::McpRouter::new()
//!     .merge(mcp_dock_lib_rs::rmcp_router::installer_router("dock", config))
//!     .try_into_server()?;
//! # let _ = server;
//! # Ok(())
//! # }
//! ```

use rmcp_router::McpRouter;

use crate::core::env::Env;

use super::rmcp::{McpInstallerConfig, McpInstallerServer};

/// Builds a stateful, zero-boilerplate [`McpRouter<()>`] exposing all `mcp_install_*` tools
/// nested under `prefix` (e.g. `"dock"`), ready to `.merge(...)` into any parent `rmcp-router`.
#[must_use]
pub fn installer_router(prefix: impl AsRef<str>, config: McpInstallerConfig) -> McpRouter<()> {
    let server = McpInstallerServer::new(config);
    let tool_router = server.clone().into_tool_router();
    McpRouter::new()
        .summary("MCP client discovery, registration status, snippets, and install tools")
        .nest_tool_router(prefix, tool_router)
        .with_state(server)
}

/// Same as [`installer_router`], bound to a custom [`Env`] for hermetic testing.
#[must_use]
pub fn installer_router_with_env(
    prefix: impl AsRef<str>,
    config: McpInstallerConfig,
    env: Env,
) -> McpRouter<()> {
    let server = McpInstallerServer::with_env(config, env);
    let tool_router = server.clone().into_tool_router();
    McpRouter::new()
        .summary("MCP client discovery, registration status, snippets, and install tools")
        .nest_tool_router(prefix, tool_router)
        .with_state(server)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::entry::{Entry, LaunchSpec};
    use crate::core::env::Os;
    use std::collections::BTreeMap;

    #[test]
    fn nests_installer_tools_into_rmcp_router() {
        let dir = tempfile::tempdir().unwrap();
        let env = Env::rooted(dir.path(), Os::Mac);
        let entry = Entry {
            name: "demo".to_owned(),
            spec: LaunchSpec {
                command: "/opt/bin/demo".to_owned(),
                args: vec!["mcp".to_owned()],
                env: BTreeMap::new(),
            },
        };
        let cfg = McpInstallerConfig::new("demo", "0.1.0", vec![entry]);
        let server = McpRouter::new()
            .merge(installer_router_with_env("dock", cfg, env))
            .try_into_server()
            .unwrap();
        assert_eq!(server.manifest().routes.len(), 6);
        assert!(
            server
                .manifest()
                .routes
                .iter()
                .any(|r| r.path.contains("mcp_install_clients"))
        );
    }
}
