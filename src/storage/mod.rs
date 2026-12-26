//! Layer 0: atomic config persistence, secret redaction, input validation primitives, and
//! format-preserving JSON/TOML/YAML configuration drivers.
//!
//! This module sits at the base of `mcp-dock-lib-rs` and has zero dependencies on higher crate
//! layers (`core`, `health`, `ecosystem`, `dock`, `adapters`).

pub mod atomic;
pub(crate) mod codec;
pub(crate) mod jsonedit;
pub(crate) mod jsonfile;
pub(crate) mod redact;
pub(crate) mod tomlfile;
pub(crate) mod yamlfile;

pub use atomic::{BACKUP_SUFFIX, DryRunMode, backup_path};
pub use codec::{JsonLayout, LayoutKind, StorageError};
pub use redact::ValidationError;
pub use yamlfile::YamlSchema;
