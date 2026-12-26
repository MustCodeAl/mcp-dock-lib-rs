//! The MCP clients `mcp-dock` knows, and where each keeps its config.
//!
//! Every location and format here is checked against the client's documentation (named in
//! [`Client::docs`]). Tools that do not read a standalone editable config file (such as iTerm2,
//! Zellij, Tabby, Windows Terminal, Continue.dev YAML sequences, Xcode, Emacs, Cherry Studio,
//! Msty, and decompiler bridges) live in [`crate::integrations`] instead of fabricating paths.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;

use serde_json::{Map, Value};

use crate::client_meta::{self, ClientMeta, MetaCategory, MetaKind, MetaLayoutKind};
use crate::client_paths::{self, PathOs, PathRoots};

use super::entry::LaunchSpec;
use super::env::{Env, Os};

/// Broad category classifying an MCP client (IDE, Neovim plugin, editor, extension, CLI, or desktop app).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClientCategory {
    /// Integrated development environment (Antigravity, Cursor, JetBrains, Trae, VS Code, Windsurf).
    Ide,
    /// Neovim MCP plugin (`mcphub.nvim`).
    Neovim,
    /// Standalone text editor (Zed).
    Editor,
    /// IDE extension (Augment Code, Cline, Kilo, Roo Code).
    Extension,
    /// Terminal / CLI coding agent (Amp, Claude Code, Codex, Copilot, Gemini CLI, OpenCode, etc.).
    Cli,
    /// Terminal emulator or terminal-native AI client with native MCP config (Warp, Crush, oterm).
    Terminal,
    /// Desktop app or launcher (AnythingLLM, Chatbox, Claude Desktop, 5ire, Jan, LM Studio, Raycast).
    App,
    /// Operating system native MCP registry or integration surface.
    Os,
}

impl ClientCategory {
    /// Lowercase identifier for filtering and JSON output.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ide => "ide",
            Self::Neovim => "neovim",
            Self::Editor => "editor",
            Self::Extension => "extension",
            Self::Cli => "cli",
            Self::Terminal => "terminal",
            Self::App => "app",
            Self::Os => "os",
        }
    }

    /// Parses a category name (`ide`, `neovim`, `nvim`, `editor`, `extension`, `cli`, `terminal`, `app`, `os`).
    #[must_use]
    pub fn from_id(raw: &str) -> Option<Self> {
        match raw {
            "ide" => Some(Self::Ide),
            "neovim" | "nvim" => Some(Self::Neovim),
            "editor" => Some(Self::Editor),
            "extension" => Some(Self::Extension),
            "cli" => Some(Self::Cli),
            "terminal" => Some(Self::Terminal),
            "app" => Some(Self::App),
            "os" => Some(Self::Os),
            _ => None,
        }
    }
}

/// A client `mcp-dock` can register with.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Client {
    /// Amazon Q Developer CLI / IDE (`~/.aws/amazonq/mcp.json`, `.amazonq/mcp.json`).
    AmazonQ,
    /// Sourcegraph Amp CLI (`amp.mcpServers`).
    Amp,
    /// Android Studio built-in AI MCP settings (`Google/AndroidStudio<version>/mcp.json`).
    AndroidStudio,
    /// Google Antigravity (App, IDE, CLI, and IDE extensions) configuration target.
    Antigravity,
    /// AnythingLLM Desktop (`storage/plugins/anythingllm_mcp_servers.json`).
    AnythingLlm,
    /// AugmentCode editor extension configuration target.
    AugmentCode,
    /// Chatbox desktop client (`config.json`).
    Chatbox,
    /// Claude Code, through its `claude mcp` commands.
    ClaudeCode,
    /// The Claude desktop app.
    ClaudeDesktop,
    /// Cline editor extension configuration target.
    Cline,
    /// The OpenAI Codex CLI.
    Codex,
    /// GitHub Copilot.
    Copilot,
    /// Charmbracelet Crush terminal coding agent (`crush.json`, key `mcp`).
    Crush,
    /// Cursor code editor configuration target.
    Cursor,
    /// Factory Droid.
    Droid,
    /// 5ire desktop AI client (`mcp.json`).
    FiveIre,
    /// Google Gemini terminal client configuration target.
    GeminiCli,
    /// Block Goose AI agent CLI (`config.yaml`, `extensions:` mapping).
    Goose,
    /// Grok Build.
    Grok,
    /// Hermes coding agent configuration target.
    Hermes,
    /// Jan desktop AI app (`data/mcp_config.json`).
    Jan,
    /// JetBrains IDEs and Junie AI Assistant (`~/.junie/mcp/mcp.json`).
    Jetbrains,
    /// Kilo CLI.
    Kilo,
    /// Kimi CLI.
    Kimi,
    /// Kiro IDE configuration target.
    Kiro,
    /// LM Studio desktop app (`~/.lmstudio/mcp.json`).
    LmStudio,
    /// Neovim MCPHub plugin (`~/.config/mcphub/servers.json`).
    McphubNvim,
    /// Oh My Pi (OMP).
    Omp,
    /// OpenCode terminal coding agent configuration target.
    Opencode,
    /// OpenClaw coding agent configuration target.
    Openclaw,
    /// oterm terminal UI for Ollama (`config.json`, key `mcpServers`).
    Oterm,
    /// Pi coding agent CLI configuration target.
    Pi,
    /// Plank workspace assistant configuration target.
    Plank,
    /// Qwen Code.
    Qwen,
    /// Raycast launcher AI MCP configuration target (macOS and Windows).
    Raycast,
    /// Roo Code editor extension configuration target.
    RooCode,
    /// Atlassian Rovo Dev CLI (`~/.rovodev/mcp.json`, key `mcpServers`).
    RovoDev,
    /// Trae IDE configuration target.
    Trae,
    /// Trae CN IDE configuration target (`<AppSupport>/Trae CN/User/mcp.json`).
    TraeCn,
    /// Mistral Vibe.
    Vibe,
    /// Microsoft Visual Studio (Windows `%USERPROFILE%\.mcp.json` and project `.mcp.json`).
    VisualStudio,
    /// Visual Studio Code.
    Vscode,
    /// Visual Studio Code Insiders configuration target.
    VscodeInsiders,
    /// Warp terminal.
    Warp,
    /// Windsurf / Devin IDE (`mcp_config.json`).
    Windsurf,
    /// Zed code editor configuration target.
    Zed,
}

/// How a client's config is edited.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    /// A JSON file in the given layout.
    Json,
    /// Claude Code: the `claude mcp` commands write, the JSON files are only read.
    ClaudeCli,
    /// Codex: `codex mcp` when the program has it, else `config.toml`.
    Codex,
    /// A TOML file of `[mcp_servers.NAME]` tables, written directly.
    Toml,
    /// A TOML file of `[[mcp_servers]]` array of tables, written directly.
    TomlArray,
    /// A YAML file with a top-level `mcp_servers:` mapping (Hermes).
    Yaml,
    /// A YAML file with a top-level `extensions:` mapping (Block Goose).
    GooseYaml,
}

impl Client {
    /// Every client, in the order `clients` lists them.
    pub const ALL: [Self; 46] = [
        Self::AmazonQ,
        Self::Amp,
        Self::AndroidStudio,
        Self::Antigravity,
        Self::AnythingLlm,
        Self::AugmentCode,
        Self::Chatbox,
        Self::ClaudeCode,
        Self::ClaudeDesktop,
        Self::Cline,
        Self::Codex,
        Self::Copilot,
        Self::Crush,
        Self::Cursor,
        Self::Droid,
        Self::FiveIre,
        Self::GeminiCli,
        Self::Goose,
        Self::Grok,
        Self::Hermes,
        Self::Jan,
        Self::Jetbrains,
        Self::Kilo,
        Self::Kimi,
        Self::Kiro,
        Self::LmStudio,
        Self::McphubNvim,
        Self::Omp,
        Self::Opencode,
        Self::Openclaw,
        Self::Oterm,
        Self::Pi,
        Self::Plank,
        Self::Qwen,
        Self::Raycast,
        Self::RooCode,
        Self::RovoDev,
        Self::Trae,
        Self::TraeCn,
        Self::Vibe,
        Self::VisualStudio,
        Self::Vscode,
        Self::VscodeInsiders,
        Self::Warp,
        Self::Windsurf,
        Self::Zed,
    ];

    const fn meta(self) -> &'static ClientMeta {
        client_meta::get(self as usize)
    }

    /// The name used on the command line.
    pub const fn id(self) -> &'static str {
        self.meta().id
    }

    /// Broad client category (`ide`, `neovim`, `editor`, `extension`, `cli`, `terminal`, `app`, or `os`).
    #[must_use]
    pub const fn category(self) -> ClientCategory {
        match self.meta().category {
            MetaCategory::Ide => ClientCategory::Ide,
            MetaCategory::Neovim => ClientCategory::Neovim,
            MetaCategory::Editor => ClientCategory::Editor,
            MetaCategory::Extension => ClientCategory::Extension,
            MetaCategory::Cli => ClientCategory::Cli,
            MetaCategory::Terminal => ClientCategory::Terminal,
            MetaCategory::App => ClientCategory::App,
        }
    }

    /// The name people know it by.
    pub const fn title(self) -> &'static str {
        self.meta().title
    }

    /// The client called `id`, if there is one.
    pub fn from_id(id: &str) -> Option<Self> {
        if let Some((_, idx)) = client_meta::ALIASES.iter().find(|(alias, _)| *alias == id) {
            return Some(Self::ALL[*idx]);
        }
        Self::ALL.into_iter().find(|client| client.id() == id)
    }

    /// The names of all the clients, for a message.
    pub fn known_ids() -> String {
        Self::ALL
            .iter()
            .map(|client| client.id())
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The pages this client's paths and format were checked against.
    pub const fn docs(self) -> &'static str {
        self.meta().docs
    }

    /// How this client's config is written.
    pub const fn kind(self) -> Kind {
        match self.meta().kind {
            MetaKind::Json => Kind::Json,
            MetaKind::ClaudeCli => Kind::ClaudeCli,
            MetaKind::Codex => Kind::Codex,
            MetaKind::Toml => Kind::Toml,
            MetaKind::TomlArray => Kind::TomlArray,
            MetaKind::Yaml => Kind::Yaml,
            MetaKind::GooseYaml => Kind::GooseYaml,
        }
    }

    /// One line on how `install` changes this client.
    pub const fn how(self) -> &'static str {
        self.meta().how
    }

    /// The program names that may be on `PATH` for this client.
    pub const fn programs(self) -> &'static [&'static str] {
        self.meta().programs
    }

    /// The primary program that can register a server (`claude`, `codex`) or help with it (`code`).
    pub const fn program(self) -> Option<&'static str> {
        let progs = self.programs();
        if progs.is_empty() {
            None
        } else {
            Some(progs[0])
        }
    }

    /// Why `--scope project` is refused, for a client without a project config.
    ///
    /// Zed is one of them: its documentation does not say that `.zed/settings.json` may hold
    /// `context_servers`, so nothing is written there.
    pub const fn no_project_reason(self) -> &'static str {
        self.meta().no_project_reason
    }

    /// The layout of the JSON this client reads, for the clients with a JSON file.
    pub const fn layout(self) -> Option<Layout> {
        match self.meta().layout {
            None => None,
            Some((key, MetaLayoutKind::PlainUntyped)) => Some(Layout {
                key,
                kind: LayoutKind::Plain { typed: false },
            }),
            Some((key, MetaLayoutKind::PlainTyped)) => Some(Layout {
                key,
                kind: LayoutKind::Plain { typed: true },
            }),
            Some((key, MetaLayoutKind::Opencode)) => Some(Layout {
                key,
                kind: LayoutKind::Opencode,
            }),
            Some((key, MetaLayoutKind::Copilot)) => Some(Layout {
                key,
                kind: LayoutKind::Copilot,
            }),
        }
    }

    /// The user-level config file, or `None` where the client has none.
    pub fn user_path(self, env: &Env) -> Option<PathBuf> {
        let roots = env_path_roots(env);
        client_paths::resolve_user_path(self.meta().user_path, &roots)
    }

    /// The project-level config file in the working folder, or `None` where there is none.
    pub fn project_path(self, env: &Env) -> Option<PathBuf> {
        let roots = env_path_roots(env);
        client_paths::resolve_project_path(self.meta().project_path, &roots)
    }

    /// Whether this client is installed on the machine `env` describes.
    ///
    /// Installed means its user config file is there, or a folder that belongs to
    /// the client (not the home folder and not the shared config folder), or its
    /// program (`claude`, `codex`, `grok`, `kiro-cli`, `kiro`, or `code`) is on `PATH`.
    pub fn detected(self, env: &Env) -> bool {
        let roots = env_path_roots(env);
        if let Some(path) = client_paths::resolve_user_path(self.meta().user_path, &roots)
            && (path.exists() || client_paths::config_folder_exists(&roots, &path))
        {
            return true;
        }
        self.programs()
            .iter()
            .any(|program| env.find_program(program).is_some())
    }
}

fn env_path_roots(env: &Env) -> PathRoots<'_> {
    PathRoots {
        os: match env.os {
            Os::Mac => PathOs::Mac,
            Os::Windows => PathOs::Windows,
            Os::Linux => PathOs::Linux,
        },
        home: &env.home,
        cwd: &env.cwd,
        config_dir: &env.config_dir,
        data_dir: &env.data_dir,
        local_data_dir: &env.local_data_dir,
        xdg_config_home: env.xdg_config_home.as_deref(),
        codex_home: &env.codex_home,
        copilot_home: &env.copilot_home,
        grok_home: &env.grok_home,
        kimi_code_home: &env.kimi_code_home,
        vibe_home: &env.vibe_home,
        crush_global_config: env.crush_global_config.as_deref(),
        oterm_data_dir: &env.oterm_data_dir,
    }
}

/// Where a client keeps its servers in the file and how one entry looks.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    /// The key (or dot-separated nested key path) that holds the servers by name.
    pub key: &'static str,
    /// The shape of an entry.
    pub kind: LayoutKind,
}

/// The shapes of an entry.
#[derive(Clone, Copy, Debug)]
pub enum LayoutKind {
    /// `{ "command": ..., "args": [...], "env": {...} }`, with `"type": "stdio"` when `typed`.
    Plain {
        /// Whether the entry carries `"type": "stdio"`.
        typed: bool,
    },
    /// opencode / kilo: `{ "type": "local", "command": [program, args...], "environment": {...} }`.
    Opencode,
    /// GitHub Copilot CLI: `{ "type": "local", "tools": ["*"], "command": ..., "args": [...], "env": {...} }`.
    Copilot,
}

impl Layout {
    /// The entry that starts `spec`.
    pub fn entry(&self, spec: &LaunchSpec) -> Value {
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

    /// The process `entry` starts, or `None` when it is not a local stdio server in this
    /// layout, or is switched off.
    pub fn parse(&self, entry: &Value) -> Option<LaunchSpec> {
        let object = entry.as_object()?;
        match self.kind {
            LayoutKind::Plain { .. } => {
                if object
                    .get("type")
                    .is_some_and(|kind| kind.as_str() != Some("stdio"))
                {
                    return None;
                }
                Some(LaunchSpec {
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
                Some(LaunchSpec {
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
                Some(LaunchSpec {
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

/// Splits nested JSON key paths (e.g. `mcp.servers`) while keeping literal dotted keys
/// (such as Amp's `amp.mcpServers`) intact.
pub(crate) fn key_segments(key: &str) -> Vec<&str> {
    if key == "amp.mcpServers" {
        vec![key]
    } else {
        key.split('.').collect()
    }
}

fn format_unknown_ids(unknown: &[String]) -> String {
    unknown
        .iter()
        .map(|id| format!("`{id}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Error returned by [`parse_client_ids`] when requested client identifiers are empty or unknown.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum ParseClientIdsError {
    /// No client identifiers were supplied.
    #[error(
        "name at least one client; the known clients are: {}",
        Client::known_ids()
    )]
    Empty,
    /// One or more client identifiers did not match any known [`Client`].
    #[error(
        "unknown client {}; the known clients are: {}",
        format_unknown_ids(.unknown),
        Client::known_ids()
    )]
    Unknown {
        /// Unrecognized client identifier strings in the order supplied.
        unknown: Vec<String>,
    },
}

/// Resolves client ID strings into deduplicated [`Client`] values, returning a structured error
/// listing unknown IDs when any entry does not match.
///
/// # Errors
/// Returns [`ParseClientIdsError::Empty`] when `requested` is empty, or
/// [`ParseClientIdsError::Unknown`] when any entry does not match a known [`Client`].
pub fn parse_client_ids(requested: &[String]) -> Result<Vec<Client>, ParseClientIdsError> {
    if requested.is_empty() {
        return Err(ParseClientIdsError::Empty);
    }
    let mut clients = Vec::new();
    let mut unknown = Vec::new();
    for name in requested {
        match Client::from_id(name) {
            Some(client) if clients.contains(&client) => {}
            Some(client) => clients.push(client),
            None => unknown.push(name.clone()),
        }
    }
    if !unknown.is_empty() {
        return Err(ParseClientIdsError::Unknown { unknown });
    }
    Ok(clients)
}

/// The clients named on the command line, each once, or the reason to stop.
///
/// # Errors
/// Returns `Err(2)` and writes a diagnostic to `err` when `requested` is empty or contains unknown client IDs.
pub fn parse_clients(requested: &[String], err: &mut dyn Write) -> Result<Vec<Client>, i32> {
    match parse_client_ids(requested) {
        Ok(clients) => Ok(clients),
        Err(error) => {
            let _ = writeln!(err, "mcp-dock-lib-rs: {error}");
            Err(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::entry::LaunchSpec;
    use crate::env::Os;

    #[test]
    fn every_client_is_found_by_its_id() {
        for (idx, client) in Client::ALL.into_iter().enumerate() {
            assert_eq!(client as usize, idx, "{client:?}");
            assert_eq!(Client::from_id(client.id()), Some(client));
        }
        assert_eq!(Client::from_id("windsurf"), Some(Client::Windsurf));
        assert_eq!(Client::from_id("Cursor"), None);
        assert_eq!(Client::from_id("claude-code"), Some(Client::ClaudeCode));
        assert_eq!(Client::from_id("gemini-cli"), Some(Client::GeminiCli));
        assert_eq!(Client::from_id("github-copilot"), Some(Client::Copilot));
        assert_eq!(Client::from_id("factory-droid"), Some(Client::Droid));
        assert_eq!(Client::from_id("augment"), Some(Client::AugmentCode));
        assert_eq!(Client::from_id("roo"), Some(Client::RooCode));
        assert_eq!(Client::from_id("mistral-vibe"), Some(Client::Vibe));
    }

    #[test]
    fn parse_client_ids_returns_typed_errors() {
        assert_eq!(parse_client_ids(&[]), Err(ParseClientIdsError::Empty));
        let err = parse_client_ids(&["cursor".to_owned(), "unknown-ai".to_owned()])
            .expect_err("unknown id should fail");
        assert_eq!(
            err,
            ParseClientIdsError::Unknown {
                unknown: vec!["unknown-ai".to_owned()],
            }
        );
        assert!(err.to_string().contains("unknown client `unknown-ai`"));
    }

    #[test]
    fn only_the_documented_clients_have_a_project_path() {
        let env = Env::rooted(std::path::Path::new("/r"), Os::Linux);
        let with: Vec<&str> = Client::ALL
            .into_iter()
            .filter(|client| client.project_path(&env).is_some())
            .map(Client::id)
            .collect();
        assert_eq!(
            with,
            [
                "amazon-q",
                "amp",
                "antigravity",
                "auggie",
                "claude",
                "copilot",
                "crush",
                "cursor",
                "droid",
                "gemini",
                "grok",
                "jetbrains",
                "kilo",
                "kimi",
                "kiro",
                "mcphub-nvim",
                "omp",
                "opencode",
                "pi",
                "plank",
                "qwen",
                "roo-code",
                "trae",
                "trae-cn",
                "vibe",
                "visual-studio",
                "vscode",
                "vscode-insiders",
                "warp",
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn user_paths_follow_each_systems_layout() {
        let root = std::path::Path::new("/r");
        let mac = Env::rooted(root, Os::Mac);
        assert_eq!(
            Client::ClaudeDesktop.user_path(&mac),
            Some(PathBuf::from(
                "/r/home/Library/Application Support/Claude/claude_desktop_config.json"
            ))
        );
        assert_eq!(
            Client::Vscode.user_path(&mac),
            Some(PathBuf::from(
                "/r/home/Library/Application Support/Code/User/mcp.json"
            ))
        );
        assert_eq!(
            Client::Zed.user_path(&mac),
            Some(PathBuf::from("/r/home/.config/zed/settings.json"))
        );
        let windows = Env::rooted(root, Os::Windows);
        assert_eq!(
            Client::ClaudeDesktop.user_path(&windows),
            Some(PathBuf::from(
                "/r/AppData/Roaming/Claude/claude_desktop_config.json"
            ))
        );
        assert_eq!(
            Client::Zed.user_path(&windows),
            Some(PathBuf::from("/r/AppData/Roaming/Zed/settings.json"))
        );
        let mut linux = Env::rooted(root, Os::Linux);
        assert_eq!(Client::ClaudeDesktop.user_path(&linux), None);
        assert_eq!(
            Client::Vscode.user_path(&linux),
            Some(PathBuf::from("/r/home/.config/Code/User/mcp.json"))
        );
        assert_eq!(
            Client::Zed.user_path(&linux),
            Some(PathBuf::from("/r/home/.config/zed/settings.json"))
        );
        linux.xdg_config_home = Some(PathBuf::from("/xdg"));
        assert_eq!(
            Client::Zed.user_path(&linux),
            Some(PathBuf::from("/xdg/zed/settings.json"))
        );
        assert_eq!(
            Client::FiveIre.user_path(&mac),
            Some(PathBuf::from(
                "/r/home/Library/Application Support/5ire/mcp.json"
            ))
        );
        assert_eq!(
            Client::FiveIre.user_path(&windows),
            Some(PathBuf::from("/r/AppData/Roaming/5ire/mcp.json"))
        );
        assert_eq!(
            Client::FiveIre.user_path(&linux),
            Some(PathBuf::from("/r/home/.config/5ire/mcp.json"))
        );
        assert_eq!(
            Client::RooCode.user_path(&mac),
            Some(PathBuf::from(
                "/r/home/Library/Application Support/Code/User/globalStorage/rooveterinaryinc.roo-cline/settings/mcp_settings.json"
            ))
        );
        assert_eq!(
            Client::Crush.user_path(&windows),
            Some(PathBuf::from("/r/AppData/Local/crush/crush.json"))
        );
        assert_eq!(
            Client::Crush.user_path(&linux),
            Some(PathBuf::from("/xdg/crush/crush.json"))
        );
        assert_eq!(
            Client::Oterm.user_path(&mac),
            Some(PathBuf::from(
                "/r/home/Library/Application Support/oterm/config.json"
            ))
        );
        assert_eq!(
            Client::Oterm.user_path(&windows),
            Some(PathBuf::from("/r/AppData/Roaming/oterm/config.json"))
        );
        assert_eq!(
            Client::RovoDev.user_path(&mac),
            Some(PathBuf::from("/r/home/.rovodev/mcp.json"))
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_dot_folder_clients_keep_their_files_under_home() {
        let env = Env::rooted(std::path::Path::new("/r"), Os::Linux);
        let expected_user: &[(Client, &str)] = &[
            (Client::Cursor, "/r/home/.cursor/mcp.json"),
            (Client::GeminiCli, "/r/home/.gemini/settings.json"),
            (Client::Codex, "/r/home/.codex/config.toml"),
            (Client::Grok, "/r/home/.grok/config.toml"),
            (Client::Opencode, "/r/home/.config/opencode/opencode.json"),
            (Client::ClaudeCode, "/r/home/.claude.json"),
            (
                Client::Antigravity,
                "/r/home/.gemini/config/mcp_config.json",
            ),
            (Client::AugmentCode, "/r/home/.augment/settings.json"),
            (Client::Copilot, "/r/home/.copilot/mcp-config.json"),
            (Client::Droid, "/r/home/.factory/mcp.json"),
            (Client::Hermes, "/r/home/.hermes/config.yaml"),
            (Client::Kilo, "/r/home/.config/kilo/kilo.json"),
            (Client::Kimi, "/r/home/.kimi-code/mcp.json"),
            (Client::Kiro, "/r/home/.kiro/settings/mcp.json"),
            (Client::Omp, "/r/home/.omp/agent/mcp.json"),
            (Client::Openclaw, "/r/home/.openclaw/openclaw.json"),
            (Client::Pi, "/r/home/.pi/agent/mcp.json"),
            (Client::Plank, "/r/home/.plank/.mcp.json"),
            (Client::Qwen, "/r/home/.qwen/settings.json"),
            (Client::Vibe, "/r/home/.vibe/config.toml"),
            (Client::Warp, "/r/home/.warp/.mcp.json"),
        ];
        for &(client, path) in expected_user {
            assert_eq!(
                client.user_path(&env),
                Some(PathBuf::from(path)),
                "{client:?}"
            );
        }
        assert_eq!(Client::Antigravity.program(), Some("agy"));

        let expected_project: &[(Client, &str)] = &[
            (Client::Antigravity, "/r/project/.agents/mcp_config.json"),
            (Client::Copilot, "/r/project/.mcp.json"),
            (Client::Kilo, "/r/project/.kilo/kilo.json"),
            (Client::Kimi, "/r/project/.kimi-code/mcp.json"),
            (Client::Kiro, "/r/project/.kiro/settings/mcp.json"),
            (Client::Omp, "/r/project/.omp/mcp.json"),
            (Client::Pi, "/r/project/.pi/mcp.json"),
            (Client::Plank, "/r/project/.mcp.json"),
            (Client::Vibe, "/r/project/.vibe/config.toml"),
            (Client::Warp, "/r/project/.warp/.mcp.json"),
        ];
        for &(client, path) in expected_project {
            assert_eq!(
                client.project_path(&env),
                Some(PathBuf::from(path)),
                "{client:?}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn app_support_clients_follow_each_systems_layout() {
        let root = std::path::Path::new("/r");
        let mac = Env::rooted(root, Os::Mac);
        let windows = Env::rooted(root, Os::Windows);
        let linux = Env::rooted(root, Os::Linux);

        assert_eq!(
            Client::Cline.user_path(&mac),
            Some(PathBuf::from(
                "/r/home/Library/Application Support/Code/User/globalStorage/saoudrizwan.claude-dev/settings/cline_mcp_settings.json"
            ))
        );
        assert_eq!(
            Client::RooCode.user_path(&windows),
            Some(PathBuf::from(
                "/r/AppData/Roaming/Code/User/globalStorage/rooveterinaryinc.roo-cline/settings/mcp_settings.json"
            ))
        );
        assert_eq!(
            Client::Trae.user_path(&linux),
            Some(PathBuf::from("/r/home/.config/Trae/User/mcp.json"))
        );
        assert_eq!(
            Client::Raycast.user_path(&mac),
            Some(PathBuf::from("/r/home/.config/raycast/mcp-config.json"))
        );
        assert_eq!(
            Client::Raycast.user_path(&windows),
            Some(PathBuf::from("/r/AppData/Roaming/raycast/mcp-config.json"))
        );
        assert_eq!(Client::Raycast.user_path(&linux), None);
        assert_eq!(Client::Raycast.project_path(&mac), None);
        for os in [Os::Mac, Os::Windows, Os::Linux] {
            let env = Env::rooted(root, os);
            for client in Client::ALL {
                let expected_some = match client {
                    Client::ClaudeDesktop | Client::Raycast => os != Os::Linux,
                    Client::AndroidStudio => false,
                    _ => true,
                };
                assert_eq!(
                    client.user_path(&env).is_some(),
                    expected_some,
                    "{client:?} on {os:?}"
                );
            }
        }
    }

    #[test]
    fn raycast_client_metadata_and_layout_roundtrip() {
        assert_eq!(Client::from_id("raycast"), Some(Client::Raycast));
        assert_eq!(Client::Raycast.id(), "raycast");
        assert_eq!(Client::Raycast.title(), "Raycast");
        assert_eq!(Client::Raycast.kind(), Kind::Json);
        assert_eq!(Client::Raycast.how(), "JSON, key mcpServers");
        assert_eq!(
            Client::Raycast.docs(),
            "https://manual.raycast.com/model-context-protocol"
        );
        assert!(
            Client::Raycast
                .no_project_reason()
                .contains("mcp-config.json")
        );

        let layout = Client::Raycast.layout().expect("Raycast JSON layout");
        assert_eq!(layout.key, "mcpServers");

        let spec = LaunchSpec {
            command: "/opt/sbrs/sbrs-mcp".to_owned(),
            args: vec!["--server".to_owned(), "cdp".to_owned()],
            env: BTreeMap::from([("SB_MCP_OUTPUT_DIR".to_owned(), "/tmp/sbrs-mcp".to_owned())]),
        };
        let encoded = layout.entry(&spec);
        assert!(encoded.get("type").is_none());
        assert_eq!(encoded["command"], "/opt/sbrs/sbrs-mcp");
        assert_eq!(encoded["args"], serde_json::json!(["--server", "cdp"]));
        assert_eq!(encoded["env"]["SB_MCP_OUTPUT_DIR"], "/tmp/sbrs-mcp");
        assert_eq!(layout.parse(&encoded), Some(spec));
    }

    #[test]
    fn categories_jetbrains_neovim_windsurf_insiders_and_amp_work() {
        assert_eq!(Client::Jetbrains.category(), ClientCategory::Ide);
        assert_eq!(Client::McphubNvim.category(), ClientCategory::Neovim);
        assert_eq!(Client::Zed.category(), ClientCategory::Editor);
        assert_eq!(Client::Amp.category(), ClientCategory::Cli);
        assert_eq!(Client::Raycast.category(), ClientCategory::App);
        assert_eq!(Client::Warp.category(), ClientCategory::Terminal);
        assert_eq!(Client::Jan.category(), ClientCategory::App);
        assert_eq!(Client::LmStudio.category(), ClientCategory::App);
        assert_eq!(Client::Cline.category(), ClientCategory::Extension);
        assert_eq!(key_segments("amp.mcpServers"), vec!["amp.mcpServers"]);
        assert_eq!(key_segments("mcp.servers"), vec!["mcp", "servers"]);

        let root = std::path::Path::new("/r");
        let mac = Env::rooted(root, Os::Mac);
        assert_eq!(
            Client::Jetbrains.user_path(&mac),
            Some(PathBuf::from("/r/home/.junie/mcp/mcp.json"))
        );
        assert_eq!(
            Client::Jetbrains.project_path(&mac),
            Some(PathBuf::from("/r/project/.junie/mcp/mcp.json"))
        );
        assert_eq!(
            Client::McphubNvim.user_path(&mac),
            Some(PathBuf::from("/r/home/.config/mcphub/servers.json"))
        );
        assert_eq!(
            Client::Amp.user_path(&mac),
            Some(PathBuf::from("/r/home/.config/amp/settings.json"))
        );
        assert_eq!(
            Client::LmStudio.user_path(&mac),
            Some(PathBuf::from("/r/home/.lmstudio/mcp.json"))
        );
        assert_eq!(Client::Goose.category(), ClientCategory::Cli);
        assert_eq!(Client::Goose.kind(), Kind::GooseYaml);
        assert_eq!(
            Client::Goose.user_path(&mac),
            Some(PathBuf::from("/r/home/.config/goose/config.yaml"))
        );
        assert_eq!(
            Client::AmazonQ.user_path(&mac),
            Some(PathBuf::from("/r/home/.aws/amazonq/mcp.json"))
        );
        assert_eq!(Client::VisualStudio.category(), ClientCategory::Ide);
        assert_eq!(Client::AnythingLlm.category(), ClientCategory::App);
        assert_eq!(Client::FiveIre.category(), ClientCategory::App);
        assert_eq!(Client::Chatbox.category(), ClientCategory::App);
        assert_eq!(Client::from_id("agy"), Some(Client::Antigravity));
    }

    #[test]
    fn discovers_latest_android_studio_version_dir() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut env = Env::rooted(dir.path(), Os::Mac);
        let base = env.home.join("Library/Application Support/Google");
        std::fs::create_dir_all(base.join("AndroidStudio2024.3")).expect("old");
        std::fs::create_dir_all(base.join("AndroidStudio2025.2")).expect("new");
        env.config_dir = env.home.join("Library/Application Support");
        assert_eq!(
            Client::AndroidStudio.user_path(&env),
            Some(base.join("AndroidStudio2025.2/mcp.json"))
        );
    }
}
