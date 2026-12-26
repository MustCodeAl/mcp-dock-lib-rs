//! Curated daily-driver imports for `mcp-dock-lib-rs`.
//!
//! ```no_run
//! use mcp_dock_lib_rs::prelude::*;
//!
//! let summary = dock("my-tool", ["mcp"])
//!     .clients(ClientSet::detected())
//!     .env_ref("MY_API_KEY")
//!     .install()?;
//! assert!(summary.is_ok());
//! # Ok::<(), InstallError>(())
//! ```

pub use crate::core::apply::{DockAction, InstallPlan, Scope};
pub use crate::core::client::{Client, ClientCategory};
pub use crate::core::client_set::ClientSet;
pub use crate::core::dockable::{Dockable, ServerDescriptor};
pub use crate::core::entry::{OverwriteMode, ServerEntry, StdioSpec};
pub use crate::core::env::{Env, Os};
pub use crate::core::error::{ErrorReport, InstallError};
pub use crate::core::paths::InstallVerification;
pub use crate::core::protocol::{
    InstallMethod, InstallOptions, Protocol, ServerKind, ServerTarget,
};
pub use crate::core::report::{ClientReport, DockSummary, ReportMode, Status};
pub use crate::dock::{Dock, detected_clients, dock};
pub use crate::health::backup::BackupPolicy;
pub use crate::health::doctor::{AuditReport, DoctorReport, RepairMode, audit_detected};
pub use crate::health::secrets::SecretRef;
pub use crate::storage::atomic::DryRunMode;
pub use crate::{
    dock_audit, dock_entry, dock_install, dock_server, dock_servers, dock_status, dock_targets,
    dock_uninstall, dock_verify,
};
