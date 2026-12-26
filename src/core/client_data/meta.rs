//! Static metadata table describing all 46 supported MCP clients.

use crate::client_paths::{EnvDirKind, ProjectPathRule, UserPathRule};

#[derive(Clone, Copy)]
pub(crate) enum MetaCategory {
    Ide,
    Neovim,
    Editor,
    Extension,
    Cli,
    Terminal,
    App,
}

#[derive(Clone, Copy)]
pub(crate) enum MetaKind {
    Json,
    ClaudeCli,
    Codex,
    Toml,
    TomlArray,
    Yaml,
    GooseYaml,
}

#[derive(Clone, Copy)]
pub(crate) enum MetaLayoutKind {
    PlainUntyped,
    PlainTyped,
    Opencode,
    Copilot,
}

pub(crate) struct ClientMeta {
    pub(crate) id: &'static str,
    pub(crate) category: MetaCategory,
    pub(crate) title: &'static str,
    pub(crate) docs: &'static str,
    pub(crate) kind: MetaKind,
    pub(crate) how: &'static str,
    pub(crate) programs: &'static [&'static str],
    pub(crate) no_project_reason: &'static str,
    pub(crate) layout: Option<(&'static str, MetaLayoutKind)>,
    pub(crate) user_path: UserPathRule,
    pub(crate) project_path: ProjectPathRule,
}

const DEFAULT_NO_PROJECT: &str = "it keeps no project config";
const PLAIN_MCP_SERVERS: Option<(&str, MetaLayoutKind)> =
    Some(("mcpServers", MetaLayoutKind::PlainUntyped));
const TYPED_MCP_SERVERS: Option<(&str, MetaLayoutKind)> =
    Some(("mcpServers", MetaLayoutKind::PlainTyped));
const TYPED_SERVERS: Option<(&str, MetaLayoutKind)> = Some(("servers", MetaLayoutKind::PlainTyped));
const OPENCODE_MCP: Option<(&str, MetaLayoutKind)> = Some(("mcp", MetaLayoutKind::Opencode));

const HOW_JSON_MCP_SERVERS: &str = "JSON, key mcpServers";
const HOW_JSON_SERVERS_STDIO: &str = "JSON, key servers (type stdio)";
const HOW_JSON_MCP_LOCAL: &str = "JSON, key mcp (type local)";

const fn plain_json(
    id: &'static str,
    category: MetaCategory,
    title: &'static str,
    docs: &'static str,
    programs: &'static [&'static str],
    user_path: UserPathRule,
    project_path: ProjectPathRule,
) -> ClientMeta {
    ClientMeta {
        id,
        category,
        title,
        docs,
        kind: MetaKind::Json,
        how: HOW_JSON_MCP_SERVERS,
        programs,
        no_project_reason: DEFAULT_NO_PROJECT,
        layout: PLAIN_MCP_SERVERS,
        user_path,
        project_path,
    }
}

pub(crate) const ALIASES: &[(&str, usize)] = &[
    ("amazonq", 0),
    ("q", 0),
    ("agy", 3),
    ("google-antigravity", 3),
    ("anything-llm", 4),
    ("augment", 5),
    ("claude-code", 7),
    ("github-copilot", 11),
    ("factory-droid", 14),
    ("gemini-cli", 16),
    ("roo", 35),
    ("rovo-dev", 36),
    ("acli", 36),
    ("mistral-vibe", 39),
    ("vs", 40),
];

pub(crate) const CLIENTS: [ClientMeta; 46] = [
    // 0: AmazonQ
    plain_json(
        "amazon-q",
        MetaCategory::Cli,
        "Amazon Q Developer",
        "https://docs.aws.amazon.com/amazonq/latest/qdeveloper-ug/command-line-mcp.html",
        &["q"],
        UserPathRule::HomeRel(".aws/amazonq/mcp.json"),
        ProjectPathRule::Rel(".amazonq/mcp.json"),
    ),
    // 1: Amp
    ClientMeta {
        id: "amp",
        category: MetaCategory::Cli,
        title: "Amp",
        docs: "https://ampcode.com/manual#mcp",
        kind: MetaKind::Json,
        how: "JSON, key amp.mcpServers",
        programs: &["amp"],
        no_project_reason: DEFAULT_NO_PROJECT,
        layout: Some(("amp.mcpServers", MetaLayoutKind::PlainUntyped)),
        user_path: UserPathRule::WinConfigOrHomeDotConfig {
            win_rel: "amp/settings.json",
            unix_rel: "amp/settings.json",
        },
        project_path: ProjectPathRule::Rel(".amp/settings.json"),
    },
    // 2: AndroidStudio
    plain_json(
        "android-studio",
        MetaCategory::Ide,
        "Android Studio",
        "https://developer.android.com/studio/gemini/configure-mcp",
        &[],
        UserPathRule::AndroidStudio,
        ProjectPathRule::None,
    ),
    // 3: Antigravity
    plain_json(
        "antigravity",
        MetaCategory::Ide,
        "Google Antigravity",
        "https://antigravity.google/docs/mcp",
        &["agy"],
        UserPathRule::HomeRel(".gemini/config/mcp_config.json"),
        ProjectPathRule::Rel(".agents/mcp_config.json"),
    ),
    // 4: AnythingLlm
    plain_json(
        "anythingllm",
        MetaCategory::App,
        "AnythingLLM Desktop",
        "https://docs.anythingllm.com/mcp-compatibility/overview",
        &[],
        UserPathRule::AppSupportRel(
            "anythingllm-desktop/storage/plugins/anythingllm_mcp_servers.json",
        ),
        ProjectPathRule::None,
    ),
    // 5: AugmentCode
    plain_json(
        "auggie",
        MetaCategory::Extension,
        "AugmentCode",
        "https://docs.augmentcode.com/",
        &["auggie"],
        UserPathRule::DotFolder(".augment", "settings.json"),
        ProjectPathRule::DotFolder(".augment", "settings.json"),
    ),
    // 6: Chatbox
    plain_json(
        "chatbox",
        MetaCategory::App,
        "Chatbox",
        "https://chatboxai.app/en/help-center/mcp",
        &[],
        UserPathRule::AppSupportRel("chatbox/config.json"),
        ProjectPathRule::None,
    ),
    // 7: ClaudeCode
    ClientMeta {
        id: "claude",
        category: MetaCategory::Cli,
        title: "Claude Code",
        docs: "https://code.claude.com/docs/en/mcp",
        kind: MetaKind::ClaudeCli,
        how: "claude mcp add-json / claude mcp remove",
        programs: &["claude"],
        no_project_reason: DEFAULT_NO_PROJECT,
        layout: TYPED_MCP_SERVERS,
        user_path: UserPathRule::HomeRel(".claude.json"),
        project_path: ProjectPathRule::Rel(".mcp.json"),
    },
    // 8: ClaudeDesktop
    plain_json(
        "claude-desktop",
        MetaCategory::App,
        "Claude Desktop",
        "https://modelcontextprotocol.io/quickstart/user",
        &[],
        UserPathRule::MacWinConfigDirRel("Claude/claude_desktop_config.json"),
        ProjectPathRule::None,
    ),
    // 9: Cline
    ClientMeta {
        id: "cline",
        category: MetaCategory::Extension,
        title: "Cline",
        docs: "https://github.com/cline/cline",
        kind: MetaKind::Json,
        how: HOW_JSON_MCP_SERVERS,
        programs: &[],
        no_project_reason: "it uses global extension settings only",
        layout: PLAIN_MCP_SERVERS,
        user_path: UserPathRule::VscodeExt {
            ext_id: "saoudrizwan.claude-dev",
            primary: "cline_mcp_settings.json",
            legacy: None,
        },
        project_path: ProjectPathRule::None,
    },
    // 10: Codex
    ClientMeta {
        id: "codex",
        category: MetaCategory::Cli,
        title: "OpenAI Codex CLI",
        docs: "https://developers.openai.com/codex/mcp",
        kind: MetaKind::Codex,
        how: "codex mcp add / remove, else config.toml (table mcp_servers)",
        programs: &["codex"],
        no_project_reason: "Codex registrations use in its user config only",
        layout: None,
        user_path: UserPathRule::EnvDir(EnvDirKind::Codex),
        project_path: ProjectPathRule::None,
    },
    // 11: Copilot
    ClientMeta {
        id: "copilot",
        category: MetaCategory::Cli,
        title: "GitHub Copilot",
        docs: "https://docs.github.com/en/copilot/",
        kind: MetaKind::Json,
        how: "JSON, key mcpServers (type local)",
        programs: &["copilot"],
        no_project_reason: DEFAULT_NO_PROJECT,
        layout: Some(("mcpServers", MetaLayoutKind::Copilot)),
        user_path: UserPathRule::EnvDir(EnvDirKind::Copilot),
        project_path: ProjectPathRule::Rel(".mcp.json"),
    },
    // 12: Crush
    ClientMeta {
        id: "crush",
        category: MetaCategory::Terminal,
        title: "Charmbracelet Crush",
        docs: "https://github.com/charmbracelet/crush",
        kind: MetaKind::Json,
        how: "JSON, key mcp (type stdio)",
        programs: &["crush"],
        no_project_reason: DEFAULT_NO_PROJECT,
        layout: Some(("mcp", MetaLayoutKind::PlainTyped)),
        user_path: UserPathRule::Crush,
        project_path: ProjectPathRule::Crush,
    },
    // 13: Cursor
    ClientMeta {
        id: "cursor",
        category: MetaCategory::Ide,
        title: "Cursor",
        docs: "https://cursor.com/docs/context/mcp",
        kind: MetaKind::Json,
        how: HOW_JSON_MCP_SERVERS,
        programs: &[],
        no_project_reason: DEFAULT_NO_PROJECT,
        layout: TYPED_MCP_SERVERS,
        user_path: UserPathRule::DotFolder(".cursor", "mcp.json"),
        project_path: ProjectPathRule::DotFolder(".cursor", "mcp.json"),
    },
    // 14: Droid
    plain_json(
        "droid",
        MetaCategory::Cli,
        "Factory Droid",
        "https://factory.ai/docs/droid",
        &["droid"],
        UserPathRule::DotFolder(".factory", "mcp.json"),
        ProjectPathRule::DotFolder(".factory", "mcp.json"),
    ),
    // 15: FiveIre
    plain_json(
        "5ire",
        MetaCategory::App,
        "5ire",
        "https://5ire.app/",
        &[],
        UserPathRule::AppSupportRel("5ire/mcp.json"),
        ProjectPathRule::None,
    ),
    // 16: GeminiCli
    plain_json(
        "gemini",
        MetaCategory::Cli,
        "Gemini CLI",
        "https://github.com/google-gemini/gemini-cli/blob/main/docs/tools/mcp-server.md",
        &["gemini"],
        UserPathRule::DotFolder(".gemini", "settings.json"),
        ProjectPathRule::DotFolder(".gemini", "settings.json"),
    ),
    // 17: Goose
    ClientMeta {
        id: "goose",
        category: MetaCategory::Cli,
        title: "Block Goose",
        docs: "https://block.github.io/goose/docs/getting-started/using-extensions/",
        kind: MetaKind::GooseYaml,
        how: "YAML, key extensions",
        programs: &["goose"],
        no_project_reason: DEFAULT_NO_PROJECT,
        layout: None,
        user_path: UserPathRule::WinConfigOrHomeDotConfig {
            win_rel: "Block/goose/config/config.yaml",
            unix_rel: "goose/config.yaml",
        },
        project_path: ProjectPathRule::None,
    },
    // 18: Grok
    ClientMeta {
        id: "grok",
        category: MetaCategory::Cli,
        title: "Grok Build",
        docs: "https://docs.x.ai/build/features/mcp-servers and https://docs.x.ai/build/settings",
        kind: MetaKind::Toml,
        how: "config.toml (table mcp_servers)",
        programs: &["grok"],
        no_project_reason: DEFAULT_NO_PROJECT,
        layout: None,
        user_path: UserPathRule::EnvDir(EnvDirKind::Grok),
        project_path: ProjectPathRule::Rel(".grok/config.toml"),
    },
    // 19: Hermes
    ClientMeta {
        id: "hermes",
        category: MetaCategory::Cli,
        title: "Hermes",
        docs: "https://hermes-agent.nousresearch.com/docs/user-guide/features/mcp/",
        kind: MetaKind::Yaml,
        how: "YAML, key mcp_servers",
        programs: &["hermes"],
        no_project_reason: DEFAULT_NO_PROJECT,
        layout: None,
        user_path: UserPathRule::HomeRel(".hermes/config.yaml"),
        project_path: ProjectPathRule::None,
    },
    // 20: Jan
    plain_json(
        "jan",
        MetaCategory::App,
        "Jan",
        "https://jan.ai/docs/mcp",
        &[],
        UserPathRule::EnvDir(EnvDirKind::Jan),
        ProjectPathRule::None,
    ),
    // 21: Jetbrains
    plain_json(
        "jetbrains",
        MetaCategory::Ide,
        "JetBrains (Junie / AI Assistant)",
        "https://www.jetbrains.com/help/junie/mcp.html",
        &[
            "junie",
            "idea",
            "rustrover",
            "webstorm",
            "pycharm",
            "goland",
            "clion",
        ],
        UserPathRule::HomeRel(".junie/mcp/mcp.json"),
        ProjectPathRule::Rel(".junie/mcp/mcp.json"),
    ),
    // 22: Kilo
    ClientMeta {
        id: "kilo",
        category: MetaCategory::Extension,
        title: "Kilo CLI",
        docs: "https://kilo.ai/docs/automate/mcp/using-in-kilo-code",
        kind: MetaKind::Json,
        how: HOW_JSON_MCP_LOCAL,
        programs: &["kilo"],
        no_project_reason: DEFAULT_NO_PROJECT,
        layout: OPENCODE_MCP,
        user_path: UserPathRule::HomeJsonOrJsonc {
            dir_rel: ".config/kilo",
            stem: "kilo",
        },
        project_path: ProjectPathRule::JsonOrJsonc {
            dir_rel: Some(".kilo"),
            stem: "kilo",
        },
    },
    // 23: Kimi
    plain_json(
        "kimi",
        MetaCategory::Cli,
        "Kimi CLI",
        "https://www.kimi.com/coding/docs/en/kimi-cli.html",
        &["kimi"],
        UserPathRule::EnvDir(EnvDirKind::Kimi),
        ProjectPathRule::Rel(".kimi-code/mcp.json"),
    ),
    // 24: Kiro
    plain_json(
        "kiro",
        MetaCategory::Cli,
        "Kiro",
        "https://kiro.dev/docs/mcp/",
        &["kiro-cli", "kiro"],
        UserPathRule::HomeRel(".kiro/settings/mcp.json"),
        ProjectPathRule::Rel(".kiro/settings/mcp.json"),
    ),
    // 25: LmStudio
    plain_json(
        "lm-studio",
        MetaCategory::App,
        "LM Studio",
        "https://lmstudio.ai/docs/app/mcp",
        &[],
        UserPathRule::HomeRel(".lmstudio/mcp.json"),
        ProjectPathRule::None,
    ),
    // 26: McphubNvim
    plain_json(
        "mcphub-nvim",
        MetaCategory::Neovim,
        "MCPHub (Neovim)",
        "https://ravitemer.github.io/mcphub.nvim/",
        &[],
        UserPathRule::WinConfigOrHomeDotConfig {
            win_rel: "mcphub/servers.json",
            unix_rel: "mcphub/servers.json",
        },
        ProjectPathRule::Rel(".mcphub/servers.json"),
    ),
    // 27: Omp
    ClientMeta {
        id: "omp",
        category: MetaCategory::Cli,
        title: "Oh My Pi (OMP)",
        docs: "https://github.com/can1357/oh-my-pi",
        kind: MetaKind::Json,
        how: "JSON, key mcpServers (type stdio)",
        programs: &["omp"],
        no_project_reason: DEFAULT_NO_PROJECT,
        layout: TYPED_MCP_SERVERS,
        user_path: UserPathRule::HomeWithLegacy {
            primary_rel: ".omp/agent/mcp.json",
            legacy_rel: ".omp/mcp.json",
        },
        project_path: ProjectPathRule::Rel(".omp/mcp.json"),
    },
    // 28: Opencode
    ClientMeta {
        id: "opencode",
        category: MetaCategory::Cli,
        title: "opencode",
        docs: "https://opencode.ai/docs/mcp-servers/ and https://opencode.ai/docs/config/",
        kind: MetaKind::Json,
        how: HOW_JSON_MCP_LOCAL,
        programs: &[],
        no_project_reason: DEFAULT_NO_PROJECT,
        layout: OPENCODE_MCP,
        user_path: UserPathRule::HomeJsonOrJsonc {
            dir_rel: ".config/opencode",
            stem: "opencode",
        },
        project_path: ProjectPathRule::JsonOrJsonc {
            dir_rel: None,
            stem: "opencode",
        },
    },
    // 29: Openclaw
    ClientMeta {
        id: "openclaw",
        category: MetaCategory::Cli,
        title: "openclaw",
        docs: "https://docs.openclaw.ai/",
        kind: MetaKind::Json,
        how: "JSON, key mcp.servers",
        programs: &["openclaw"],
        no_project_reason: DEFAULT_NO_PROJECT,
        layout: Some(("mcp.servers", MetaLayoutKind::PlainUntyped)),
        user_path: UserPathRule::HomeRel(".openclaw/openclaw.json"),
        project_path: ProjectPathRule::None,
    },
    // 30: Oterm
    plain_json(
        "oterm",
        MetaCategory::Terminal,
        "oterm (Ollama Terminal)",
        "https://ggozad.github.io/oterm/mcp/",
        &["oterm"],
        UserPathRule::EnvDir(EnvDirKind::Oterm),
        ProjectPathRule::None,
    ),
    // 31: Pi
    plain_json(
        "pi",
        MetaCategory::Cli,
        "Pi",
        "https://pi.dev",
        &["pi"],
        UserPathRule::HomeRel(".pi/agent/mcp.json"),
        ProjectPathRule::Rel(".pi/mcp.json"),
    ),
    // 32: Plank
    plain_json(
        "plank",
        MetaCategory::Cli,
        "Plank",
        "https://plank-agent.dev/",
        &["plank"],
        UserPathRule::HomeRel(".plank/.mcp.json"),
        ProjectPathRule::Rel(".mcp.json"),
    ),
    // 33: Qwen
    plain_json(
        "qwen",
        MetaCategory::Cli,
        "Qwen Code",
        "https://qwenlm.github.io/qwen-code-docs/",
        &["qwen"],
        UserPathRule::DotFolder(".qwen", "settings.json"),
        ProjectPathRule::DotFolder(".qwen", "settings.json"),
    ),
    // 34: Raycast
    ClientMeta {
        id: "raycast",
        category: MetaCategory::App,
        title: "Raycast",
        docs: "https://manual.raycast.com/model-context-protocol",
        kind: MetaKind::Json,
        how: HOW_JSON_MCP_SERVERS,
        programs: &[],
        no_project_reason: "Raycast stores MCP servers in a single user config (mcp-config.json), not per project",
        layout: PLAIN_MCP_SERVERS,
        user_path: UserPathRule::Raycast,
        project_path: ProjectPathRule::None,
    },
    // 35: RooCode
    plain_json(
        "roo-code",
        MetaCategory::Extension,
        "Roo Code",
        "https://github.com/RooVetGit/Roo-Code",
        &[],
        UserPathRule::VscodeExt {
            ext_id: "rooveterinaryinc.roo-cline",
            primary: "mcp_settings.json",
            legacy: Some("cline_mcp_settings.json"),
        },
        ProjectPathRule::Rel(".roo/mcp.json"),
    ),
    // 36: RovoDev
    plain_json(
        "rovodev",
        MetaCategory::Cli,
        "Atlassian Rovo Dev",
        "https://support.atlassian.com/rovo/docs/work-with-mcp-in-rovo-dev-cli/",
        &["acli"],
        UserPathRule::HomeRel(".rovodev/mcp.json"),
        ProjectPathRule::None,
    ),
    // 37: Trae
    plain_json(
        "trae",
        MetaCategory::Ide,
        "Trae",
        "https://trae.ai/docs/mcp",
        &["trae"],
        UserPathRule::AppSupportRel("Trae/User/mcp.json"),
        ProjectPathRule::Rel(".trae/mcp.json"),
    ),
    // 38: TraeCn
    plain_json(
        "trae-cn",
        MetaCategory::Ide,
        "Trae CN",
        "https://docs.trae.cn/",
        &["trae"],
        UserPathRule::AppSupportRel("Trae CN/User/mcp.json"),
        ProjectPathRule::Rel(".trae/mcp.json"),
    ),
    // 39: Vibe
    ClientMeta {
        id: "vibe",
        category: MetaCategory::Cli,
        title: "Mistral Vibe",
        docs: "https://docs.mistral.ai/",
        kind: MetaKind::TomlArray,
        how: "config.toml ([[mcp_servers]] array)",
        programs: &["vibe"],
        no_project_reason: DEFAULT_NO_PROJECT,
        layout: None,
        user_path: UserPathRule::EnvDir(EnvDirKind::Vibe),
        project_path: ProjectPathRule::Rel(".vibe/config.toml"),
    },
    // 40: VisualStudio
    ClientMeta {
        id: "visual-studio",
        category: MetaCategory::Ide,
        title: "Visual Studio",
        docs: "https://learn.microsoft.com/en-us/visualstudio/ide/mcp-servers",
        kind: MetaKind::Json,
        how: HOW_JSON_SERVERS_STDIO,
        programs: &[],
        no_project_reason: DEFAULT_NO_PROJECT,
        layout: TYPED_SERVERS,
        user_path: UserPathRule::HomeRel(".mcp.json"),
        project_path: ProjectPathRule::Rel(".mcp.json"),
    },
    // 41: Vscode
    ClientMeta {
        id: "vscode",
        category: MetaCategory::Ide,
        title: "Visual Studio Code",
        docs: "https://code.visualstudio.com/docs/copilot/customization/mcp-servers and https://code.visualstudio.com/docs/configure/profiles",
        kind: MetaKind::Json,
        how: HOW_JSON_SERVERS_STDIO,
        programs: &["code"],
        no_project_reason: DEFAULT_NO_PROJECT,
        layout: TYPED_SERVERS,
        user_path: UserPathRule::ConfigDirRel("Code/User/mcp.json"),
        project_path: ProjectPathRule::Rel(".vscode/mcp.json"),
    },
    // 42: VscodeInsiders
    ClientMeta {
        id: "vscode-insiders",
        category: MetaCategory::Ide,
        title: "Visual Studio Code Insiders",
        docs: "https://code.visualstudio.com/docs/copilot/chat/mcp-servers",
        kind: MetaKind::Json,
        how: HOW_JSON_SERVERS_STDIO,
        programs: &["code-insiders"],
        no_project_reason: DEFAULT_NO_PROJECT,
        layout: TYPED_SERVERS,
        user_path: UserPathRule::ConfigDirRel("Code - Insiders/User/mcp.json"),
        project_path: ProjectPathRule::Rel(".vscode/mcp.json"),
    },
    // 43: Warp
    plain_json(
        "warp",
        MetaCategory::Terminal,
        "Warp",
        "https://docs.warp.dev/features/mcp",
        &["warp"],
        UserPathRule::HomeRel(".warp/.mcp.json"),
        ProjectPathRule::Rel(".warp/.mcp.json"),
    ),
    // 44: Windsurf
    plain_json(
        "windsurf",
        MetaCategory::Ide,
        "Windsurf (Devin)",
        "https://docs.windsurf.com/windsurf/cascade/mcp",
        &["windsurf"],
        UserPathRule::Windsurf,
        ProjectPathRule::None,
    ),
    // 45: Zed
    ClientMeta {
        id: "zed",
        category: MetaCategory::Editor,
        title: "Zed",
        docs: "https://zed.dev/docs/ai/mcp and https://github.com/zed-industries/zed/blob/main/docs/src/configuring-zed.md",
        kind: MetaKind::Json,
        how: "JSON, key context_servers",
        programs: &[],
        no_project_reason: "Zed's documentation does not say that .zed/settings.json can hold context_servers",
        layout: Some(("context_servers", MetaLayoutKind::PlainUntyped)),
        user_path: UserPathRule::Zed,
        project_path: ProjectPathRule::None,
    },
];

pub(crate) const fn get(index: usize) -> &'static ClientMeta {
    &CLIENTS[index]
}
