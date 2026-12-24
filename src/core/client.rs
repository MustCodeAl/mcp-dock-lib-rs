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

    /// The name used on the command line.
    pub const fn id(self) -> &'static str {
        match self {
            Self::AmazonQ => "amazon-q",
            Self::Amp => "amp",
            Self::AndroidStudio => "android-studio",
            Self::Antigravity => "antigravity",
            Self::AnythingLlm => "anythingllm",
            Self::AugmentCode => "auggie",
            Self::Chatbox => "chatbox",
            Self::ClaudeCode => "claude",
            Self::ClaudeDesktop => "claude-desktop",
            Self::Cline => "cline",
            Self::Codex => "codex",
            Self::Copilot => "copilot",
            Self::Crush => "crush",
            Self::Cursor => "cursor",
            Self::Droid => "droid",
            Self::FiveIre => "5ire",
            Self::GeminiCli => "gemini",
            Self::Goose => "goose",
            Self::Grok => "grok",
            Self::Hermes => "hermes",
            Self::Jan => "jan",
            Self::Jetbrains => "jetbrains",
            Self::Kilo => "kilo",
            Self::Kimi => "kimi",
            Self::Kiro => "kiro",
            Self::LmStudio => "lm-studio",
            Self::McphubNvim => "mcphub-nvim",
            Self::Omp => "omp",
            Self::Opencode => "opencode",
            Self::Openclaw => "openclaw",
            Self::Oterm => "oterm",
            Self::Pi => "pi",
            Self::Plank => "plank",
            Self::Qwen => "qwen",
            Self::Raycast => "raycast",
            Self::RooCode => "roo-code",
            Self::RovoDev => "rovodev",
            Self::Trae => "trae",
            Self::TraeCn => "trae-cn",
            Self::Vibe => "vibe",
            Self::VisualStudio => "visual-studio",
            Self::Vscode => "vscode",
            Self::VscodeInsiders => "vscode-insiders",
            Self::Warp => "warp",
            Self::Windsurf => "windsurf",
            Self::Zed => "zed",
        }
    }

    /// Broad client category (`ide`, `neovim`, `editor`, `extension`, `cli`, `terminal`, `app`, or `os`).
    #[must_use]
    pub const fn category(self) -> ClientCategory {
        match self {
            Self::AndroidStudio
            | Self::Antigravity
            | Self::Cursor
            | Self::Jetbrains
            | Self::Trae
            | Self::TraeCn
            | Self::VisualStudio
            | Self::Vscode
            | Self::VscodeInsiders
            | Self::Windsurf => ClientCategory::Ide,
            Self::McphubNvim => ClientCategory::Neovim,
            Self::Zed => ClientCategory::Editor,
            Self::AugmentCode | Self::Cline | Self::Kilo | Self::RooCode => {
                ClientCategory::Extension
            }
            Self::Crush | Self::Oterm | Self::Warp => ClientCategory::Terminal,
            Self::AnythingLlm
            | Self::Chatbox
            | Self::ClaudeDesktop
            | Self::FiveIre
            | Self::Jan
            | Self::LmStudio
            | Self::Raycast => ClientCategory::App,
            Self::AmazonQ
            | Self::Amp
            | Self::ClaudeCode
            | Self::Codex
            | Self::Copilot
            | Self::Droid
            | Self::GeminiCli
            | Self::Goose
            | Self::Grok
            | Self::Hermes
            | Self::Kimi
            | Self::Kiro
            | Self::Omp
            | Self::Openclaw
            | Self::Opencode
            | Self::Pi
            | Self::Plank
            | Self::Qwen
            | Self::RovoDev
            | Self::Vibe => ClientCategory::Cli,
        }
    }

    /// The name people know it by.
    pub const fn title(self) -> &'static str {
        match self {
            Self::AmazonQ => "Amazon Q Developer",
            Self::Amp => "Amp",
            Self::AndroidStudio => "Android Studio",
            Self::Antigravity => "Google Antigravity",
            Self::AnythingLlm => "AnythingLLM Desktop",
            Self::AugmentCode => "AugmentCode",
            Self::Chatbox => "Chatbox",
            Self::ClaudeCode => "Claude Code",
            Self::ClaudeDesktop => "Claude Desktop",
            Self::Cline => "Cline",
            Self::Codex => "OpenAI Codex CLI",
            Self::Copilot => "GitHub Copilot",
            Self::Crush => "Charmbracelet Crush",
            Self::Cursor => "Cursor",
            Self::Droid => "Factory Droid",
            Self::FiveIre => "5ire",
            Self::GeminiCli => "Gemini CLI",
            Self::Goose => "Block Goose",
            Self::Grok => "Grok Build",
            Self::Hermes => "Hermes",
            Self::Jan => "Jan",
            Self::Jetbrains => "JetBrains (Junie / AI Assistant)",
            Self::Kilo => "Kilo CLI",
            Self::Kimi => "Kimi CLI",
            Self::Kiro => "Kiro",
            Self::LmStudio => "LM Studio",
            Self::McphubNvim => "MCPHub (Neovim)",
            Self::Omp => "Oh My Pi (OMP)",
            Self::Opencode => "opencode",
            Self::Openclaw => "openclaw",
            Self::Oterm => "oterm (Ollama Terminal)",
            Self::Pi => "Pi",
            Self::Plank => "Plank",
            Self::Qwen => "Qwen Code",
            Self::Raycast => "Raycast",
            Self::RooCode => "Roo Code",
            Self::RovoDev => "Atlassian Rovo Dev",
            Self::Trae => "Trae",
            Self::TraeCn => "Trae CN",
            Self::Vibe => "Mistral Vibe",
            Self::VisualStudio => "Visual Studio",
            Self::Vscode => "Visual Studio Code",
            Self::VscodeInsiders => "Visual Studio Code Insiders",
            Self::Warp => "Warp",
            Self::Windsurf => "Windsurf (Devin)",
            Self::Zed => "Zed",
        }
    }

    /// The client called `id`, if there is one.
    pub fn from_id(id: &str) -> Option<Self> {
        let aliased = match id {
            "amazonq" | "q" => Some(Self::AmazonQ),
            "agy" | "google-antigravity" => Some(Self::Antigravity),
            "anything-llm" => Some(Self::AnythingLlm),
            "claude-code" => Some(Self::ClaudeCode),
            "gemini-cli" => Some(Self::GeminiCli),
            "github-copilot" => Some(Self::Copilot),
            "factory-droid" => Some(Self::Droid),
            "augment" => Some(Self::AugmentCode),
            "roo" => Some(Self::RooCode),
            "rovo-dev" | "acli" => Some(Self::RovoDev),
            "mistral-vibe" => Some(Self::Vibe),
            "vs" => Some(Self::VisualStudio),
            _ => None,
        };
        aliased.or_else(|| Self::ALL.into_iter().find(|client| client.id() == id))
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
        match self {
            Self::AmazonQ => {
                "https://docs.aws.amazon.com/amazonq/latest/qdeveloper-ug/command-line-mcp.html"
            }
            Self::Amp => "https://ampcode.com/manual#mcp",
            Self::AndroidStudio => "https://developer.android.com/studio/gemini/configure-mcp",
            Self::Antigravity => "https://antigravity.google/docs/mcp",
            Self::AnythingLlm => "https://docs.anythingllm.com/mcp-compatibility/overview",
            Self::AugmentCode => "https://docs.augmentcode.com/",
            Self::Chatbox => "https://chatboxai.app/en/help-center/mcp",
            Self::ClaudeCode => "https://code.claude.com/docs/en/mcp",
            Self::ClaudeDesktop => "https://modelcontextprotocol.io/quickstart/user",
            Self::Cline => "https://github.com/cline/cline",
            Self::Codex => "https://developers.openai.com/codex/mcp",
            Self::Copilot => "https://docs.github.com/en/copilot/",
            Self::Crush => "https://github.com/charmbracelet/crush",
            Self::Cursor => "https://cursor.com/docs/context/mcp",
            Self::Droid => "https://factory.ai/docs/droid",
            Self::FiveIre => "https://5ire.app/",
            Self::GeminiCli => {
                "https://github.com/google-gemini/gemini-cli/blob/main/docs/tools/mcp-server.md"
            }
            Self::Goose => "https://block.github.io/goose/docs/getting-started/using-extensions/",
            Self::Grok => {
                "https://docs.x.ai/build/features/mcp-servers and https://docs.x.ai/build/settings"
            }
            Self::Jan => "https://jan.ai/docs/mcp",
            Self::Jetbrains => "https://www.jetbrains.com/help/junie/mcp.html",
            Self::Hermes => "https://hermes-agent.nousresearch.com/docs/user-guide/features/mcp/",
            Self::Kilo => "https://kilo.ai/docs/automate/mcp/using-in-kilo-code",
            Self::Kimi => "https://www.kimi.com/coding/docs/en/kimi-cli.html",
            Self::McphubNvim => "https://ravitemer.github.io/mcphub.nvim/",
            Self::LmStudio => "https://lmstudio.ai/docs/app/mcp",
            Self::Kiro => "https://kiro.dev/docs/mcp/",
            Self::Omp => "https://github.com/can1357/oh-my-pi",
            Self::Opencode => {
                "https://opencode.ai/docs/mcp-servers/ and https://opencode.ai/docs/config/"
            }
            Self::Openclaw => "https://docs.openclaw.ai/",
            Self::Oterm => "https://ggozad.github.io/oterm/mcp/",
            Self::Pi => "https://pi.dev",
            Self::Plank => "https://plank-agent.dev/",
            Self::Qwen => "https://qwenlm.github.io/qwen-code-docs/",
            Self::Raycast => "https://manual.raycast.com/model-context-protocol",
            Self::RooCode => "https://github.com/RooVetGit/Roo-Code",
            Self::RovoDev => {
                "https://support.atlassian.com/rovo/docs/work-with-mcp-in-rovo-dev-cli/"
            }
            Self::Trae => "https://trae.ai/docs/mcp",
            Self::TraeCn => "https://docs.trae.cn/",
            Self::Vibe => "https://docs.mistral.ai/",
            Self::VisualStudio => "https://learn.microsoft.com/en-us/visualstudio/ide/mcp-servers",
            Self::VscodeInsiders => "https://code.visualstudio.com/docs/copilot/chat/mcp-servers",
            Self::Vscode => {
                "https://code.visualstudio.com/docs/copilot/customization/mcp-servers and \
                 https://code.visualstudio.com/docs/configure/profiles"
            }
            Self::Warp => "https://docs.warp.dev/features/mcp",
            Self::Windsurf => "https://docs.windsurf.com/windsurf/cascade/mcp",
            Self::Zed => {
                "https://zed.dev/docs/ai/mcp and \
                 https://github.com/zed-industries/zed/blob/main/docs/src/configuring-zed.md"
            }
        }
    }

    /// How this client's config is written.
    pub const fn kind(self) -> Kind {
        match self {
            Self::ClaudeCode => Kind::ClaudeCli,
            Self::Codex => Kind::Codex,
            Self::Grok => Kind::Toml,
            Self::Vibe => Kind::TomlArray,
            Self::Hermes => Kind::Yaml,
            Self::Goose => Kind::GooseYaml,
            _ => Kind::Json,
        }
    }

    /// One line on how `install` changes this client.
    pub const fn how(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude mcp add-json / claude mcp remove",
            Self::Codex => "codex mcp add / remove, else config.toml (table mcp_servers)",
            Self::Grok => "config.toml (table mcp_servers)",
            Self::Vibe => "config.toml ([[mcp_servers]] array)",
            Self::Hermes => "YAML, key mcp_servers",
            Self::Goose => "YAML, key extensions",
            Self::Opencode | Self::Kilo => "JSON, key mcp (type local)",
            Self::Crush => "JSON, key mcp (type stdio)",
            Self::Openclaw => "JSON, key mcp.servers",
            Self::Copilot => "JSON, key mcpServers (type local)",
            Self::Omp => "JSON, key mcpServers (type stdio)",
            Self::Amp => "JSON, key amp.mcpServers",
            Self::VisualStudio | Self::Vscode | Self::VscodeInsiders => {
                "JSON, key servers (type stdio)"
            }
            Self::Zed => "JSON, key context_servers",
            _ => "JSON, key mcpServers",
        }
    }

    /// The program names that may be on `PATH` for this client.
    pub const fn programs(self) -> &'static [&'static str] {
        match self {
            Self::AmazonQ => &["q"],
            Self::Antigravity => &["agy"],
            Self::ClaudeCode => &["claude"],
            Self::Codex => &["codex"],
            Self::Goose => &["goose"],
            Self::Grok => &["grok"],
            Self::Amp => &["amp"],
            Self::Jetbrains => &[
                "junie",
                "idea",
                "rustrover",
                "webstorm",
                "pycharm",
                "goland",
                "clion",
            ],
            Self::Vscode => &["code"],
            Self::VscodeInsiders => &["code-insiders"],
            Self::Windsurf => &["windsurf"],
            Self::AugmentCode => &["auggie"],
            Self::Copilot => &["copilot"],
            Self::Crush => &["crush"],
            Self::Droid => &["droid"],
            Self::GeminiCli => &["gemini"],
            Self::Hermes => &["hermes"],
            Self::Kilo => &["kilo"],
            Self::Kimi => &["kimi"],
            Self::Kiro => &["kiro-cli", "kiro"],
            Self::Omp => &["omp"],
            Self::Openclaw => &["openclaw"],
            Self::Oterm => &["oterm"],
            Self::Pi => &["pi"],
            Self::Plank => &["plank"],
            Self::Qwen => &["qwen"],
            Self::RovoDev => &["acli"],
            Self::Trae | Self::TraeCn => &["trae"],
            Self::Vibe => &["vibe"],
            Self::Warp => &["warp"],
            _ => &[],
        }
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
        match self {
            Self::Zed => {
                "Zed's documentation does not say that .zed/settings.json can hold context_servers"
            }
            Self::Codex => "Codex registrations use in its user config only",
            Self::Cline => "it uses global extension settings only",
            Self::Raycast => {
                "Raycast stores MCP servers in a single user config (mcp-config.json), not per project"
            }
            _ => "it keeps no project config",
        }
    }

    /// The layout of the JSON this client reads, for the clients with a JSON file.
    pub const fn layout(self) -> Option<Layout> {
        match self {
            Self::ClaudeCode | Self::Cursor | Self::Omp => Some(Layout {
                key: "mcpServers",
                kind: LayoutKind::Plain { typed: true },
            }),
            Self::Amp => Some(Layout {
                key: "amp.mcpServers",
                kind: LayoutKind::Plain { typed: false },
            }),
            Self::VisualStudio | Self::Vscode | Self::VscodeInsiders => Some(Layout {
                key: "servers",
                kind: LayoutKind::Plain { typed: true },
            }),
            Self::Zed => Some(Layout {
                key: "context_servers",
                kind: LayoutKind::Plain { typed: false },
            }),
            Self::Opencode | Self::Kilo => Some(Layout {
                key: "mcp",
                kind: LayoutKind::Opencode,
            }),
            Self::Crush => Some(Layout {
                key: "mcp",
                kind: LayoutKind::Plain { typed: true },
            }),
            Self::Openclaw => Some(Layout {
                key: "mcp.servers",
                kind: LayoutKind::Plain { typed: false },
            }),
            Self::Copilot => Some(Layout {
                key: "mcpServers",
                kind: LayoutKind::Copilot,
            }),
            Self::Codex | Self::Grok | Self::Vibe | Self::Hermes | Self::Goose => None,
            _ => Some(Layout {
                key: "mcpServers",
                kind: LayoutKind::Plain { typed: false },
            }),
        }
    }

    /// Clients whose user path (`$HOME/<dir>/<file>`) and project path (`$CWD/<dir>/<file>`) match.
    const fn dot_client_path(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::AugmentCode => Some((".augment", "settings.json")),
            Self::Cursor => Some((".cursor", "mcp.json")),
            Self::Droid => Some((".factory", "mcp.json")),
            Self::GeminiCli => Some((".gemini", "settings.json")),
            Self::Qwen => Some((".qwen", "settings.json")),
            _ => None,
        }
    }

    /// Clients with a fixed relative path under `$HOME` that differs from their project path.
    const fn home_user_path(self) -> Option<&'static str> {
        match self {
            Self::AmazonQ => Some(".aws/amazonq/mcp.json"),
            Self::Antigravity => Some(".gemini/config/mcp_config.json"),
            Self::ClaudeCode => Some(".claude.json"),
            Self::Hermes => Some(".hermes/config.yaml"),
            Self::Kiro => Some(".kiro/settings/mcp.json"),
            Self::Openclaw => Some(".openclaw/openclaw.json"),
            Self::Pi => Some(".pi/agent/mcp.json"),
            Self::Plank => Some(".plank/.mcp.json"),
            Self::RovoDev => Some(".rovodev/mcp.json"),
            Self::VisualStudio => Some(".mcp.json"),
            Self::Warp => Some(".warp/.mcp.json"),
            _ => None,
        }
    }

    /// VS Code extension clients whose user config lives inside `Code/User/globalStorage/<id>/settings/`.
    const fn vscode_extension_id(self) -> Option<&'static str> {
        match self {
            Self::Cline => Some("saoudrizwan.claude-dev"),
            Self::RooCode => Some("rooveterinaryinc.roo-cline"),
            _ => None,
        }
    }

    /// Project paths (relative to `env.cwd`) that differ from dot-folder clients.
    const fn project_rel_path(self) -> Option<&'static str> {
        match self {
            Self::AmazonQ => Some(".amazonq/mcp.json"),
            Self::Antigravity => Some(".agents/mcp_config.json"),
            Self::ClaudeCode => Some(".mcp.json"),
            Self::Copilot => Some(".mcp.json"),
            Self::Grok => Some(".grok/config.toml"),
            Self::Kimi => Some(".kimi-code/mcp.json"),
            Self::Kiro => Some(".kiro/settings/mcp.json"),
            Self::Omp => Some(".omp/mcp.json"),
            Self::Pi => Some(".pi/mcp.json"),
            Self::Plank => Some(".mcp.json"),
            Self::RooCode => Some(".roo/mcp.json"),
            Self::Trae | Self::TraeCn => Some(".trae/mcp.json"),
            Self::Vibe => Some(".vibe/config.toml"),
            Self::Amp => Some(".amp/settings.json"),
            Self::Jetbrains => Some(".junie/mcp/mcp.json"),
            Self::McphubNvim => Some(".mcphub/servers.json"),
            Self::VisualStudio => Some(".mcp.json"),
            Self::Vscode | Self::VscodeInsiders => Some(".vscode/mcp.json"),
            Self::Warp => Some(".warp/.mcp.json"),
            _ => None,
        }
    }

    /// The user-level config file, or `None` where the client has none.
    pub fn user_path(self, env: &Env) -> Option<PathBuf> {
        if let Some((dir, file)) = self.dot_client_path() {
            return Some(env.home.join(dir).join(file));
        }
        if let Some(rel) = self.home_user_path() {
            return Some(join_rel(&env.home, rel));
        }
        if let Some(ext_id) = self.vscode_extension_id() {
            let settings_dir = app_support_base(env)
                .join("Code")
                .join("User")
                .join("globalStorage")
                .join(ext_id)
                .join("settings");
            let file = if self == Self::RooCode {
                let primary = settings_dir.join("mcp_settings.json");
                let legacy = settings_dir.join("cline_mcp_settings.json");
                if !primary.exists() && legacy.exists() {
                    legacy
                } else {
                    primary
                }
            } else {
                settings_dir.join("cline_mcp_settings.json")
            };
            return Some(file);
        }
        Some(match self {
            Self::AndroidStudio => return latest_android_studio_mcp_path(env),
            Self::AnythingLlm => app_support_base(env)
                .join("anythingllm-desktop")
                .join("storage")
                .join("plugins")
                .join("anythingllm_mcp_servers.json"),
            Self::Chatbox => app_support_base(env).join("chatbox").join("config.json"),
            Self::Crush => {
                if let Some(dir) = &env.crush_global_config {
                    dir.join("crush.json")
                } else {
                    match env.os {
                        Os::Windows => env.local_data_dir.join("crush").join("crush.json"),
                        Os::Mac | Os::Linux => env
                            .xdg_config_home
                            .as_deref()
                            .map_or_else(|| env.home.join(".config"), PathBuf::from)
                            .join("crush")
                            .join("crush.json"),
                    }
                }
            }
            Self::FiveIre => app_support_base(env).join("5ire").join("mcp.json"),
            Self::Oterm => env.oterm_data_dir.join("config.json"),
            Self::Goose => match env.os {
                Os::Windows => env
                    .config_dir
                    .join("Block")
                    .join("goose")
                    .join("config")
                    .join("config.yaml"),
                Os::Mac | Os::Linux => env.home.join(".config").join("goose").join("config.yaml"),
            },
            // Documented for macOS and Windows only; Linux builds are not covered.
            Self::ClaudeDesktop => match env.os {
                Os::Mac | Os::Windows => env
                    .config_dir
                    .join("Claude")
                    .join("claude_desktop_config.json"),
                Os::Linux => return None,
            },
            Self::Codex => env.codex_home.join("config.toml"),
            Self::Copilot => env.copilot_home.join("mcp-config.json"),
            Self::Grok => env.grok_home.join("config.toml"),
            Self::Kilo => json_or_jsonc_file(&env.home.join(".config").join("kilo"), "kilo"),
            Self::Kimi => {
                let primary = env.kimi_code_home.join("mcp.json");
                let legacy = env.home.join(".kimi").join("mcp.json");
                if !primary.exists()
                    && env.kimi_code_home == env.home.join(".kimi-code")
                    && legacy.exists()
                {
                    legacy
                } else {
                    primary
                }
            }
            Self::Omp => {
                let primary = env.home.join(".omp").join("agent").join("mcp.json");
                let legacy = env.home.join(".omp").join("mcp.json");
                if !primary.exists() && legacy.exists() {
                    legacy
                } else {
                    primary
                }
            }
            Self::Opencode => {
                json_or_jsonc_file(&env.home.join(".config").join("opencode"), "opencode")
            }
            // Documented for macOS and Windows only; Raycast has no Linux build.
            Self::Raycast => match env.os {
                Os::Mac => env
                    .home
                    .join(".config")
                    .join("raycast")
                    .join("mcp-config.json"),
                Os::Windows => env.config_dir.join("raycast").join("mcp-config.json"),
                Os::Linux => return None,
            },
            Self::Trae => join_rel(&app_support_base(env), "Trae/User/mcp.json"),
            Self::TraeCn => join_rel(&app_support_base(env), "Trae CN/User/mcp.json"),
            Self::Vibe => env.vibe_home.join("config.toml"),
            Self::Amp => match env.os {
                Os::Windows => env.config_dir.join("amp").join("settings.json"),
                Os::Mac | Os::Linux => env.home.join(".config").join("amp").join("settings.json"),
            },
            Self::Jan => env
                .data_dir
                .join("Jan")
                .join("data")
                .join("mcp_config.json"),
            Self::Jetbrains => env.home.join(".junie").join("mcp").join("mcp.json"),
            Self::LmStudio => env.home.join(".lmstudio").join("mcp.json"),
            Self::McphubNvim => match env.os {
                Os::Windows => env.config_dir.join("mcphub").join("servers.json"),
                Os::Mac | Os::Linux => env.home.join(".config").join("mcphub").join("servers.json"),
            },
            Self::Vscode => env.config_dir.join("Code").join("User").join("mcp.json"),
            Self::VscodeInsiders => env
                .config_dir
                .join("Code - Insiders")
                .join("User")
                .join("mcp.json"),
            Self::Windsurf => {
                let primary = match env.os {
                    Os::Windows => env.config_dir.join("devin").join("mcp_config.json"),
                    Os::Mac | Os::Linux => env
                        .home
                        .join(".config")
                        .join("devin")
                        .join("mcp_config.json"),
                };
                let legacy = env
                    .home
                    .join(".codeium")
                    .join("windsurf")
                    .join("mcp_config.json");
                if !primary.exists() && legacy.exists() {
                    legacy
                } else {
                    primary
                }
            }
            Self::Zed => match env.os {
                Os::Windows => env.config_dir.join("Zed").join("settings.json"),
                Os::Linux => env
                    .xdg_config_home
                    .clone()
                    .unwrap_or_else(|| env.home.join(".config"))
                    .join("zed")
                    .join("settings.json"),
                Os::Mac => env.home.join(".config").join("zed").join("settings.json"),
            },
            _ => return None,
        })
    }

    /// The project-level config file in the working folder, or `None` where there is none.
    pub fn project_path(self, env: &Env) -> Option<PathBuf> {
        if let Some((dir, file)) = self.dot_client_path() {
            return Some(env.cwd.join(dir).join(file));
        }
        if let Some(rel) = self.project_rel_path() {
            return Some(join_rel(&env.cwd, rel));
        }
        match self {
            Self::Crush => {
                let hidden = env.cwd.join(".crush.json");
                if hidden.exists() {
                    Some(hidden)
                } else {
                    Some(env.cwd.join("crush.json"))
                }
            }
            Self::Opencode => Some(json_or_jsonc_file(&env.cwd, "opencode")),
            Self::Kilo => Some(json_or_jsonc_file(&env.cwd.join(".kilo"), "kilo")),
            _ => None,
        }
    }

    /// Whether this client is installed on the machine `env` describes.
    ///
    /// Installed means its user config file is there, or a folder that belongs to
    /// the client (not the home folder and not the shared config folder), or its
    /// program (`claude`, `codex`, `grok`, `kiro-cli`, `kiro`, or `code`) is on `PATH`.
    pub fn detected(self, env: &Env) -> bool {
        if let Some(path) = self.user_path(env)
            && (path.exists() || config_folder_exists(env, &path))
        {
            return true;
        }
        self.programs()
            .iter()
            .any(|program| env.find_program(program).is_some())
    }
}

fn join_rel(base: &std::path::Path, rel: &str) -> PathBuf {
    let mut path = base.to_path_buf();
    for segment in rel.split('/') {
        path.push(segment);
    }
    path
}

fn app_support_base(env: &Env) -> PathBuf {
    match env.os {
        Os::Mac => env.home.join("Library").join("Application Support"),
        Os::Windows => env.config_dir.clone(),
        Os::Linux => env.home.join(".config"),
    }
}

fn latest_android_studio_mcp_path(env: &Env) -> Option<PathBuf> {
    let google_dir = app_support_base(env).join("Google");
    let entries = match std::fs::read_dir(&google_dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return None,
        Err(err) => {
            tracing::debug!(path = %google_dir.display(), error = %err, "cannot scan Android Studio config dir");
            return None;
        }
    };
    let mut best: Option<(String, PathBuf)> = None;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("AndroidStudio") && entry.path().is_dir() {
            let candidate = entry.path().join("mcp.json");
            if best
                .as_ref()
                .is_none_or(|(prev, _)| name.as_str() > prev.as_str())
            {
                best = Some((name, candidate));
            }
        }
    }
    best.map(|(_, path)| path)
}

/// Whether a folder of `file` that belongs to this client, and not to every
/// program, is already there.
fn config_folder_exists(env: &Env, file: &std::path::Path) -> bool {
    let mut dir = file.parent();
    while let Some(current) = dir {
        if is_shared_root(env, current) {
            return false;
        }
        if current.exists() {
            return true;
        }
        dir = current.parent();
    }
    false
}

/// Home and the shared config folders. A client is not "installed" merely
/// because one of these exists.
fn is_shared_root(env: &Env, path: &std::path::Path) -> bool {
    path == env.home
        || path == env.config_dir
        || path == env.data_dir
        || env.xdg_config_home.as_deref() == Some(path)
        || path == env.home.join(".config")
}

/// `<stem>.json` in `dir`, or `<stem>.jsonc` that is there instead.
fn json_or_jsonc_file(dir: &std::path::Path, stem: &str) -> PathBuf {
    let json = dir.join(format!("{stem}.json"));
    let jsonc = dir.join(format!("{stem}.jsonc"));
    if !json.exists() && jsonc.exists() {
        jsonc
    } else {
        json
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
                object.insert("command".to_owned(), spec.command.clone().into());
                object.insert("args".to_owned(), strings_value(&spec.args));
                if !spec.env.is_empty() {
                    object.insert("env".to_owned(), map_value(&spec.env));
                }
            }
            LayoutKind::Opencode => {
                object.insert("type".to_owned(), "local".into());
                let mut command = vec![spec.command.clone()];
                command.extend(spec.args.iter().cloned());
                object.insert("command".to_owned(), strings_value(&command));
                if !spec.env.is_empty() {
                    object.insert("environment".to_owned(), map_value(&spec.env));
                }
                object.insert("enabled".to_owned(), true.into());
            }
            LayoutKind::Copilot => {
                object.insert("type".to_owned(), "local".into());
                object.insert("tools".to_owned(), strings_value(&["*".to_owned()]));
                object.insert("command".to_owned(), spec.command.clone().into());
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

/// `read(value)` for a key that is there, the default for one that is not, and `None` for a
/// key whose value `read` cannot make sense of.
fn optional<T: Default>(value: Option<&Value>, read: fn(&Value) -> Option<T>) -> Option<T> {
    match value {
        None => Some(T::default()),
        Some(value) => read(value),
    }
}

/// Resolves client ID strings into deduplicated [`Client`] values, returning a descriptive error
/// listing unknown IDs when any entry does not match.
///
/// # Errors
/// Returns an error message when `requested` is empty or contains an unknown client ID.
pub fn parse_client_ids(requested: &[String]) -> Result<Vec<Client>, String> {
    if requested.is_empty() {
        return Err(format!(
            "name at least one client; the known clients are: {}",
            Client::known_ids()
        ));
    }
    let mut clients = Vec::new();
    let mut unknown = Vec::new();
    for name in requested {
        match Client::from_id(name) {
            Some(client) if clients.contains(&client) => {}
            Some(client) => clients.push(client),
            None => unknown.push(format!("`{name}`")),
        }
    }
    if !unknown.is_empty() {
        return Err(format!(
            "unknown client {}; the known clients are: {}",
            unknown.join(", "),
            Client::known_ids()
        ));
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
        Err(msg) => {
            let _ = writeln!(err, "mcp-dock-lib-rs: {msg}");
            Err(2)
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_client_is_found_by_its_id() {
        for client in Client::ALL {
            assert_eq!(Client::from_id(client.id()), Some(client));
        }
        assert_eq!(Client::from_id("windsurf"), Some(Client::Windsurf));
        assert_eq!(Client::from_id("Cursor"), None);
        // Verify common aliases
        assert_eq!(Client::from_id("claude-code"), Some(Client::ClaudeCode));
        assert_eq!(Client::from_id("gemini-cli"), Some(Client::GeminiCli));
        assert_eq!(Client::from_id("github-copilot"), Some(Client::Copilot));
        assert_eq!(Client::from_id("factory-droid"), Some(Client::Droid));
        assert_eq!(Client::from_id("augment"), Some(Client::AugmentCode));
        assert_eq!(Client::from_id("roo"), Some(Client::RooCode));
        assert_eq!(Client::from_id("mistral-vibe"), Some(Client::Vibe));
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

    // The expected paths are written with `/`, as a Unix path is.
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
        assert_eq!(
            Client::Cursor.user_path(&env),
            Some(PathBuf::from("/r/home/.cursor/mcp.json"))
        );
        assert_eq!(
            Client::GeminiCli.user_path(&env),
            Some(PathBuf::from("/r/home/.gemini/settings.json"))
        );
        assert_eq!(
            Client::Codex.user_path(&env),
            Some(PathBuf::from("/r/home/.codex/config.toml"))
        );
        assert_eq!(
            Client::Grok.user_path(&env),
            Some(PathBuf::from("/r/home/.grok/config.toml"))
        );
        assert_eq!(
            Client::Opencode.user_path(&env),
            Some(PathBuf::from("/r/home/.config/opencode/opencode.json"))
        );
        assert_eq!(
            Client::ClaudeCode.user_path(&env),
            Some(PathBuf::from("/r/home/.claude.json"))
        );
        assert_eq!(
            Client::Antigravity.user_path(&env),
            Some(PathBuf::from("/r/home/.gemini/config/mcp_config.json"))
        );
        assert_eq!(
            Client::Antigravity.project_path(&env),
            Some(PathBuf::from("/r/project/.agents/mcp_config.json"))
        );
        assert_eq!(Client::Antigravity.program(), Some("agy"));
        assert_eq!(
            Client::AugmentCode.user_path(&env),
            Some(PathBuf::from("/r/home/.augment/settings.json"))
        );
        assert_eq!(
            Client::Copilot.user_path(&env),
            Some(PathBuf::from("/r/home/.copilot/mcp-config.json"))
        );
        assert_eq!(
            Client::Copilot.project_path(&env),
            Some(PathBuf::from("/r/project/.mcp.json"))
        );
        assert_eq!(
            Client::Droid.user_path(&env),
            Some(PathBuf::from("/r/home/.factory/mcp.json"))
        );
        assert_eq!(
            Client::Hermes.user_path(&env),
            Some(PathBuf::from("/r/home/.hermes/config.yaml"))
        );
        assert_eq!(
            Client::Kilo.user_path(&env),
            Some(PathBuf::from("/r/home/.config/kilo/kilo.json"))
        );
        assert_eq!(
            Client::Kilo.project_path(&env),
            Some(PathBuf::from("/r/project/.kilo/kilo.json"))
        );
        assert_eq!(
            Client::Kimi.user_path(&env),
            Some(PathBuf::from("/r/home/.kimi-code/mcp.json"))
        );
        assert_eq!(
            Client::Kimi.project_path(&env),
            Some(PathBuf::from("/r/project/.kimi-code/mcp.json"))
        );
        assert_eq!(
            Client::Kiro.user_path(&env),
            Some(PathBuf::from("/r/home/.kiro/settings/mcp.json"))
        );
        assert_eq!(
            Client::Kiro.project_path(&env),
            Some(PathBuf::from("/r/project/.kiro/settings/mcp.json"))
        );
        assert_eq!(
            Client::Omp.user_path(&env),
            Some(PathBuf::from("/r/home/.omp/agent/mcp.json"))
        );
        assert_eq!(
            Client::Omp.project_path(&env),
            Some(PathBuf::from("/r/project/.omp/mcp.json"))
        );
        assert_eq!(
            Client::Openclaw.user_path(&env),
            Some(PathBuf::from("/r/home/.openclaw/openclaw.json"))
        );
        assert_eq!(
            Client::Pi.user_path(&env),
            Some(PathBuf::from("/r/home/.pi/agent/mcp.json"))
        );
        assert_eq!(
            Client::Pi.project_path(&env),
            Some(PathBuf::from("/r/project/.pi/mcp.json"))
        );
        assert_eq!(
            Client::Plank.user_path(&env),
            Some(PathBuf::from("/r/home/.plank/.mcp.json"))
        );
        assert_eq!(
            Client::Plank.project_path(&env),
            Some(PathBuf::from("/r/project/.mcp.json"))
        );
        assert_eq!(
            Client::Qwen.user_path(&env),
            Some(PathBuf::from("/r/home/.qwen/settings.json"))
        );
        assert_eq!(
            Client::Vibe.user_path(&env),
            Some(PathBuf::from("/r/home/.vibe/config.toml"))
        );
        assert_eq!(
            Client::Vibe.project_path(&env),
            Some(PathBuf::from("/r/project/.vibe/config.toml"))
        );
        assert_eq!(
            Client::Warp.user_path(&env),
            Some(PathBuf::from("/r/home/.warp/.mcp.json"))
        );
        assert_eq!(
            Client::Warp.project_path(&env),
            Some(PathBuf::from("/r/project/.warp/.mcp.json"))
        );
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
