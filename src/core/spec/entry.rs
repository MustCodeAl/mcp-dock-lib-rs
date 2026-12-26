//! Server specifications ([`ServerEntry`] / [`StdioSpec`]) and conflict-resolution decisions.

use std::collections::BTreeMap;

use crate::storage::codec::{StorageEntry, StorageExisting, StorageSpec};

/// How a client starts a stdio MCP server: executable program, arguments, and environment variables.
///
/// Two registrations are considered identical when they start the same process with the same
/// arguments and environment, regardless of client-specific auxiliary keys (timeout, trust flag,
/// `"type": "stdio"`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StdioSpec {
    /// Executable command or absolute path to the server binary.
    pub command: String,
    /// Arguments passed to the executable (without invoking a shell).
    pub args: Vec<String>,
    /// Environment variables passed to the server process (prefer `${ENV_VAR}` for secrets).
    pub env: BTreeMap<String, String>,
}

/// A named stdio MCP server registration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ServerEntry {
    /// Entry identifier shown in the client configuration.
    pub name: String,
    /// Process launch specification.
    pub spec: StdioSpec,
}

/// Compatibility alias for [`StdioSpec`].
pub type LaunchSpec = StdioSpec;

/// Compatibility alias for [`ServerEntry`].
pub type Entry = ServerEntry;

impl StdioSpec {
    /// Builds a [`StdioSpec`] with `command`, `args`, and an empty environment map.
    #[must_use]
    pub fn new<I, S>(command: impl Into<String>, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            command: command.into(),
            args: args.into_iter().map(Into::into).collect(),
            env: BTreeMap::new(),
        }
    }

    /// Inserts one environment variable into this spec.
    #[must_use]
    pub fn with_env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.insert(key.into(), value.into());
        self
    }

    /// Inserts an `${ENV_VAR}` placeholder reference so secrets stay out of config files.
    #[must_use]
    pub fn with_env_ref(mut self, key: impl Into<String>) -> Self {
        let key = key.into();
        let placeholder = format!("${{{key}}}");
        self.env.insert(key, placeholder);
        self
    }

    pub(crate) fn to_storage(&self) -> StorageSpec {
        StorageSpec {
            command: self.command.clone(),
            args: self.args.clone(),
            env: self.env.clone(),
        }
    }

    pub(crate) fn from_storage(spec: StorageSpec) -> Self {
        Self {
            command: spec.command,
            args: spec.args,
            env: spec.env,
        }
    }
}

impl ServerEntry {
    /// Builds a named [`ServerEntry`] from `name`, `command`, and `args`.
    #[must_use]
    pub fn new<I, S>(name: impl Into<String>, command: impl Into<String>, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            name: name.into(),
            spec: StdioSpec::new(command, args),
        }
    }

    /// Inserts one environment variable on this entry's [`StdioSpec`].
    #[must_use]
    pub fn with_env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.spec = self.spec.with_env(key, value);
        self
    }

    /// Inserts an `${ENV_VAR}` placeholder reference on this entry's [`StdioSpec`].
    #[must_use]
    pub fn with_env_ref(mut self, key: impl Into<String>) -> Self {
        self.spec = self.spec.with_env_ref(key);
        self
    }

    pub(crate) fn to_storage(&self) -> StorageEntry {
        StorageEntry {
            name: self.name.clone(),
            spec: self.spec.to_storage(),
        }
    }
}

/// Entries read from a client config file by name (`None` represents a non-stdio or disabled entry).
pub type Existing = BTreeMap<String, Option<StdioSpec>>;

pub(crate) fn existing_from_storage(raw: StorageExisting) -> Existing {
    raw.into_iter()
        .map(|(name, spec)| (name, spec.map(StdioSpec::from_storage)))
        .collect()
}

/// Controls how an installation handles an existing conflicting entry of the same name.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum OverwriteMode {
    /// Preserve an existing conflicting entry and report [`Decision::Conflict`].
    #[default]
    Preserve,
    /// Replace an existing conflicting entry with the new specification.
    Overwrite,
}

impl OverwriteMode {
    /// Returns `true` when existing conflicting entries should be replaced.
    #[must_use]
    pub const fn is_overwrite(self) -> bool {
        matches!(self, Self::Overwrite)
    }
}

/// What to do with one entry on install.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Decision {
    /// Nothing of that name is there: add it.
    Add,
    /// A different entry is there and `--force` was given: replace it.
    Replace,
    /// The same entry is there already.
    Unchanged,
    /// A different entry is there and `--force` was not given: leave it.
    Conflict,
}

/// Compares the entry already there (`existing`, `None` when the name is free) with `desired`.
#[must_use]
pub fn decide(
    existing: Option<&Option<LaunchSpec>>,
    desired: &LaunchSpec,
    overwrite: OverwriteMode,
) -> Decision {
    match existing {
        None => Decision::Add,
        Some(Some(spec)) if spec == desired => Decision::Unchanged,
        Some(_) if overwrite.is_overwrite() => Decision::Replace,
        Some(_) => Decision::Conflict,
    }
}
