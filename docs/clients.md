# Supported Clients

Every path and schema in `mcp-dock` is checked against the client's own documentation. Tools without a documented standalone config file are placed in [OS Integrations & External Bridges](os-and-bridges.md) instead of guessing paths.

## Google Antigravity (first-class target)

`Client::Antigravity` (aliases: `agy`, `google-antigravity`) covers the Antigravity App, IDE, CLI, and IDE extensions:

- User config: `~/.gemini/config/mcp_config.json` (`%USERPROFILE%\.gemini\config\mcp_config.json` on Windows)
- Project config: `.agents/mcp_config.json`
- Remote JSON format: uses `"serverUrl"` (emitted automatically by `antigravity_remote_setup` and `ServerTarget::to_remote_json_for(Client::Antigravity)`)
- Native plugin bundles: `PluginTarget::Antigravity` generates `.antigravity-plugin/plugin.json`, `mcp_config.json`, `rules/`, `skills/`, and `agents/`

```rust
let snippet = mcp_dock::antigravity_remote_setup(
    "my-tool",
    "https://mcp.example.com/mcp",
    &mcp_dock::AuthKind::None,
);
```

## Native clients (42)

### IDEs

| ID | Client | Format / Key | User Path | Project Path |
| --- | --- | --- | --- | --- |
| `android-studio` | Android Studio | JSON (`mcpServers`) | Latest `Google/AndroidStudio*/mcp.json` | None |
| `antigravity` | Google Antigravity | JSON (`mcpServers` / `serverUrl`) | `~/.gemini/config/mcp_config.json` | `.agents/mcp_config.json` |
| `cursor` | Cursor | JSON (`mcpServers`) | `~/.cursor/mcp.json` | `.cursor/mcp.json` |
| `jetbrains` | JetBrains (Junie / RustRover / IntelliJ / etc.) | JSON (`mcpServers`) | `~/.junie/mcp/mcp.json` | `.junie/mcp/mcp.json` |
| `trae` | Trae | JSON (`mcpServers`) | `<AppSupport>/Trae/User/mcp.json` | `.trae/mcp.json` |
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
| `roo-code` | Roo Code | JSON (`mcpServers`) | `<AppSupport>/Code/User/globalStorage/rooveterinaryinc.roo-cline/settings/cline_mcp_settings.json` | None |

### CLIs

| ID | Client | Format / Key | User Path | Project Path |
| --- | --- | --- | --- | --- |
| `amazon-q` | Amazon Q Developer | JSON (`mcpServers`) | `~/.aws/amazonq/mcp.json` | `.amazonq/mcp.json` |
| `amp` | Amp | JSON (literal `amp.mcpServers`) | `~/.config/amp/settings.json` | `.amp/settings.json` |
| `claude` | Claude Code | `claude mcp` CLI | `~/.claude.json` | `.mcp.json` |
| `codex` | OpenAI Codex CLI | `codex mcp` CLI or TOML (`mcp_servers`) | `$CODEX_HOME/config.toml` | None |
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
| `vibe` | Mistral Vibe | TOML (`[[mcp_servers]]`) | `$VIBE_HOME/config.toml` | `.vibe/config.toml` |

### Terminals

| ID | Client | Format / Key | User Path | Project Path |
| --- | --- | --- | --- | --- |
| `warp` | Warp | JSON (`mcpServers`) | `~/.warp/.mcp.json` | `.warp/.mcp.json` |

### Desktop apps & launchers

| ID | Client | Format / Key | User Path |
| --- | --- | --- | --- |
| `anythingllm` | AnythingLLM Desktop | JSON (`mcpServers`) | `<AppSupport>/anythingllm-desktop/storage/plugins/anythingllm_mcp_servers.json` |
| `chatbox` | Chatbox | JSON (`mcpServers`) | `~/.config/chatbox/config.json` (`%APPDATA%\chatbox\config.json` on Win) |
| `claude-desktop` | Claude Desktop | JSON (`mcpServers`) | macOS/Windows `<Config>/Claude/claude_desktop_config.json` (`None` on Linux) |
| `5ire` | 5ire | JSON (`mcpServers`) | `~/.config/5ire/mcp.json` (`%APPDATA%\5ire\mcp.json` on Win) |
| `jan` | Jan | JSON (`mcpServers`) | `<Data>/Jan/data/mcp_config.json` |
| `lm-studio` | LM Studio | JSON (`mcpServers`) | `~/.lmstudio/mcp.json` |
| `raycast` | Raycast | JSON (`mcpServers`) | macOS `~/.config/raycast/mcp-config.json`, Windows `%APPDATA%\raycast\mcp-config.json` (`None` on Linux) |

## Online web clients, workflow builders & cloud SDKs (18)

`mcp_dock::web_clients::generate_web_client_setup(client, name, endpoint_url, &auth)` produces ready-to-paste snippets, ordered UI steps, auth instructions, and loopback warnings for cloud-hosted platforms:

`ClaudeWeb`, `ChatGptWeb`, `OpenWebUi`, `LibreChat`, `TypingMind`, `LobeChat`, `AnythingLlmWeb`, `Perplexity`, `MistralLeChat`, `GrokWeb`, `Dust`, `N8n`, `Dify`, `Flowise`, `Langflow`, `Zapier`, `VercelAiSdk`, `CloudflareAgents`.

## Docker MCP Toolkit

```rust
let spec = mcp_dock::docker::DockerServerSpec::new("my-tool", "ghcr.io/org/my-tool:1.0.0")
    .args(["mcp"])
    .env("LOG_LEVEL", "info");
let report = mcp_dock::docker::install_docker_server(&env, "local", &spec, false)?;
```
