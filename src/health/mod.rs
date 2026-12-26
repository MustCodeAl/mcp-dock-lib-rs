//! Layer 2: security validation, secret management, atomic backups/upgrades, zero-config audits,
//! doctor diagnosis/repair, tool integrity fingerprinting, diagnostics bundles, and structured logging.

pub mod backup;
pub mod diagnostics;
pub mod doctor;
pub(crate) mod doctor_audit;
pub mod integrity;
pub mod logging;
pub mod secrets;
pub mod security;

pub use backup::{
    BackupInfo, BackupPolicy, BinaryInstallMethod, backup_config, detect_binary_install_method,
    list_backups, restore_backup, upgrade_registered_entries,
};
pub use diagnostics::{ClientDiagnostic, DiagnosticsBundle, collect_diagnostics};
pub use doctor::{
    AuditIssue, AuditIssueCode, AuditReport, DoctorFinding, DoctorIssueKind, DoctorReport,
    DoctorSeverity, IssueSeverity, RepairMode, audit_all_clients, audit_detected, diagnose,
    doctor_fix,
};
pub use integrity::{
    ServerTokenBudget, ToolDescriptor, ToolFingerprint, ToolIntegrityDrift, compare_tool_snapshots,
    estimate_server_budget, estimate_tool_tokens, fingerprint_tool,
};
pub use logging::{
    DockEvent, EventSink, JsonlFileSink, LogLevel, MemorySink, NoopSink, TracingSink,
};
pub use secrets::{
    SecretRef, audit_env_secrets, resolve_secret, store_keychain_secret, write_secret_file,
};
pub use security::{
    escape_quoted_scalar, inspect_npx_args, is_insecure_remote_url, is_shell_wrapper,
    looks_like_secret_value, redact_secrets, validate_endpoint_url, validate_env_var_name,
    validate_header, validate_safe_name,
};
