//! Format-preserving YAML config driver (Hermes `mcp_servers:` and Block Goose `extensions:`)
//! without external YAML dependencies, keeping comments, key order, and unrelated sections intact.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use super::atomic::{self, DryRunMode};
use super::codec::{
    StorageApplied, StorageEntry, StorageError, StorageExisting, StorageOp, StoragePreview,
    StorageProblem, StorageSpec,
};
use super::jsonfile::plan_ops;
use super::tomlfile::KEY;

/// YAML config layout supported by the YAML storage driver.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum YamlSchema {
    /// Hermes: top-level `mcp_servers:` with `command`, `args`, `env`.
    #[default]
    Hermes,
    /// Block Goose: top-level `extensions:` with `name`, `enabled`, `type: stdio`, `cmd`, `args`, `envs`.
    Goose,
}

impl YamlSchema {
    const fn section_key(self) -> &'static str {
        match self {
            Self::Hermes => KEY,
            Self::Goose => "extensions",
        }
    }
}

#[derive(Debug)]
struct ServerBlock {
    name: String,
    start_line: usize,
    end_line: usize,
    spec: Option<StorageSpec>,
}

#[derive(Debug)]
struct ParsedDoc {
    lines: Vec<String>,
    trailing_newline: bool,
    section_line: Option<usize>,
    section_end: usize,
    indent: usize,
    servers: Vec<ServerBlock>,
}

#[derive(Default)]
struct QuoteState {
    in_single: bool,
    in_double: bool,
    escaped: bool,
}

impl QuoteState {
    /// Advances the quote state for `byte`, returning `true` when `byte` is outside any string.
    fn step(&mut self, byte: u8) -> bool {
        if self.escaped {
            self.escaped = false;
            return false;
        }
        if self.in_double && byte == b'\\' {
            self.escaped = true;
            return false;
        }
        if byte == b'\'' && !self.in_double {
            self.in_single = !self.in_single;
            return false;
        }
        if byte == b'"' && !self.in_single {
            self.in_double = !self.in_double;
            return false;
        }
        !self.in_single && !self.in_double
    }
}

fn load_text(path: &Path) -> Result<Option<String>, StorageProblem> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(StorageProblem::Failed(format!(
            "cannot read {}: {e}",
            path.display()
        ))),
    }
}

fn leading_spaces(line: &str) -> Option<usize> {
    let mut count = 0;
    for &b in line.as_bytes() {
        if b == b' ' {
            count += 1;
        } else if b == b'\t' {
            return None;
        } else {
            break;
        }
    }
    Some(count)
}

fn is_blank_or_comment(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.is_empty() || trimmed.starts_with('#')
}

fn strip_inline_comment(raw: &str) -> &str {
    let bytes = raw.as_bytes();
    let mut state = QuoteState::default();
    for (i, &b) in bytes.iter().enumerate() {
        if state.step(b) && b == b'#' && (i == 0 || bytes[i - 1].is_ascii_whitespace()) {
            return raw[..i].trim_end();
        }
    }
    raw.trim_end()
}

fn split_key_value(trimmed: &str) -> Option<(String, &str)> {
    let mut state = QuoteState::default();
    for (i, &b) in trimmed.as_bytes().iter().enumerate() {
        if state.step(b) && b == b':' {
            let after = &trimmed[i + 1..];
            if after.is_empty() || after.starts_with(' ') || after.starts_with('\t') {
                let key = unquote_scalar(trimmed[..i].trim())?;
                return Some((key, after.trim()));
            }
        }
    }
    None
}

fn unquote_scalar(raw: &str) -> Option<String> {
    let val = strip_inline_comment(raw).trim();
    if let Some(inner) = val.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
        return Some(inner.replace("''", "'"));
    }
    if let Some(inner) = val.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        return unescape_double_quoted(inner);
    }
    Some(val.to_owned())
}

fn unescape_double_quoted(inner: &str) -> Option<String> {
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next()? {
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            '\\' => out.push('\\'),
            '"' => out.push('"'),
            other => out.push(other),
        }
    }
    Some(out)
}

fn parse_flow_list(raw: &str) -> Option<Vec<String>> {
    let val = strip_inline_comment(raw).trim();
    let inner = val.strip_prefix('[')?.strip_suffix(']')?.trim();
    if inner.is_empty() {
        return Some(Vec::new());
    }
    let mut items = Vec::new();
    let mut start = 0;
    let mut state = QuoteState::default();
    for (i, b) in inner.bytes().enumerate() {
        if state.step(b) && b == b',' {
            items.push(unquote_scalar(inner[start..i].trim())?);
            start = i + 1;
        }
    }
    let tail = inner[start..].trim();
    if !tail.is_empty() {
        items.push(unquote_scalar(tail)?);
    }
    Some(items)
}

fn parse_block_args(
    lines: &[String],
    cursor: &mut usize,
    indent: usize,
    rest_clean: &str,
) -> Option<Vec<String>> {
    if !rest_clean.is_empty() {
        *cursor += 1;
        return parse_flow_list(rest_clean);
    }
    let mut args = Vec::new();
    *cursor += 1;
    while *cursor < lines.len() {
        let sub = &lines[*cursor];
        if is_blank_or_comment(sub) {
            *cursor += 1;
            continue;
        }
        if leading_spaces(sub)? <= indent {
            break;
        }
        let item = sub.trim_start().strip_prefix("- ")?;
        args.push(unquote_scalar(item.trim())?);
        *cursor += 1;
    }
    Some(args)
}

fn parse_block_env(
    lines: &[String],
    cursor: &mut usize,
    indent: usize,
    rest_clean: &str,
) -> Option<BTreeMap<String, String>> {
    if !rest_clean.is_empty() {
        *cursor += 1;
        return (rest_clean == "{}").then(BTreeMap::new);
    }
    let mut env = BTreeMap::new();
    *cursor += 1;
    while *cursor < lines.len() {
        let sub = &lines[*cursor];
        if is_blank_or_comment(sub) {
            *cursor += 1;
            continue;
        }
        if leading_spaces(sub)? <= indent {
            break;
        }
        let (env_k, env_v) = split_key_value(sub.trim_start())?;
        env.insert(env_k, unquote_scalar(env_v)?);
        *cursor += 1;
    }
    Some(env)
}

fn parse_server_block(lines: &[String], base_indent: usize) -> Option<StorageSpec> {
    let mut command: Option<String> = None;
    let mut args: Vec<String> = Vec::new();
    let mut env: BTreeMap<String, String> = BTreeMap::new();
    let mut i = 0;
    while i < lines.len() {
        let line = &lines[i];
        if is_blank_or_comment(line) {
            i += 1;
            continue;
        }
        let indent = leading_spaces(line)?;
        if indent <= base_indent {
            i += 1;
            continue;
        }
        let (key, rest) = split_key_value(line.trim_start())?;
        let rest_clean = strip_inline_comment(rest).trim();
        match key.as_str() {
            "url" | "uri" => return None,
            "command" | "cmd" => {
                command = (!rest_clean.is_empty())
                    .then(|| unquote_scalar(rest_clean))
                    .flatten();
                command.as_ref()?;
                i += 1;
            }
            "args" => args = parse_block_args(lines, &mut i, indent, rest_clean)?,
            "env" | "envs" => env = parse_block_env(lines, &mut i, indent, rest_clean)?,
            _ => i += 1,
        }
    }
    Some(StorageSpec {
        command: command?,
        args,
        env,
    })
}

fn find_section_line(lines: &[String], section_key: &str) -> Result<Option<usize>, StorageError> {
    for (idx, line) in lines.iter().enumerate() {
        if is_blank_or_comment(line) {
            continue;
        }
        let indent = leading_spaces(line)
            .ok_or_else(|| StorageError::read("config.yaml contains tab indentation"))?;
        if indent == 0
            && let Some((key, rest)) = split_key_value(line)
            && key == section_key
        {
            let clean = strip_inline_comment(rest).trim();
            if !clean.is_empty() && clean != "{}" {
                return Err(StorageError::read(format!(
                    "config.yaml: `{section_key}` is not a mapping"
                )));
            }
            return Ok(Some(idx));
        }
    }
    Ok(None)
}

fn find_section_end(lines: &[String], sec_idx: usize) -> Result<usize, StorageError> {
    for (idx, line) in lines.iter().enumerate().skip(sec_idx + 1) {
        if is_blank_or_comment(line) {
            continue;
        }
        let indent = leading_spaces(line)
            .ok_or_else(|| StorageError::read("config.yaml contains tab indentation"))?;
        if indent == 0 {
            return Ok(idx);
        }
    }
    Ok(lines.len())
}

fn collect_server_starts(
    lines: &[String],
    sec_idx: usize,
    section_end: usize,
    section_key: &str,
) -> Result<(usize, Vec<(usize, String)>), StorageError> {
    let mut child_indent: Option<usize> = None;
    let mut starts: Vec<(usize, String)> = Vec::new();
    for (idx, line) in lines.iter().enumerate().take(section_end).skip(sec_idx + 1) {
        if is_blank_or_comment(line) {
            continue;
        }
        let indent = leading_spaces(line)
            .ok_or_else(|| StorageError::read("config.yaml contains tab indentation"))?;
        let base = *child_indent.get_or_insert(indent);
        if indent == base {
            let (name, _) = split_key_value(line.trim_start()).ok_or_else(|| {
                StorageError::read(format!(
                    "config.yaml: invalid YAML entry under `{section_key}`"
                ))
            })?;
            starts.push((idx, name));
        }
    }
    Ok((child_indent.unwrap_or(2), starts))
}

fn build_server_blocks(
    lines: &[String],
    starts: &[(usize, String)],
    section_end: usize,
    indent: usize,
) -> Vec<ServerBlock> {
    starts
        .iter()
        .enumerate()
        .map(|(pos, (start, name))| {
            let mut end = starts.get(pos + 1).map_or(section_end, |(next, _)| *next);
            while end > *start + 1 && is_blank_or_comment(&lines[end - 1]) {
                end -= 1;
            }
            let spec = parse_server_block(&lines[*start + 1..end], indent);
            ServerBlock {
                name: name.clone(),
                start_line: *start,
                end_line: end,
                spec,
            }
        })
        .collect()
}

fn parse_doc(text: &str, schema: YamlSchema) -> Result<ParsedDoc, StorageError> {
    let section_key = schema.section_key();
    let trailing_newline = text.ends_with('\n');
    let lines: Vec<String> = if text.is_empty() {
        Vec::new()
    } else {
        text.lines().map(str::to_owned).collect()
    };
    let Some(sec_idx) = find_section_line(&lines, section_key)? else {
        return Ok(ParsedDoc {
            lines,
            trailing_newline,
            section_line: None,
            section_end: 0,
            indent: 2,
            servers: Vec::new(),
        });
    };
    let section_end = find_section_end(&lines, sec_idx)?;
    let (indent, starts) = collect_server_starts(&lines, sec_idx, section_end, section_key)?;
    let servers = build_server_blocks(&lines, &starts, section_end, indent);
    Ok(ParsedDoc {
        lines,
        trailing_newline,
        section_line: Some(sec_idx),
        section_end,
        indent,
        servers,
    })
}

fn quote_yaml(value: &str) -> String {
    let needs_quote = value.is_empty()
        || value.starts_with(' ')
        || value.ends_with(' ')
        || matches!(
            value,
            "true" | "false" | "null" | "~" | "yes" | "no" | "on" | "off"
        )
        || value.bytes().any(|b| {
            matches!(
                b,
                b':' | b'#'
                    | b'['
                    | b']'
                    | b'{'
                    | b'}'
                    | b','
                    | b'&'
                    | b'*'
                    | b'!'
                    | b'|'
                    | b'>'
                    | b'\''
                    | b'"'
                    | b'%'
                    | b'@'
                    | b'`'
                    | b'\n'
                    | b'\r'
                    | b'\t'
            )
        });
    if !needs_quote {
        return value.to_owned();
    }
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

fn push_args_and_env(
    out: &mut Vec<String>,
    spec: &StorageSpec,
    inner: &str,
    item: &str,
    env_key: &str,
) {
    if spec.args.is_empty() {
        out.push(format!("{inner}args: []"));
    } else {
        out.push(format!("{inner}args:"));
        for arg in &spec.args {
            out.push(format!("{item}- {}", quote_yaml(arg)));
        }
    }
    if !spec.env.is_empty() {
        out.push(format!("{inner}{env_key}:"));
        for (k, v) in &spec.env {
            out.push(format!("{item}{}: {}", quote_yaml(k), quote_yaml(v)));
        }
    }
}

fn render_entry(entry: &StorageEntry, base_indent: usize, schema: YamlSchema) -> Vec<String> {
    let pad = " ".repeat(base_indent);
    let inner = " ".repeat(base_indent + 2);
    let item = " ".repeat(base_indent + 4);
    let mut out = vec![format!("{pad}{}:", quote_yaml(&entry.name))];
    match schema {
        YamlSchema::Hermes => {
            out.push(format!(
                "{inner}command: {}",
                quote_yaml(&entry.spec.command)
            ));
            push_args_and_env(&mut out, &entry.spec, &inner, &item, "env");
        }
        YamlSchema::Goose => {
            out.push(format!("{inner}name: {}", quote_yaml(&entry.name)));
            out.push(format!("{inner}enabled: true"));
            out.push(format!("{inner}type: stdio"));
            out.push(format!("{inner}cmd: {}", quote_yaml(&entry.spec.command)));
            push_args_and_env(&mut out, &entry.spec, &inner, &item, "envs");
        }
    }
    out
}

pub(crate) fn snippet_with(entries: &[&StorageEntry], schema: YamlSchema) -> String {
    let mut lines = vec![format!("{}:", schema.section_key())];
    for entry in entries {
        lines.extend(render_entry(entry, 2, schema));
    }
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

pub(crate) fn read_existing_with(
    path: &Path,
    schema: YamlSchema,
) -> Result<StorageExisting, StorageError> {
    let Some(text) = load_text(path).map_err(|p| match p {
        StorageProblem::Failed(msg) => StorageError::read(msg),
        StorageProblem::Refused { reason, .. } => StorageError::read(reason),
    })?
    else {
        return Ok(StorageExisting::new());
    };
    let parsed = parse_doc(&text, schema)
        .map_err(|why| StorageError::read(format!("{}: {why:#}", path.display())))?;
    Ok(parsed
        .servers
        .into_iter()
        .map(|s| (s.name, s.spec))
        .collect())
}

pub(crate) fn read_existing(path: &Path) -> Result<StorageExisting, StorageError> {
    read_existing_with(path, YamlSchema::Hermes)
}

fn preview_yaml_changes(
    path: &Path,
    write: &[&StorageEntry],
    remove: &[&str],
    schema: YamlSchema,
) -> Vec<StoragePreview> {
    let section_key = schema.section_key();
    let mut preview = Vec::new();
    if !write.is_empty() {
        preview.push(StoragePreview::Snippet {
            heading: format!("would write to {}", path.display()),
            text: snippet_with(write, schema),
        });
    }
    if !remove.is_empty() {
        preview.push(StoragePreview::Snippet {
            heading: format!("would remove from {}", path.display()),
            text: remove
                .iter()
                .map(|name| format!("{section_key}.{name}"))
                .collect::<Vec<_>>()
                .join("\n"),
        });
    }
    preview
}

pub(crate) fn apply_with(
    path: &Path,
    ops: &[StorageOp<'_>],
    mode: DryRunMode,
    schema: YamlSchema,
) -> Result<StorageApplied, StorageProblem> {
    let text = load_text(path)?.unwrap_or_default();
    let parsed = parse_doc(&text, schema).map_err(|why| {
        StorageProblem::refused(format!(
            "{}: {why:#}, so mcp-dock does not rewrite it",
            path.display()
        ))
    })?;
    let existing: StorageExisting = parsed
        .servers
        .iter()
        .map(|s| (s.name.clone(), s.spec.clone()))
        .collect();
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
            preview: preview_yaml_changes(path, &write, &remove, schema),
        });
    }
    let updated = rewrite_yaml(&parsed, &write, &remove, schema);
    atomic::replace(path, updated.as_bytes())
        .map_err(|e| StorageProblem::Failed(format!("cannot write {}: {e:#}", path.display())))?;
    Ok(StorageApplied {
        reports,
        preview: Vec::new(),
    })
}

#[cfg(test)]
fn apply(
    path: &Path,
    ops: &[StorageOp<'_>],
    mode: DryRunMode,
) -> Result<StorageApplied, StorageProblem> {
    apply_with(path, ops, mode, YamlSchema::Hermes)
}

fn append_new_section(
    base_lines: &[String],
    write: &[&StorageEntry],
    schema: YamlSchema,
) -> String {
    let mut lines = base_lines.to_vec();
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    if !lines.is_empty() {
        lines.push(String::new());
    }
    lines.push(format!("{}:", schema.section_key()));
    for entry in write {
        lines.extend(render_entry(entry, 2, schema));
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

fn apply_existing_block_edits(
    lines: &mut Vec<String>,
    parsed: &ParsedDoc,
    write: &[&StorageEntry],
    remove: &[&str],
    schema: YamlSchema,
) -> usize {
    let mut edits: Vec<(usize, usize, Vec<String>)> = parsed
        .servers
        .iter()
        .filter_map(|block| {
            if remove.contains(&block.name.as_str()) {
                Some((block.start_line, block.end_line, Vec::new()))
            } else {
                write.iter().find(|e| e.name == block.name).map(|entry| {
                    (
                        block.start_line,
                        block.end_line,
                        render_entry(entry, parsed.indent, schema),
                    )
                })
            }
        })
        .collect();
    edits.sort_by_key(|a| std::cmp::Reverse(a.0));
    let mut section_end = parsed.section_end;
    for (start, end, replacement) in edits {
        let removed_len = end - start;
        let added_len = replacement.len();
        lines.splice(start..end, replacement);
        section_end = section_end + added_len - removed_len;
    }
    section_end
}

fn rewrite_yaml(
    parsed: &ParsedDoc,
    write: &[&StorageEntry],
    remove: &[&str],
    schema: YamlSchema,
) -> String {
    let Some(sec_idx) = parsed.section_line else {
        return append_new_section(&parsed.lines, write, schema);
    };
    let mut lines = parsed.lines.clone();
    if !write.is_empty() && lines[sec_idx].contains("{}") {
        lines[sec_idx] = format!("{}:", schema.section_key());
    }
    let section_end = apply_existing_block_edits(&mut lines, parsed, write, remove, schema);
    let new_entries: Vec<&StorageEntry> = write
        .iter()
        .copied()
        .filter(|e| !parsed.servers.iter().any(|b| b.name == e.name))
        .collect();
    if !new_entries.is_empty() {
        let mut insert_at = section_end;
        while insert_at > sec_idx + 1 && is_blank_or_comment(&lines[insert_at - 1]) {
            insert_at -= 1;
        }
        let mut inserted = Vec::new();
        for entry in new_entries {
            inserted.extend(render_entry(entry, parsed.indent, schema));
        }
        lines.splice(insert_at..insert_at, inserted);
    }
    let mut out = lines.join("\n");
    if parsed.trailing_newline || !out.is_empty() {
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::codec::{ConflictPolicy, StorageStatus};

    fn sample_entry(name: &str) -> StorageEntry {
        let mut env = BTreeMap::new();
        env.insert("SB_HEADLESS".to_owned(), "1".to_owned());
        StorageEntry {
            name: name.to_owned(),
            spec: StorageSpec {
                command: "/usr/local/bin/example-mcp".to_owned(),
                args: vec!["--server".to_owned(), "cdp".to_owned()],
                env,
            },
        }
    }

    #[test]
    fn creates_and_preserves_unrelated_yaml_sections() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("config.yaml");
        fs::write(
            &path,
            "# Hermes config\nmodel: nousresearch/hermes-3\ntemperature: 0.7\n",
        )
        .expect("write");

        let e = sample_entry("example");
        let applied = apply(
            &path,
            &[StorageOp::Upsert {
                entry: &e,
                policy: ConflictPolicy::Preserve,
            }],
            DryRunMode::Apply,
        )
        .expect("apply");
        assert_eq!(applied.reports[0].status, StorageStatus::Added);

        let content = fs::read_to_string(&path).expect("read");
        assert!(content.contains("# Hermes config"));
        assert!(content.contains("model: nousresearch/hermes-3"));
        assert!(content.contains("mcp_servers:\n  example:\n"));

        let existing = read_existing(&path).expect("read_existing");
        assert_eq!(existing.get("example"), Some(&Some(e.spec)));

        let removed = apply(
            &path,
            &[StorageOp::Remove { name: "example" }],
            DryRunMode::Apply,
        )
        .expect("remove");
        assert_eq!(removed.reports[0].status, StorageStatus::Removed);
        assert!(read_existing(&path).expect("after").is_empty());
    }

    #[test]
    fn goose_extensions_yaml_roundtrip() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("config.yaml");
        fs::write(&path, "GOOSE_PROVIDER: anthropic\n").expect("write");
        let e = sample_entry("example");
        let applied = apply_with(
            &path,
            &[StorageOp::Upsert {
                entry: &e,
                policy: ConflictPolicy::Preserve,
            }],
            DryRunMode::Apply,
            YamlSchema::Goose,
        )
        .expect("apply goose");
        assert_eq!(applied.reports[0].status, StorageStatus::Added);
        let content = fs::read_to_string(&path).expect("read");
        assert!(content.contains("extensions:\n  example:\n"));
        assert!(content.contains("type: stdio"));
        assert!(content.contains("cmd: "));
        assert!(content.contains("envs:"));
        let existing = read_existing_with(&path, YamlSchema::Goose).expect("read goose");
        assert_eq!(existing.get("example"), Some(&Some(e.spec)));
    }
}
