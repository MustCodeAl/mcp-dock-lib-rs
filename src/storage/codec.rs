//! Layer 0 config-record types, JSON entry layouts, and storage-level outcomes shared by the
//! JSON, TOML, and YAML config drivers without depending on higher `core` modules.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::jsonedit::key_segments;

/// Storage-level error returned when reading or parsing an existing client configuration file.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum StorageError {
    /// Reading or parsing the configuration file failed.
    #[error("{message}")]
    Read {
        /// Human-readable diagnostic describing the read or parse failure.
        message: String,
    },
}

impl StorageError {
    pub(crate) fn read(message: impl Into<String>) -> Self {
        Self::Read {
            message: message.into(),
        }
    }
}

/// Low-level stdio launch record stored in a client config file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct StorageSpec {
    pub(crate) command: String,
    pub(crate) args: Vec<String>,
    pub(crate) env: BTreeMap<String, String>,
}

/// Low-level named server record stored in a client config file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct StorageEntry {
    pub(crate) name: String,
    pub(crate) spec: StorageSpec,
}

/// Existing entries read from a client config file (`None` represents a non-stdio or disabled entry).
pub(crate) type StorageExisting = BTreeMap<String, Option<StorageSpec>>;

/// How one storage upsert resolves against an existing entry.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum StorageStatus {
    Added,
    Replaced,
    Unchanged,
    Conflict,
    Removed,
    Absent,
}

/// Per-entry storage outcome.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct StorageEntryReport {
    pub(crate) name: String,
    pub(crate) status: StorageStatus,
}

/// Dry-run preview item produced by a storage driver.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum StoragePreview {
    Snippet { heading: String, text: String },
}

/// Failure or refusal returned by a storage driver.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum StorageProblem {
    Refused {
        reason: String,
        by_hand: Option<String>,
    },
    Failed(String),
}

impl StorageProblem {
    pub(crate) fn refused(reason: impl Into<String>) -> Self {
        Self::Refused {
            reason: reason.into(),
            by_hand: None,
        }
    }
}

/// How one storage upsert handles an existing conflicting entry.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum ConflictPolicy {
    #[default]
    Preserve,
    Overwrite,
}

/// One storage-level mutation applied to a config file.
#[derive(Clone, Copy, Debug)]
pub(crate) enum StorageOp<'a> {
    Upsert {
        entry: &'a StorageEntry,
        policy: ConflictPolicy,
    },
    Remove {
        name: &'a str,
    },
}

/// Outcome of applying a batch of [`StorageOp`] values.
#[derive(Debug)]
pub(crate) struct StorageApplied {
    pub(crate) reports: Vec<StorageEntryReport>,
    pub(crate) preview: Vec<StoragePreview>,
}

/// Where a JSON-backed client keeps its server map and how each entry is serialized.
#[derive(Clone, Copy, Debug)]
pub struct JsonLayout {
    /// Top-level key (or dot-separated nested key path) holding servers by name.
    pub key: &'static str,
    /// Shape of each server entry object.
    pub kind: LayoutKind,
}

/// Wire shape of a JSON server entry.
#[derive(Clone, Copy, Debug)]
pub enum LayoutKind {
    /// `{ "command": ..., "args": [...], "env": {...} }`, with `"type": "stdio"` when `typed`.
    Plain {
        /// Whether the entry carries `"type": "stdio"`.
        typed: bool,
    },
    /// OpenCode / Kilo: `{ "type": "local", "command": [program, args...], "environment": {...} }`.
    Opencode,
    /// GitHub Copilot CLI: `{ "type": "local", "tools": ["*"], "command": ..., "args": [...], "env": {...} }`.
    Copilot,
}

impl JsonLayout {
    /// Splits `self.key` into nested JSON object path segments.
    #[must_use]
    pub(crate) fn segments(&self) -> Vec<&str> {
        key_segments(self.key)
    }

    /// Serializes a stdio record according to this client layout.
    pub(crate) fn encode_spec(&self, spec: &StorageSpec) -> Value {
        let mut object = Map::new();
        match self.kind {
            LayoutKind::Plain { typed } => {
                if typed {
                    object.insert("type".to_owned(), "stdio".into());
                }
                object.insert("command".to_owned(), spec.command.as_str().into());
                object.insert("args".to_owned(), strings_value(&spec.args));
                if !spec.env.is_empty() {
                    object.insert("env".to_owned(), map_value(&spec.env));
                }
            }
            LayoutKind::Opencode => {
                object.insert("type".to_owned(), "local".into());
                let command = std::iter::once(Value::String(spec.command.clone()))
                    .chain(spec.args.iter().map(|arg| Value::String(arg.clone())))
                    .collect();
                object.insert("command".to_owned(), Value::Array(command));
                if !spec.env.is_empty() {
                    object.insert("environment".to_owned(), map_value(&spec.env));
                }
                object.insert("enabled".to_owned(), true.into());
            }
            LayoutKind::Copilot => {
                object.insert("type".to_owned(), "local".into());
                object.insert("tools".to_owned(), Value::Array(vec![Value::from("*")]));
                object.insert("command".to_owned(), spec.command.as_str().into());
                object.insert("args".to_owned(), strings_value(&spec.args));
                if !spec.env.is_empty() {
                    object.insert("env".to_owned(), map_value(&spec.env));
                }
            }
        }
        Value::Object(object)
    }

    /// Parses a JSON value back into a stdio record, returning `None` for non-stdio or disabled entries.
    pub(crate) fn decode_spec(&self, entry: &Value) -> Option<StorageSpec> {
        let object = entry.as_object()?;
        match self.kind {
            LayoutKind::Plain { .. } => {
                if object
                    .get("type")
                    .is_some_and(|kind| kind.as_str() != Some("stdio"))
                {
                    return None;
                }
                Some(StorageSpec {
                    command: object.get("command")?.as_str()?.to_owned(),
                    args: optional(object.get("args"), strings)?,
                    env: optional(object.get("env"), string_map)?,
                })
            }
            LayoutKind::Opencode => {
                if object
                    .get("type")
                    .is_some_and(|kind| kind.as_str() != Some("local"))
                {
                    return None;
                }
                if object
                    .get("enabled")
                    .is_some_and(|on| on.as_bool() == Some(false))
                {
                    return None;
                }
                let mut command = strings(object.get("command")?)?;
                if command.is_empty() {
                    return None;
                }
                let program = command.remove(0);
                Some(StorageSpec {
                    command: program,
                    args: command,
                    env: optional(object.get("environment"), string_map)?,
                })
            }
            LayoutKind::Copilot => {
                if object
                    .get("type")
                    .is_some_and(|kind| kind.as_str() != Some("local"))
                {
                    return None;
                }
                Some(StorageSpec {
                    command: object.get("command")?.as_str()?.to_owned(),
                    args: optional(object.get("args"), strings)?,
                    env: optional(object.get("env"), string_map)?,
                })
            }
        }
    }
}

fn strings_value(items: &[String]) -> Value {
    Value::Array(items.iter().cloned().map(Value::String).collect())
}

fn map_value(map: &BTreeMap<String, String>) -> Value {
    Value::Object(
        map.iter()
            .map(|(key, value)| (key.clone(), Value::String(value.clone())))
            .collect(),
    )
}

fn strings(value: &Value) -> Option<Vec<String>> {
    value
        .as_array()?
        .iter()
        .map(|item| item.as_str().map(str::to_owned))
        .collect()
}

fn string_map(value: &Value) -> Option<BTreeMap<String, String>> {
    value
        .as_object()?
        .iter()
        .map(|(key, item)| item.as_str().map(|text| (key.clone(), text.to_owned())))
        .collect()
}

fn optional<T: Default>(value: Option<&Value>, read: fn(&Value) -> Option<T>) -> Option<T> {
    match value {
        None => Some(T::default()),
        Some(value) => read(value),
    }
}
