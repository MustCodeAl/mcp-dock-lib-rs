//! Format-preserving TOML config driver (`[mcp_servers.NAME]` tables and `[[mcp_servers]]` arrays)
//! backed by `toml_edit`, preserving comments, key ordering, and unrelated tables.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use toml_edit::{Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, TableLike, value};

use super::atomic::{self, DryRunMode};
use super::codec::{
    StorageApplied, StorageEntry, StorageError, StorageExisting, StorageOp, StoragePreview,
    StorageProblem, StorageSpec,
};
use super::jsonfile::plan_ops;

pub(crate) const KEY: &str = "mcp_servers";

fn load(path: &Path) -> Result<DocumentMut, StorageProblem> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(DocumentMut::new()),
        Err(e) => {
            return Err(StorageProblem::Failed(format!(
                "cannot read {}: {e}",
                path.display()
            )));
        }
    };
    text.parse::<DocumentMut>()
        .map_err(|e| StorageProblem::Refused {
            reason: format!(
                "{} is not valid TOML ({}), so mcp-dock does not rewrite it",
                path.display(),
                e.message()
            ),
            by_hand: None,
        })
}

fn read_args(table: &dyn TableLike) -> Option<Vec<String>> {
    match table.get("args") {
        None => Some(Vec::new()),
        Some(args) => args
            .as_array()?
            .iter()
            .map(|arg| arg.as_str().map(str::to_owned))
            .collect(),
    }
}

fn read_env(table: &dyn TableLike) -> Option<BTreeMap<String, String>> {
    match table.get("env") {
        None => Some(BTreeMap::new()),
        Some(env) => env
            .as_table_like()?
            .iter()
            .map(|(key, item)| item.as_str().map(|text| (key.to_owned(), text.to_owned())))
            .collect(),
    }
}

fn spec_of(item: &Item) -> Option<StorageSpec> {
    let table = item.as_table_like()?;
    if table.get("url").is_some() {
        return None;
    }
    Some(StorageSpec {
        command: table.get("command")?.as_str()?.to_owned(),
        args: read_args(table)?,
        env: read_env(table)?,
    })
}

fn existing_of(doc: &DocumentMut) -> Result<StorageExisting, String> {
    let Some(servers) = doc.get(KEY) else {
        return Ok(StorageExisting::new());
    };
    let table = servers
        .as_table_like()
        .ok_or_else(|| format!("`{KEY}` is not a table"))?;
    Ok(table
        .iter()
        .map(|(name, item)| (name.to_owned(), spec_of(item)))
        .collect())
}

pub(crate) fn read_existing(path: &Path) -> Result<StorageExisting, StorageError> {
    let doc = load(path).map_err(|problem| match problem {
        StorageProblem::Failed(message) => StorageError::read(message),
        StorageProblem::Refused { reason, .. } => StorageError::read(reason),
    })?;
    existing_of(&doc).map_err(|why| StorageError::read(format!("{}: {why:#}", path.display())))
}

fn item_of(spec: &StorageSpec) -> Item {
    let mut table = Table::new();
    table.insert("command", value(spec.command.as_str()));
    let mut args = Array::new();
    for arg in &spec.args {
        args.push(arg.as_str());
    }
    table.insert("args", value(args));
    if !spec.env.is_empty() {
        let mut env = Table::new();
        for (key, text) in &spec.env {
            env.insert(key, value(text.as_str()));
        }
        table.insert("env", Item::Table(env));
    }
    Item::Table(table)
}

pub(crate) fn snippet(entries: &[&StorageEntry]) -> String {
    let mut doc = DocumentMut::new();
    let mut servers = Table::new();
    servers.set_implicit(true);
    for entry in entries {
        servers.insert(&entry.name, item_of(&entry.spec));
    }
    doc.insert(KEY, Item::Table(servers));
    doc.to_string()
}

fn preview_toml_changes(
    path: &Path,
    write: &[&StorageEntry],
    remove: &[&str],
    render_write: fn(&[&StorageEntry]) -> String,
    format_remove: fn(&str) -> String,
) -> Vec<StoragePreview> {
    let mut preview = Vec::new();
    if !write.is_empty() {
        preview.push(StoragePreview::Snippet {
            heading: format!("would write to {}", path.display()),
            text: render_write(write),
        });
    }
    if !remove.is_empty() {
        preview.push(StoragePreview::Snippet {
            heading: format!("would remove from {}", path.display()),
            text: remove
                .iter()
                .map(|name| format_remove(name))
                .collect::<Vec<_>>()
                .join("\n"),
        });
    }
    preview
}

pub(crate) fn apply(
    path: &Path,
    ops: &[StorageOp<'_>],
    mode: DryRunMode,
) -> Result<StorageApplied, StorageProblem> {
    let mut doc = load(path)?;
    let existing = existing_of(&doc).map_err(|why| {
        StorageProblem::refused(format!(
            "{}: {why:#}, so mcp-dock does not rewrite it",
            path.display()
        ))
    })?;
    let (reports, write, remove) = plan_ops(&existing, ops);
    if write.is_empty() && remove.is_empty() {
        return Ok(StorageApplied {
            reports,
            preview: Vec::new(),
        });
    }
    if mode.is_dry_run() {
        let preview = preview_toml_changes(path, &write, &remove, snippet, |name| {
            format!("{KEY}.{name}")
        });
        return Ok(StorageApplied { reports, preview });
    }
    let mut separate = !doc.to_string().trim().is_empty();
    for entry in &write {
        let mut item = item_of(&entry.spec);
        if separate && let Some(table) = item.as_table_mut() {
            table.decor_mut().set_prefix("\n");
        }
        separate = true;
        servers_mut(&mut doc)?.insert(&entry.name, item);
    }
    for name in &remove {
        servers_mut(&mut doc)?.remove(name);
    }
    atomic::replace(path, doc.to_string().as_bytes())
        .map_err(|e| StorageProblem::Failed(format!("cannot write {}: {e:#}", path.display())))?;
    Ok(StorageApplied {
        reports,
        preview: Vec::new(),
    })
}

fn servers_mut(doc: &mut DocumentMut) -> Result<&mut dyn TableLike, StorageProblem> {
    let slot = doc.entry(KEY).or_insert_with(|| {
        let mut table = Table::new();
        table.set_implicit(true);
        Item::Table(table)
    });
    slot.as_table_like_mut()
        .ok_or_else(|| StorageProblem::refused(format!("`{KEY}` is not a table")))
}

fn spec_of_array_table(table: &dyn TableLike) -> Option<StorageSpec> {
    if table
        .get("transport")
        .and_then(|v| v.as_str())
        .is_some_and(|t| t != "stdio")
    {
        return None;
    }
    if table.get("url").is_some() {
        return None;
    }
    Some(StorageSpec {
        command: table.get("command")?.as_str()?.to_owned(),
        args: read_args(table)?,
        env: read_env(table)?,
    })
}

fn existing_array_of(doc: &DocumentMut) -> Result<StorageExisting, String> {
    let Some(servers) = doc.get(KEY) else {
        return Ok(StorageExisting::new());
    };
    let aot = servers
        .as_array_of_tables()
        .ok_or_else(|| format!("`{KEY}` is not an array of tables"))?;
    let mut existing = StorageExisting::new();
    for table in aot {
        let Some(name) = table.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        existing.insert(name.to_owned(), spec_of_array_table(table));
    }
    Ok(existing)
}

pub(crate) fn read_existing_array(path: &Path) -> Result<StorageExisting, StorageError> {
    let doc = load(path).map_err(|problem| match problem {
        StorageProblem::Failed(message) => StorageError::read(message),
        StorageProblem::Refused { reason, .. } => StorageError::read(reason),
    })?;
    existing_array_of(&doc)
        .map_err(|why| StorageError::read(format!("{}: {why:#}", path.display())))
}

fn array_table_of(name: &str, spec: &StorageSpec) -> Table {
    let mut table = Table::new();
    table.insert("name", value(name));
    table.insert("transport", value("stdio"));
    table.insert("command", value(spec.command.as_str()));
    let mut args = Array::new();
    for arg in &spec.args {
        args.push(arg.as_str());
    }
    table.insert("args", value(args));
    if !spec.env.is_empty() {
        let mut env = InlineTable::new();
        for (key, text) in &spec.env {
            env.insert(key, text.as_str().into());
        }
        table.insert("env", value(env));
    }
    table
}

pub(crate) fn snippet_array(entries: &[&StorageEntry]) -> String {
    let mut doc = DocumentMut::new();
    let mut aot = ArrayOfTables::new();
    for entry in entries {
        aot.push(array_table_of(&entry.name, &entry.spec));
    }
    doc.insert(KEY, Item::ArrayOfTables(aot));
    doc.to_string()
}

pub(crate) fn apply_array(
    path: &Path,
    ops: &[StorageOp<'_>],
    mode: DryRunMode,
) -> Result<StorageApplied, StorageProblem> {
    let mut doc = load(path)?;
    let existing = existing_array_of(&doc).map_err(|why| {
        StorageProblem::refused(format!(
            "{}: {why:#}, so mcp-dock does not rewrite it",
            path.display()
        ))
    })?;
    let (reports, write, remove) = plan_ops(&existing, ops);
    if write.is_empty() && remove.is_empty() {
        return Ok(StorageApplied {
            reports,
            preview: Vec::new(),
        });
    }
    if mode.is_dry_run() {
        let preview = preview_toml_changes(path, &write, &remove, snippet_array, |name| {
            format!("[[{KEY}]] name = \"{name}\"")
        });
        return Ok(StorageApplied { reports, preview });
    }
    let aot = array_servers_mut(&mut doc)?;
    upsert_array_tables(aot, &write);
    remove_array_tables(aot, &remove);
    if aot.is_empty() {
        doc.remove(KEY);
    }
    atomic::replace(path, doc.to_string().as_bytes())
        .map_err(|e| StorageProblem::Failed(format!("cannot write {}: {e:#}", path.display())))?;
    Ok(StorageApplied {
        reports,
        preview: Vec::new(),
    })
}

fn upsert_array_tables(aot: &mut ArrayOfTables, write: &[&StorageEntry]) {
    for entry in write {
        let new_table = array_table_of(&entry.name, &entry.spec);
        let pos = aot
            .iter()
            .position(|t| t.get("name").and_then(|v| v.as_str()) == Some(entry.name.as_str()));
        if let Some(idx) = pos {
            if let Some(slot) = aot.get_mut(idx) {
                *slot = new_table;
            }
        } else {
            aot.push(new_table);
        }
    }
}

fn remove_array_tables(aot: &mut ArrayOfTables, remove: &[&str]) {
    if !remove.is_empty() {
        aot.retain(|t| {
            t.get("name")
                .and_then(|v| v.as_str())
                .is_none_or(|n| !remove.contains(&n))
        });
    }
}

fn array_servers_mut(doc: &mut DocumentMut) -> Result<&mut ArrayOfTables, StorageProblem> {
    let slot = doc
        .entry(KEY)
        .or_insert_with(|| Item::ArrayOfTables(ArrayOfTables::new()));
    slot.as_array_of_tables_mut()
        .ok_or_else(|| StorageProblem::refused(format!("`{KEY}` is not an array of tables")))
}
