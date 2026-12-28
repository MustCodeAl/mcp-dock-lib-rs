# Supported Clients

Every path and schema in `mcp-dock-lib-rs` is checked against the client's own documentation. Tools without a documented standalone config file are placed in [OS Integrations & External Bridges](os-and-bridges.md) instead of guessing paths.

## Google Antigravity (first-class target)

`Client::Antigravity` (aliases: `agy`, `google-antigravity`) covers the Antigravity App, IDE, CLI, and IDE extensions:

- User config: `~/.gemini/config/mcp_config.json` (`%USERPROFILE%\.gemini\config\mcp_config.json` on Windows)
- Project config: `.agents/mcp_config.json`
- Remote JSON format: uses `"serverUrl"` (emitted automatically by `antigravity_remote_setup` and `ServerTarget::to_remote_json_for(Client::Antigravity)`)
- Native plugin bundles: `PluginTarget::Antigravity` generates `.antigravity-plugin/plugin.json`, `mcp_config.json`, `rules/`, `skills/`, and `agents/`

```rust
let snippet = mcp_dock_lib_rs::antigravity_remote_setup(
    "my-tool",
    "https://mcp.example.com/mcp",
    &mcp_dock_lib_rs::AuthKind::None,
);
```

## Native clients (46)

### Querying paths & installing to custom paths

Retrieve any client's resolved config path, backup path, CLI binary path, symlink target, or Unix permissions — or write into a custom path (such as a VS Code named profile or Finder-located Raycast config):

```rust
let env = mcp_dock_lib_rs::Env::detect()?;
let path = mcp_dock_lib_rs::client_config_path(&env, mcp_dock_lib_rs::Client::Antigravity, mcp_dock_lib_rs::Scope::User);
let info = mcp_dock_lib_rs::client_install_info(&env, mcp_dock_lib_rs::Client::Cursor, mcp_dock_lib_rs::Scope::User);
let report = mcp_dock_lib_rs::dock("my-tool", ["mcp"]).install_to_path(
    mcp_dock_lib_rs::Client::Vscode,
    std::path::Path::new("/path/to/profile/mcp.json"),
)?;
```

Multi-platform base directories resolved via `mcp_dock_lib_rs::Env`:
- `<AppSupport>` / `<Config>`: macOS `~/Library/Application Support`, Windows `%APPDATA%`, Linux `~/.config`
- `<LocalData>`: macOS `~/Library/Application Support`, Windows `%LOCALAPPDATA%`, Linux `~/.local/share`
- `<Data>`: macOS `~/Library/Application Support`, Windows `%APPDATA%`, Linux `~/.local/share`

### IDEs

| ID | Client | Format / Key | User Path | Project Path |
| --- | --- | --- | --- | --- |
| `android-studio` | Android Studio | JSON (`mcpServers`) | Latest `Google/AndroidStudio*/mcp.json` | None |
| `antigravity` | Google Antigravity | JSON (`mcpServers` / `serverUrl`) | `~/.gemini/config/mcp_config.json` | `.agents/mcp_config.json` |
| `cursor` | Cursor | JSON (`mcpServers`) | `~/.cursor/mcp.json` | `.cursor/mcp.json` |
| `jetbrains` | JetBrains (Junie / RustRover / IntelliJ / etc.) | JSON (`mcpServers`) | `~/.junie/mcp/mcp.json` | `.junie/mcp/mcp.json` |
| `trae` | Trae | JSON (`mcpServers`) | `<AppSupport>/Trae/User/mcp.json` | `.trae/mcp.json` |
| `trae-cn` | Trae CN | JSON (`mcpServers`) | `<AppSupport>/Trae CN/User/mcp.json` | `.trae/mcp.json` |
| `visual-studio` | Visual Studio | JSON (`servers`) | `~/.mcp.json` (`%USERPROFILE%\.mcp.json`) | `.mcp.json` |
| `vscode` | Visual Studio Code | JSON (`servers`) | `<Config>/Code/User/mcp.json` | `.vscode/mcp.json` |
| `vscode-insiders` | VS Code Insiders | JSON (`servers`) | `<Config>/Code - Insiders/User/mcp.json` | `.vscode/mcp.json` |
| `windsurf` | Windsurf (Devin) | JSON (`mcpServers`) | `~/.config/devin/mcp_config.json` (fallback `~/.codeium/windsurf/mcp_config.json`) | None |

### Neovim & editors

| ID | Client | Category | Format / Key | User Path | Project Path |
| --- | --- | --- | --- | --- | --- |
| `mcphub-nvim` | MCPHub (Neovim) | `neovim` | JSON (`mcpServers`) | `~/.config/mcphub/servers.json` | `.mcphub/servers.json` |
| `zed` | Zed | `editor` | JSON (`context_servers`) | `~/.config/zed/settings.json` (XDG on Linux, `%APPDATA%\Zed` on Win) | None |

### IDE extensions

| ID | Client | Format / Key | User Path | Project Path |
| --- | --- | --- | --- | --- |
| `auggie` | AugmentCode | JSON (`mcpServers`) | `~/.augment/settings.json` | `.augment/settings.json` |
| `cline` | Cline | JSON (`mcpServers`) | `<AppSupport>/Code/User/globalStorage/saoudrizwan.claude-dev/settings/cline_mcp_settings.json` | None |
| `kilo` | Kilo CLI | JSON/JSONC (`mcp`) | `~/.config/kilo/kilo.json[c]` | `.kilo/kilo.json[c]` |
| `roo-code` | Roo Code | JSON (`mcpServers`) | `<AppSupport>/Code/User/globalStorage/rooveterinaryinc.roo-cline/settings/mcp_settings.json` (fallback `cline_mcp_settings.json`) | `.roo/mcp.json` |

### CLIs

| ID | Client | Format / Key | User Path | Project Path |
| --- | --- | --- | --- | --- |
| `amazon-q` | Amazon Q Developer | JSON (`mcpServers`) | `~/.aws/amazonq/mcp.json` | `.amazonq/mcp.json` |
| `amp` | Amp | JSON (literal `amp.mcpServers`) | `~/.config/amp/settings.json` | `.amp/settings.json` |
| `claude` | Claude Code | `claude mcp` CLI | `~/.claude.json` | `.mcp.json` |
| `codex` | OpenAI Codex CLI | `codex mcp` CLI or TOML (`mcp_servers`) | `$CODEX_HOME/config.toml` | `.codex/config.toml` |
| `copilot` | GitHub Copilot CLI | JSON (`mcpServers`, `type: local`) | `$COPILOT_HOME/mcp-config.json` | `.mcp.json` |
| `droid` | Factory Droid | JSON (`mcpServers`) | `~/.factory/mcp.json` | `.factory/mcp.json` |
| `gemini` | Gemini CLI | JSON (`mcpServers`) | `~/.gemini/settings.json` | `.gemini/settings.json` |
| `goose` | Block Goose | YAML (`extensions:`) | `~/.config/goose/config.yaml` (`%APPDATA%\Block\goose\config\config.yaml` on Win) | None |
| `grok` | Grok Build | TOML (`[mcp_servers.*]`) | `$GROK_HOME/config.toml` | `.grok/config.toml` |
| `hermes` | Hermes | YAML (`mcp_servers:`) | `~/.hermes/config.yaml` | None |
| `kimi` | Kimi CLI | JSON (`mcpServers`) | `$KIMI_CODE_HOME/mcp.json` (fallback `~/.kimi/mcp.json`) | `.kimi-code/mcp.json` |
| `kiro` | Kiro | JSON (`mcpServers`) | `~/.kiro/settings/mcp.json` | `.kiro/settings/mcp.json` |
| `omp` | Oh My Pi | JSON (`mcpServers`, `type: stdio`) | `~/.omp/agent/mcp.json` (fallback `~/.omp/mcp.json`) | `.omp/mcp.json` |
| `openclaw` | OpenClaw | JSON (`mcp.servers`) | `~/.openclaw/openclaw.json` | None |
| `opencode` | opencode | JSON/JSONC (`mcp`) | `~/.config/opencode/opencode.json[c]` | `opencode.json[c]` |
| `pi` | Pi | JSON (`mcpServers`) | `~/.pi/agent/mcp.json` | `.pi/mcp.json` |
| `plank` | Plank | JSON (`mcpServers`) | `~/.plank/.mcp.json` | `.mcp.json` |
| `qwen` | Qwen Code | JSON (`mcpServers`) | `~/.qwen/settings.json` | `.qwen/settings.json` |
| `rovodev` | Atlassian Rovo Dev | JSON (`mcpServers`) | `~/.rovodev/mcp.json` | None |
| `vibe` | Mistral Vibe | TOML (`[[mcp_servers]]`) | `$VIBE_HOME/config.toml` | `.vibe/config.toml` |

### Terminals

| ID | Client | Format / Key | User Path | Project Path |
| --- | --- | --- | --- | --- |
| `crush` | Charmbracelet Crush | JSON (`mcp`, `type: stdio`) | `$CRUSH_GLOBAL_CONFIG/crush.json` or `<XDG>/crush/crush.json` (Win: `%LOCALAPPDATA%\crush\crush.json`) | `crush.json` / `.crush.json` |
| `oterm` | oterm (Ollama Terminal) | JSON (`mcpServers`) | `$OTERM_DATA_DIR/config.json` or `<Data>/oterm/config.json` | None |
| `warp` | Warp | JSON (`mcpServers`) | `~/.warp/.mcp.json` | `.warp/.mcp.json` |

### Desktop apps & launchers

| ID | Client | Format / Key | User Path |
| --- | --- | --- | --- |
| `anythingllm` | AnythingLLM Desktop | JSON (`mcpServers`) | `<AppSupport>/anythingllm-desktop/storage/plugins/anythingllm_mcp_servers.json` |
| `chatbox` | Chatbox | JSON (`mcpServers`, UI/deep-link warning) | `<AppSupport>/chatbox/config.json` (Chatbox primarily manages MCP in Settings → MCP or `chatbox://mcp/install?server=<base64>`) |
| `claude-desktop` | Claude Desktop | JSON (`mcpServers`) | macOS/Windows `<Config>/Claude/claude_desktop_config.json` (`None` on Linux) |
| `5ire` | 5ire | JSON (`mcpServers`) | `<AppSupport>/5ire/mcp.json` (macOS `Application Support/5ire`, Win `%APPDATA%\5ire`, Linux `~/.config/5ire`) |
| `jan` | Jan | JSON (`mcpServers`) | `<Data>/Jan/data/mcp_config.json` |
| `lm-studio` | LM Studio | JSON (`mcpServers`) | `~/.lmstudio/mcp.json` |
| `raycast` | Raycast | JSON (`mcpServers`, Finder-path warning) | Raycast manages live `mcp-config.json` in extension storage (`Manage MCP Servers → Show Config File in Finder`; pass to `install_to_path`). Default staging path: macOS `~/.config/raycast/mcp-config.json`, Win `%APPDATA%\raycast\mcp-config.json` (`None` on Linux) |

## Online web clients, workflow builders & cloud SDKs (18)

`mcp_dock_lib_rs::ecosystem::web_clients::generate_web_client_setup(client, name, endpoint_url, &auth)` (also re-exported at crate root) produces ready-to-paste snippets, ordered UI steps, auth instructions, and loopback warnings for cloud-hosted platforms:

`ClaudeWeb`, `ChatGptWeb`, `OpenWebUi`, `LibreChat`, `TypingMind`, `LobeChat`, `AnythingLlmWeb`, `Perplexity`, `MistralLeChat`, `GrokWeb`, `Dust`, `N8n`, `Dify`, `Flowise`, `Langflow`, `Zapier`, `VercelAiSdk`, `CloudflareAgents`.

## Docker MCP Toolkit

```rust
let spec = mcp_dock_lib_rs::DockerServerSpec::new("my-tool", "ghcr.io/org/my-tool:1.0.0")
    .args(["mcp"])
    .env("LOG_LEVEL", "info");
let report = mcp_dock_lib_rs::install_docker_server(
    &env,
    "local",
    &spec,
    mcp_dock_lib_rs::DryRunMode::Apply,
)?;
```
