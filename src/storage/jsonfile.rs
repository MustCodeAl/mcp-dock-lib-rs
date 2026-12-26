//! Format-preserving JSON config driver: updates only targeted server keys while preserving
//! existing keys, ordering, indentation, BOM, and trailing newlines.
//!
//! Files containing JSONC comments (`//` or `/* */`) are never rewritten silently; instead the
//! caller receives a [`StorageProblem::Refused`] containing a ready-to-merge snippet.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use serde_json::{Map, Value};

use super::atomic::{self, DryRunMode};
use super::codec::{
    ConflictPolicy, JsonLayout, StorageApplied, StorageEntry, StorageEntryReport, StorageError,
    StorageExisting, StorageOp, StoragePreview, StorageProblem, StorageSpec, StorageStatus,
};
use super::jsonedit;

/// Why a JSON config file could not be loaded.
#[derive(Debug)]
enum LoadError {
    Io(String),
    Unreadable(String),
}

/// Parsed JSON config file alongside its original text and formatting metadata.
#[derive(Debug)]
struct Doc {
    root: Map<String, Value>,
    body: String,
    unit: String,
    bom: bool,
}

impl Doc {
    fn empty() -> Self {
        Self {
            root: Map::new(),
            body: String::new(),
            unit: "  ".to_owned(),
            bom: false,
        }
    }

    fn load(path: &Path) -> Result<Self, LoadError> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::empty()),
            Err(e) => {
                return Err(LoadError::Io(format!(
                    "cannot read {}: {e}",
                    path.display()
                )));
            }
        };
        let text = match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(error) => {
                return Err(LoadError::Unreadable(format!(
                    "is not valid UTF-8: {error}"
                )));
            }
        };
        let (bom, body) = match text.strip_prefix('\u{feff}') {
            Some(rest) => (true, rest),
            None => (false, text.as_str()),
        };
        if body.trim().is_empty() {
            return Ok(Self {
                bom,
                ..Self::empty()
            });
        }
        if atomic::has_comments(body) {
            return Err(LoadError::Unreadable("has comments (JSONC)".to_owned()));
        }
        let value: Value = serde_json::from_str(body).map_err(|e| {
            LoadError::Unreadable(format!(
                "is not valid JSON ({e:#}); a trailing comma does that"
            ))
        })?;
        let Value::Object(root) = value else {
            return Err(LoadError::Unreadable(
                "does not hold a JSON object".to_owned(),
            ));
        };
        Ok(Self {
            root,
            body: body.to_owned(),
            unit: atomic::detect_indent(body),
            bom,
        })
    }

    fn existing(&self, layout: &JsonLayout) -> Result<StorageExisting, LoadError> {
        let mut current = &self.root;
        let segments = layout.segments();
        for (idx, seg) in segments.iter().enumerate() {
            match current.get(*seg) {
                None => return Ok(StorageExisting::new()),
                Some(Value::Object(obj)) => {
                    if idx + 1 == segments.len() {
                        return Ok(obj
                            .iter()
                            .map(|(name, entry)| (name.clone(), layout.decode_spec(entry)))
                            .collect());
                    }
                    current = obj;
                }
                Some(_) => {
                    return Err(LoadError::Unreadable(format!(
                        "has `{}` set to something other than an object",
                        layout.key
                    )));
                }
            }
        }
        Ok(StorageExisting::new())
    }

    fn updated(
        &self,
        layout: &JsonLayout,
        write: &[&StorageEntry],
        remove: &[&str],
    ) -> Option<String> {
        let body = if self.body.trim().is_empty() {
            render_fresh_document(layout, write, &self.unit)
        } else {
            apply_surgical_edits(&self.body, layout, write, remove, &self.unit)?
        };
        if !self.holds_exactly(&body, layout, write, remove) {
            return None;
        }
        Some(if self.bom {
            format!("\u{feff}{body}")
        } else {
            body
        })
    }

    fn holds_exactly(
        &self,
        body: &str,
        layout: &JsonLayout,
        write: &[&StorageEntry],
        remove: &[&str],
    ) -> bool {
        let Ok(Value::Object(mut after)) = serde_json::from_str::<Value>(body) else {
            return false;
        };
        let mut before = self.root.clone();
        let segments = layout.segments();
        let Ok(mut expected) = take_nested_object(&mut before, &segments) else {
            return false;
        };
        let Ok(found) = take_nested_object(&mut after, &segments) else {
            return false;
        };
        for entry in write {
            expected.insert(entry.name.clone(), layout.encode_spec(&entry.spec));
        }
        for name in remove {
            expected.remove(*name);
        }
        before == after && expected == found
    }
}

fn render_fresh_document(layout: &JsonLayout, write: &[&StorageEntry], unit: &str) -> String {
    let servers: Map<String, Value> = write
        .iter()
        .map(|entry| (entry.name.clone(), layout.encode_spec(&entry.spec)))
        .collect();
    let mut val = Value::Object(servers);
    for seg in layout.segments().iter().rev() {
        let mut wrapper = Map::new();
        wrapper.insert((*seg).to_owned(), val);
        val = Value::Object(wrapper);
    }
    let mut text = jsonedit::pretty(&val, unit);
    text.push('\n');
    text
}

fn apply_surgical_edits(
    initial: &str,
    layout: &JsonLayout,
    write: &[&StorageEntry],
    remove: &[&str],
    unit: &str,
) -> Option<String> {
    let mut body = initial.to_owned();
    for entry in write {
        let value = layout.encode_spec(&entry.spec);
        body = jsonedit::upsert(&body, layout.key, &entry.name, &value, unit)?;
    }
    for name in remove {
        body = jsonedit::remove(&body, layout.key, name)?;
    }
    Some(body)
}

fn take_nested_object(
    root: &mut Map<String, Value>,
    segments: &[&str],
) -> Result<Map<String, Value>, ()> {
    let Some((first, rest)) = segments.split_first() else {
        return Err(());
    };
    if rest.is_empty() {
        return match root.remove(*first) {
            None => Ok(Map::new()),
            Some(Value::Object(obj)) => Ok(obj),
            Some(_) => Err(()),
        };
    }
    let Some(val) = root.get_mut(*first) else {
        return Ok(Map::new());
    };
    let Value::Object(child) = val else {
        return Err(());
    };
    let result = take_nested_object(child, rest)?;
    if child.is_empty() {
        root.remove(*first);
    }
    Ok(result)
}

pub(crate) fn read_existing(
    path: &Path,
    layout: &JsonLayout,
) -> Result<StorageExisting, StorageError> {
    let describe = |error: LoadError| {
        let message = match error {
            LoadError::Io(message) => message,
            LoadError::Unreadable(why) => format!("{} {why}", path.display()),
        };
        StorageError::read(message)
    };
    Doc::load(path)
        .and_then(|doc| doc.existing(layout))
        .map_err(describe)
}

fn decide_status(
    existing: Option<&Option<StorageSpec>>,
    desired: &StorageSpec,
    policy: ConflictPolicy,
) -> StorageStatus {
    match existing {
        None => StorageStatus::Added,
        Some(Some(spec)) if spec == desired => StorageStatus::Unchanged,
        Some(_) if policy == ConflictPolicy::Overwrite => StorageStatus::Replaced,
        Some(_) => StorageStatus::Conflict,
    }
}

fn plan_upsert<'a>(
    existing: &StorageExisting,
    entry: &'a StorageEntry,
    policy: ConflictPolicy,
    write: &mut Vec<&'a StorageEntry>,
) -> StorageEntryReport {
    let status = decide_status(existing.get(&entry.name), &entry.spec, policy);
    if matches!(status, StorageStatus::Added | StorageStatus::Replaced) {
        write.push(entry);
    }
    StorageEntryReport {
        name: entry.name.clone(),
        status,
    }
}

fn plan_remove<'a>(
    existing: &StorageExisting,
    name: &'a str,
    remove: &mut Vec<&'a str>,
) -> StorageEntryReport {
    let status = if existing.contains_key(name) {
        remove.push(name);
        StorageStatus::Removed
    } else {
        StorageStatus::Absent
    };
    StorageEntryReport {
        name: name.to_owned(),
        status,
    }
}

pub(crate) fn plan_ops<'a>(
    existing: &StorageExisting,
    ops: &[StorageOp<'a>],
) -> (Vec<StorageEntryReport>, Vec<&'a StorageEntry>, Vec<&'a str>) {
    let mut reports = Vec::with_capacity(ops.len());
    let mut write = Vec::new();
    let mut remove = Vec::new();
    for op in ops {
        let report = match *op {
            StorageOp::Upsert { entry, policy } => plan_upsert(existing, entry, policy, &mut write),
            StorageOp::Remove { name } => plan_remove(existing, name, &mut remove),
        };
        reports.push(report);
    }
    (reports, write, remove)
}

fn preview_json_changes(
    path: &Path,
    layout: &JsonLayout,
    write: &[&StorageEntry],
    remove: &[&str],
) -> Vec<StoragePreview> {
    let mut preview = Vec::new();
    if !write.is_empty() {
        preview.push(StoragePreview::Snippet {
            heading: format!("would write to {}", path.display()),
            text: snippet(layout, write),
        });
    }
    if !remove.is_empty() {
        preview.push(StoragePreview::Snippet {
            heading: format!("would remove from {}", path.display()),
            text: remove
                .iter()
                .map(|name| format!("{}: {name}", layout.key))
                .collect::<Vec<_>>()
                .join("\n"),
        });
    }
    preview
}

pub(crate) fn apply(
    path: &Path,
    layout: &JsonLayout,
    ops: &[StorageOp<'_>],
    mode: DryRunMode,
) -> Result<StorageApplied, StorageProblem> {
    let doc = Doc::load(path).map_err(|e| problem(e, path, layout, ops))?;
    let existing = doc
        .existing(layout)
        .map_err(|e| problem(e, path, layout, ops))?;
    let (reports, write, remove) = plan_ops(&existing, ops);
    if write.is_empty() && remove.is_empty() {
        return Ok(StorageApplied {
            reports,
            preview: Vec::new(),
        });
    }
    if mode.is_dry_run() {
        return Ok(StorageApplied {
            reports,
            preview: preview_json_changes(path, layout, &write, &remove),
        });
    }
    let text = doc.updated(layout, &write, &remove).ok_or_else(|| {
        StorageProblem::Failed(format!(
            "could not edit {} with certainty, so it was left as it was",
            path.display()
        ))
    })?;
    atomic::replace(path, text.as_bytes())
        .map_err(|e| StorageProblem::Failed(format!("cannot write {}: {e:#}", path.display())))?;
    Ok(StorageApplied {
        reports,
        preview: Vec::new(),
    })
}

pub(crate) fn snippet(layout: &JsonLayout, entries: &[&StorageEntry]) -> String {
    let servers: Map<String, Value> = entries
        .iter()
        .map(|entry| (entry.name.clone(), layout.encode_spec(&entry.spec)))
        .collect();
    let mut val = Value::Object(servers);
    for seg in layout.segments().iter().rev() {
        let mut wrapper = Map::new();
        wrapper.insert((*seg).to_owned(), val);
        val = Value::Object(wrapper);
    }
    jsonedit::pretty(&val, "  ")
}

fn problem(
    error: LoadError,
    path: &Path,
    layout: &JsonLayout,
    ops: &[StorageOp<'_>],
) -> StorageProblem {
    match error {
        LoadError::Io(message) => StorageProblem::Failed(message),
        LoadError::Unreadable(why) => {
            let adds: Vec<&StorageEntry> = ops
                .iter()
                .filter_map(|op| match *op {
                    StorageOp::Upsert { entry, .. } => Some(entry),
                    StorageOp::Remove { .. } => None,
                })
                .collect();
            let removes: Vec<&str> = ops
                .iter()
                .filter_map(|op| match *op {
                    StorageOp::Remove { name } => Some(name),
                    StorageOp::Upsert { .. } => None,
                })
                .collect();
            let by_hand = if adds.is_empty() {
                format!(
                    "remove {} from `{}` in {}",
                    removes.join(", "),
                    layout.key,
                    path.display()
                )
            } else {
                format!(
                    "add this to {} (merge it into what is there):\n{}",
                    path.display(),
                    snippet(layout, &adds)
                )
            };
            StorageProblem::Refused {
                reason: format!("{} {why}, so mcp-dock does not rewrite it", path.display()),
                by_hand: Some(by_hand),
            }
        }
    }
}
