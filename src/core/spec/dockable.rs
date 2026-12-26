//! Unified [`Dockable`] trait allowing [`crate::dock::Dock::from_server`] to accept plain names,
//! [`ServerEntry`] definitions, `rmcp` handlers/configs, and `rust-mcp-sdk` servers seamlessly.

use std::collections::BTreeMap;

use crate::core::entry::ServerEntry;

/// Normalized identity and optional launch defaults extracted from any [`Dockable`] server value.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ServerDescriptor {
    /// Raw or sanitized server name (sanitized automatically by `Dock`).
    pub name: String,
    /// Optional explicit executable command path (`None` defaults to the running binary).
    pub command: Option<String>,
    /// Optional default command-line arguments.
    pub args: Vec<String>,
    /// Optional default environment variables.
    pub env: BTreeMap<String, String>,
}

impl ServerDescriptor {
    /// Creates a minimal descriptor carrying only a server `name`.
    #[must_use]
    pub fn named(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            command: None,
            args: Vec::new(),
            env: BTreeMap::new(),
        }
    }
}

/// Trait implemented by any MCP server descriptor or runtime that can seed a [`crate::dock::Dock`].
///
/// Built-in implementations cover:
/// - `&str` and `String` (entry name, defaulting to the running executable)
/// - [`ServerEntry`] (carries name, command, args, and env)
/// - `rmcp::model::Implementation`, `rmcp::model::ServerConfig` (with `feature = "rmcp"`)
/// - `rust_mcp_sdk::schema::Implementation`, `rust_mcp_sdk::ServerDetails`,
///   `dyn rust_mcp_sdk::McpServer` (with `feature = "rust-mcp-sdk"`)
pub trait Dockable {
    /// Extracts the server identity and optional launch defaults for docking.
    fn server_descriptor(&self) -> ServerDescriptor;
}

impl<T: Dockable + ?Sized> Dockable for &T {
    fn server_descriptor(&self) -> ServerDescriptor {
        (*self).server_descriptor()
    }
}

impl Dockable for str {
    fn server_descriptor(&self) -> ServerDescriptor {
        ServerDescriptor::named(self)
    }
}

impl Dockable for String {
    fn server_descriptor(&self) -> ServerDescriptor {
        ServerDescriptor::named(self.as_str())
    }
}

impl Dockable for ServerEntry {
    fn server_descriptor(&self) -> ServerDescriptor {
        ServerDescriptor {
            name: self.name.clone(),
            command: Some(self.spec.command.clone()),
            args: self.spec.args.clone(),
            env: self.spec.env.clone(),
        }
    }
}

/// Sanitizes an arbitrary server or package display name into a portable MCP entry slug.
#[must_use]
pub(crate) fn sanitize_server_name(raw: &str) -> String {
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
