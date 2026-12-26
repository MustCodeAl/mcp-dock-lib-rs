//! Remote JSON entry writer used by [`crate::core::protocol::install_target`].

use std::path::Path;

use serde_json::{Map, Value, json};

use crate::core::error::InstallError;
use crate::core::report::{ClientReport, EntryReport, Problem, Status};
use crate::storage::atomic;
use crate::storage::jsonedit::key_segments;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RemoteConflictPolicy {
    Preserve,
    Replace,
}

pub(crate) fn write_remote_json(
    path: &Path,
    key: &str,
    name: &str,
    entry_val: Value,
    conflict_policy: RemoteConflictPolicy,
    report: &mut ClientReport,
) -> Result<(), InstallError> {
    let mut doc: Value = if path.exists() {
        let raw = std::fs::read_to_string(path).map_err(|source| InstallError::Io {
            path: Some(path.to_path_buf()),
            context: "cannot read client config".to_owned(),
            source,
        })?;
        if atomic::has_comments(&raw) {
            report.problem = Some(Problem::Refused {
                reason: format!(
                    "{} contains comments, so mcp-dock does not rewrite it",
                    path.display()
                ),
                by_hand: None,
            });
            return Ok(());
        }
        serde_json::from_str(&raw).map_err(|source| InstallError::External {
            context: format!("invalid JSON in {}", path.display()),
            source: Box::new(source),
        })?
    } else {
        json!({})
    };

    let segments = key_segments(key);
    let mut cursor = &mut doc;
    for seg in segments {
        let obj = cursor.as_object_mut().ok_or_else(|| {
            InstallError::ConfigRead(format!("expected JSON object in {}", path.display()))
        })?;
        cursor = obj
            .entry(seg.to_owned())
            .or_insert_with(|| Value::Object(Map::new()));
    }
    let servers = cursor.as_object_mut().ok_or_else(|| {
        InstallError::ConfigRead(format!("expected `{key}` object in {}", path.display()))
    })?;

    let status = match servers.get(name) {
        None => {
            servers.insert(name.to_owned(), entry_val);
            Status::Added
        }
        Some(existing) if existing == &entry_val => Status::Unchanged,
        Some(_) if conflict_policy == RemoteConflictPolicy::Replace => {
            servers.insert(name.to_owned(), entry_val);
            Status::Replaced
        }
        Some(_) => Status::Conflict,
    };

    if matches!(status, Status::Added | Status::Replaced) {
        let rendered =
            serde_json::to_string_pretty(&doc).map_err(|source| InstallError::External {
                context: "cannot serialize client JSON".to_owned(),
                source: Box::new(source),
            })?;
        atomic::replace(path, format!("{rendered}\n").as_bytes()).map_err(|source| {
            InstallError::Io {
                path: Some(path.to_path_buf()),
                context: "cannot write client config".to_owned(),
                source,
            }
        })?;
    }
    report.entries.push(EntryReport {
        name: name.to_owned(),
        status,
    });
    Ok(())
}
