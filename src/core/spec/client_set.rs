//! Client selection DSL ([`ClientSet`]) for targeting detected, categorized, included, or
//! excluded AI clients ergonomically in [`crate::dock::Dock`] and diagnostic workflows.

use crate::core::client::{Client, ClientCategory};
use crate::core::env::Env;

/// Declarative set of target MCP [`Client`]s resolved against an [`Env`].
///
/// ```
/// use mcp_dock_lib_rs::core::client::Client;
/// use mcp_dock_lib_rs::core::client_set::ClientSet;
///
/// let targets = ClientSet::editors().except([Client::Zed]);
/// assert!(targets.is_non_empty_static());
/// ```
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ClientSet {
    base: BaseSelection,
    include: Vec<Client>,
    exclude: Vec<Client>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
enum BaseSelection {
    #[default]
    Detected,
    All,
    Categories(Vec<ClientCategory>),
    Explicit(Vec<Client>),
}

impl ClientSet {
    /// Selects every supported client detected as installed on the host machine (default).
    #[must_use]
    pub fn detected() -> Self {
        Self {
            base: BaseSelection::Detected,
            include: Vec::new(),
            exclude: Vec::new(),
        }
    }

    /// Selects all 46 supported MCP clients regardless of local detection.
    #[must_use]
    pub fn all() -> Self {
        Self {
            base: BaseSelection::All,
            include: Vec::new(),
            exclude: Vec::new(),
        }
    }

    /// Selects every client belonging to `category`.
    #[must_use]
    pub fn category(category: ClientCategory) -> Self {
        Self {
            base: BaseSelection::Categories(vec![category]),
            include: Vec::new(),
            exclude: Vec::new(),
        }
    }

    /// Selects every client belonging to any of `categories`.
    #[must_use]
    pub fn categories<I>(categories: I) -> Self
    where
        I: IntoIterator<Item = ClientCategory>,
    {
        Self {
            base: BaseSelection::Categories(categories.into_iter().collect()),
            include: Vec::new(),
            exclude: Vec::new(),
        }
    }

    /// Selects IDEs, standalone editors, Neovim plugins, and editor extensions.
    #[must_use]
    pub fn editors() -> Self {
        Self::categories([
            ClientCategory::Ide,
            ClientCategory::Editor,
            ClientCategory::Neovim,
            ClientCategory::Extension,
        ])
    }

    /// Selects desktop applications and launchers (Claude Desktop, Raycast, LM Studio, Jan, etc.).
    #[must_use]
    pub fn desktop() -> Self {
        Self::category(ClientCategory::App)
    }

    /// Selects CLI agents and terminal-native MCP clients.
    #[must_use]
    pub fn cli() -> Self {
        Self::categories([ClientCategory::Cli, ClientCategory::Terminal])
    }

    /// Selects only the explicitly listed clients (deduplicated, preserving order).
    #[must_use]
    pub fn only<I>(clients: I) -> Self
    where
        I: IntoIterator<Item = Client>,
    {
        let mut list = Vec::new();
        for client in clients {
            if !list.contains(&client) {
                list.push(client);
            }
        }
        Self {
            base: BaseSelection::Explicit(list),
            include: Vec::new(),
            exclude: Vec::new(),
        }
    }

    /// Adds extra `clients` to this selection (deduplicated).
    #[must_use]
    pub fn also<I>(mut self, clients: I) -> Self
    where
        I: IntoIterator<Item = Client>,
    {
        for client in clients {
            if !self.include.contains(&client) {
                self.include.push(client);
            }
        }
        self
    }

    /// Excludes `clients` from this selection.
    #[must_use]
    pub fn except<I>(mut self, clients: I) -> Self
    where
        I: IntoIterator<Item = Client>,
    {
        for client in clients {
            if !self.exclude.contains(&client) {
                self.exclude.push(client);
            }
        }
        self
    }

    /// Returns `true` when this selector resolves to at least one client independent of detection
    /// (for [`Self::detected`], returns `true` because detection is host-dependent).
    #[must_use]
    pub fn is_non_empty_static(&self) -> bool {
        match &self.base {
            BaseSelection::Detected => true,
            BaseSelection::All => self.exclude.len() < Client::ALL.len(),
            BaseSelection::Categories(cats) => Client::ALL
                .into_iter()
                .any(|c| cats.contains(&c.category()) && !self.exclude.contains(&c)),
            BaseSelection::Explicit(list) => list
                .iter()
                .chain(self.include.iter())
                .any(|c| !self.exclude.contains(c)),
        }
    }

    /// Resolves this selector against `env` into a deduplicated, ordered list of [`Client`]s.
    #[must_use]
    pub fn resolve(&self, env: &Env) -> Vec<Client> {
        let mut out: Vec<Client> = match &self.base {
            BaseSelection::Detected => Client::ALL
                .into_iter()
                .filter(|c| c.detected(env))
                .collect(),
            BaseSelection::All => Client::ALL.to_vec(),
            BaseSelection::Categories(cats) => Client::ALL
                .into_iter()
                .filter(|c| cats.contains(&c.category()))
                .collect(),
            BaseSelection::Explicit(list) => list.clone(),
        };
        for &client in &self.include {
            if !out.contains(&client) {
                out.push(client);
            }
        }
        if !self.exclude.is_empty() {
            out.retain(|c| !self.exclude.contains(c));
        }
        out
    }
}

impl From<Client> for ClientSet {
    fn from(client: Client) -> Self {
        Self::only([client])
    }
}

impl<const N: usize> From<[Client; N]> for ClientSet {
    fn from(clients: [Client; N]) -> Self {
        Self::only(clients)
    }
}

impl From<Vec<Client>> for ClientSet {
    fn from(clients: Vec<Client>) -> Self {
        Self::only(clients)
    }
}

impl From<&[Client]> for ClientSet {
    fn from(clients: &[Client]) -> Self {
        Self::only(clients.iter().copied())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::env::Os;

    #[test]
    fn client_set_filters_categories_inclusions_and_exclusions() {
        let dir = tempfile::tempdir().unwrap();
        let env = Env::rooted(dir.path(), Os::Mac);
        let editors = ClientSet::editors()
            .except([Client::Zed])
            .also([Client::ClaudeDesktop])
            .resolve(&env);
        assert!(editors.contains(&Client::Cursor));
        assert!(editors.contains(&Client::Antigravity));
        assert!(editors.contains(&Client::ClaudeDesktop));
        assert!(!editors.contains(&Client::Zed));

        let explicit = ClientSet::from([Client::Cursor, Client::Cursor, Client::Codex])
            .except([Client::Codex])
            .resolve(&env);
        assert_eq!(explicit, vec![Client::Cursor]);
    }
}
