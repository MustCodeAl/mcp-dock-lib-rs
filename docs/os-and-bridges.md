# OS Integrations & External Bridges

## Native OS integrations (`mcp_dock_lib_rs::ecosystem::os_integrations`)

Inspect available OS MCP tooling without spawning subprocesses:

```rust
let caps = mcp_dock_lib_rs::detect_os_capabilities(&env);
```

### Windows On-Device Agent Registry (`odr.exe`)

- `generate_odr_manifest(&spec)`: emits `manifest_version: "1.0"` JSON with `_meta.com.microsoft` flags (`code_signed`, `tool_definitions_fixed`).
- `odr_add_manifest_command(path)`, `odr_add_uri_command(uri)`, `odr_remove_command(name)`, `odr_list_command()`.

### macOS

- `generate_launchd_plist(label, &target)`: user LaunchAgent `.plist` with `Umask` `63` (`0o077`), `RunAtLoad`, and `KeepAlive`.
- `xcode_mcpbridge_snippet(client)`: native Xcode 26+ `xcrun mcpbridge` snippet.

### Linux

- `generate_systemd_user_unit(name, description, &target)`: hardened `systemd --user` unit with `UMask=0077`, `NoNewPrivileges=true`, `PrivateTmp=true`, and `ProtectSystem=strict`.

## External tool & decompiler / RE bridges (`mcp_dock_lib_rs::ecosystem::integrations`)

Some tools expose sessions *to* MCP clients (or persist MCP state inside internal databases/YAML sequences/Lisp config) instead of reading a standalone `mcp.json`. `mcp_dock_lib_rs::ecosystem::integrations::ALL` catalogs 19 verified bridges without inventing config paths:

| ID | Tool | Kind | Upstream bridge |
| --- | --- | --- | --- |
| `iterm2` | iTerm2 | `TerminalBridge` | `iterm-mcp` / `iterm2-mcp-server` (requires iTerm2 Python API) |
| `zellij` | Zellij | `TerminalBridge` | Zellij CLI / multiplexer MCP bridge (stdio) |
| `tabby` | Tabby Terminal | `TerminalBridge` | `tabby-mcp-stdio` / Tabby MCP plugin |
| `windows-terminal` | Windows Terminal | `TerminalBridge` | Windows ODR (`odr.exe`) or local stdio bridge |
| `termcp` | tmux / TTY Bridge | `TerminalBridge` | `tmux-mcp` / local stdio TTY bridge |
| `continue` | Continue.dev | `EditorPlugin` | YAML sequences in `~/.continue/config.yaml` or `.continue/mcpServers/*.yaml` |
| `xcode` | Xcode 26+ | `PlatformBridge` | `xcrun mcpbridge` |
| `emacs` | Emacs | `EditorPlugin` | `mcp.el` (`render_emacs_mcp_el_snippet`) |
| `cherry-studio` | Cherry Studio | `UiImportApp` | UI `Import from JSON` (`mcpServers`) |
| `msty` | Msty Studio | `UiImportApp` | Toolbox UI import |
| `ghidra` | Ghidra | `ReverseEngineering` | `LaurieWired/GhidraMCP` |
| `ida-pro` | IDA Pro / Free | `ReverseEngineering` | `mrexodia/ida-pro-mcp` or `HexRaysSA/ida-mcp` |
| `binary-ninja` | Binary Ninja | `ReverseEngineering` | `MCPPhalanx/binaryninja-mcp` or `fosdickio/binary_ninja_mcp` |
| `radare2` | Radare2 | `ReverseEngineering` | `radareorg/radare2-mcp` (`r2pm -r r2mcp`) |
| `iaito` | iaito (radare2 Qt GUI) | `ReverseEngineering` | `radareorg/radare2-mcp` over `r2pipe` |
| `rizin` | Rizin | `ReverseEngineering` | `rizinorg/rizin-mcp` |
| `cutter` | Cutter (Rizin Qt GUI) | `ReverseEngineering` | `ap425q/CutterMCP` or `restkhz/CutterMCP-plus` |
| `jadx` | JADX | `ReverseEngineering` | `zinja-coder/jadx-ai-mcp` |
| `frida` | Frida | `ReverseEngineering` | `dnakov/frida-mcp` |

Every reverse-engineering integration carries a loopback-only and VM/container isolation warning for untrusted binaries.

```rust
let re_tools = mcp_dock_lib_rs::filter_by_kind(mcp_dock_lib_rs::IntegrationKind::ReverseEngineering);
let installed = mcp_dock_lib_rs::detect_installed_tools(&env);
let guide = mcp_dock_lib_rs::render_setup_markdown(re_tools[0], mcp_dock_lib_rs::Client::Antigravity);
```
