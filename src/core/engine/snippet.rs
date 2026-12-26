//! Copy-paste configuration snippet rendering for any [`Client`] and slice of [`Entry`] values.

use crate::storage::codec::StorageEntry;
use crate::storage::redact::escape_quoted_scalar;
use crate::storage::{jsonfile, yamlfile};

use crate::core::client::{Client, Kind};
use crate::core::external::quote;
use crate::core::spec::entry::Entry;

/// Renders a ready-to-paste configuration snippet for `client` containing `entries`.
///
/// For CLI-managed clients ([`Kind::ClaudeCli`], [`Kind::Codex`]), returns the commands a user
/// would run in their terminal; for JSON, TOML, and YAML clients, returns the file block matching
/// that client's schema.
#[must_use]
pub fn render_snippet(client: Client, entries: &[Entry]) -> String {
    let refs: Vec<&Entry> = entries.iter().collect();
    match client.kind() {
        Kind::Json => client.layout().map_or_else(String::new, |layout| {
            let owned: Vec<StorageEntry> = entries.iter().map(Entry::to_storage).collect();
            let srefs: Vec<&StorageEntry> = owned.iter().collect();
            jsonfile::snippet(&layout, &srefs)
        }),
        Kind::ClaudeCli => render_claude_cli_snippet(&refs),
        Kind::Codex => {
            let mut out = render_codex_cli_snippet(&refs);
            out.push('\n');
            out.push_str("# Or add to ~/.codex/config.toml:\n");
            out.push_str(&render_toml_table_snippet(&refs));
            out
        }
        Kind::Toml => render_toml_table_snippet(&refs),
        Kind::TomlArray => render_toml_array_snippet(&refs),
        Kind::Yaml => render_yaml_snippet(&refs),
        Kind::GooseYaml => {
            let owned: Vec<StorageEntry> = entries.iter().map(Entry::to_storage).collect();
            let srefs: Vec<&StorageEntry> = owned.iter().collect();
            yamlfile::snippet_with(&srefs, yamlfile::YamlSchema::Goose)
        }
    }
}

fn render_claude_cli_snippet(entries: &[&Entry]) -> String {
    let mut out = String::new();
    for entry in entries {
        let mut obj = serde_json::Map::new();
        obj.insert("type".to_owned(), serde_json::json!("stdio"));
        obj.insert("command".to_owned(), serde_json::json!(entry.spec.command));
        obj.insert("args".to_owned(), serde_json::json!(entry.spec.args));
        if !entry.spec.env.is_empty() {
            obj.insert("env".to_owned(), serde_json::json!(entry.spec.env));
        }
        let payload = serde_json::Value::Object(obj).to_string();
        out.push_str("claude mcp add-json --scope user ");
        out.push_str(&quote(&entry.name));
        out.push(' ');
        out.push_str(&quote(&payload));
        out.push('\n');
    }
    out
}

fn render_codex_cli_snippet(entries: &[&Entry]) -> String {
    let mut out = String::new();
    for entry in entries {
        out.push_str("codex mcp add ");
        out.push_str(&quote(&entry.name));
        for (k, v) in &entry.spec.env {
            out.push_str(" --env ");
            out.push_str(&quote(&format!("{k}={v}")));
        }
        out.push_str(" -- ");
        out.push_str(&quote(&entry.spec.command));
        for arg in &entry.spec.args {
            out.push(' ');
            out.push_str(&quote(arg));
        }
        out.push('\n');
    }
    out
}

fn toml_string(value: &str) -> String {
    escape_quoted_scalar(value)
}

fn toml_key(key: &str) -> String {
    let bare = !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if bare {
        key.to_owned()
    } else {
        toml_string(key)
    }
}

fn render_toml_table_snippet(entries: &[&Entry]) -> String {
    let mut out = String::new();
    for (idx, entry) in entries.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        out.push_str("[mcp_servers.");
        out.push_str(&toml_key(&entry.name));
        out.push_str("]\ncommand = ");
        out.push_str(&toml_string(&entry.spec.command));
        out.push('\n');
        if !entry.spec.args.is_empty() {
            let args: Vec<String> = entry.spec.args.iter().map(|a| toml_string(a)).collect();
            out.push_str("args = [");
            out.push_str(&args.join(", "));
            out.push_str("]\n");
        }
        if !entry.spec.env.is_empty() {
            out.push_str("\n[mcp_servers.");
            out.push_str(&toml_key(&entry.name));
            out.push_str(".env]\n");
            for (k, v) in &entry.spec.env {
                out.push_str(&toml_key(k));
                out.push_str(" = ");
                out.push_str(&toml_string(v));
                out.push('\n');
            }
        }
    }
    out
}

fn render_toml_array_snippet(entries: &[&Entry]) -> String {
    let mut out = String::new();
    for (idx, entry) in entries.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        out.push_str("[[mcp_servers]]\nname = ");
        out.push_str(&toml_string(&entry.name));
        out.push_str("\ncommand = ");
        out.push_str(&toml_string(&entry.spec.command));
        out.push('\n');
        if !entry.spec.args.is_empty() {
            let args: Vec<String> = entry.spec.args.iter().map(|a| toml_string(a)).collect();
            out.push_str("args = [");
            out.push_str(&args.join(", "));
            out.push_str("]\n");
        }
        if !entry.spec.env.is_empty() {
            let pairs: Vec<String> = entry
                .spec
                .env
                .iter()
                .map(|(k, v)| format!("{} = {}", toml_key(k), toml_string(v)))
                .collect();
            out.push_str("env = { ");
            out.push_str(&pairs.join(", "));
            out.push_str(" }\n");
        }
    }
    out
}

fn yaml_quote(value: &str) -> String {
    escape_quoted_scalar(value)
}

fn render_yaml_snippet(entries: &[&Entry]) -> String {
    let mut out = String::from("mcp_servers:\n");
    for entry in entries {
        out.push_str("  ");
        out.push_str(&entry.name);
        out.push_str(":\n    command: ");
        out.push_str(&yaml_quote(&entry.spec.command));
        out.push('\n');
        if !entry.spec.args.is_empty() {
            out.push_str("    args:\n");
            for arg in &entry.spec.args {
                out.push_str("      - ");
                out.push_str(&yaml_quote(arg));
                out.push('\n');
            }
        }
        if !entry.spec.env.is_empty() {
            out.push_str("    env:\n");
            for (k, v) in &entry.spec.env {
                out.push_str("      ");
                out.push_str(k);
                out.push_str(": ");
                out.push_str(&yaml_quote(v));
                out.push('\n');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::core::entry::LaunchSpec;

    fn sample_entry() -> Entry {
        Entry {
            name: "demo-mcp".to_owned(),
            spec: LaunchSpec {
                command: "/opt/bin/demo".to_owned(),
                args: vec!["mcp".to_owned()],
                env: BTreeMap::from([("DEMO_MODE".to_owned(), "1".to_owned())]),
            },
        }
    }

    #[test]
    fn renders_json_toml_yaml_and_cli_snippets() {
        let entries = [sample_entry()];
        let cursor = render_snippet(Client::Cursor, &entries);
        assert!(cursor.contains("\"mcpServers\""));
        assert!(cursor.contains("\"demo-mcp\""));

        let codex = render_snippet(Client::Codex, &entries);
        assert!(codex.contains("codex mcp add demo-mcp"));
        assert!(codex.contains("[mcp_servers.demo-mcp]"));

        let hermes = render_snippet(Client::Hermes, &entries);
        assert!(hermes.contains("mcp_servers:\n  demo-mcp:\n"));

        let claude = render_snippet(Client::ClaudeCode, &entries);
        assert!(claude.contains("claude mcp add-json --scope user demo-mcp"));
    }
}
