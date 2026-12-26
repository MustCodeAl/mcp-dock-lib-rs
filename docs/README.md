# mcp-dock-lib-rs Documentation

`mcp-dock-lib-rs` lets any Rust MCP server (built with `rmcp`, `rust-mcp-sdk`, or any standalone binary) install, inspect, sync, audit, and repair MCP configurations across the ecosystem with a few lines of code.

## Guides

| Guide | What it covers |
| --- | --- |
| [Getting Started](getting-started.md) | `Cargo.toml` setup, `prelude`, `Dock` / `Dockable` / `ClientSet` / `DockSummary`, declarative macros (`dock!`, `dock_install!`, `dock_server!`, `dock_audit!`), optional features (`rmcp`, `rmcp-router`, `openapi`, `rust-mcp-sdk`, `tui`). |
| [Supported Clients](clients.md) | Every verified native client (46 total, including Google Antigravity, Trae, Trae CN, Warp, Crush, oterm, Rovo Dev), multi-platform path lookup (`client_config_path`, `install_to_path`), Docker MCP Toolkit, and 18 online web/workflow/SDK clients. |
| [Audit, Errors, Security & Integrity](audit-errors-and-security.md) | Post-install verification (`verify_install`, `install_and_verify_detected`), zero-config `audit_all_clients`, OS keychain & `${ENV_VAR}` secret management (`secrets`), `diagnose`/`doctor_fix`, compiler-style `ErrorReport`, secret redaction, atomic `0o600` writes, backup/restore, tool integrity snapshots, and token budgets. |
| [OS Integrations & External Bridges](os-and-bridges.md) | Windows `odr.exe`, macOS `launchd` / Xcode `xcrun mcpbridge`, Linux `systemd --user`, `iTerm2`, `Zellij`, `Tabby`, `Windows Terminal`, `tmux/termcp`, `Continue.dev`, `Emacs`, `Cherry Studio`, `Msty`, and 9 reverse-engineering / decompiler bridges (`Ghidra`, `IDA`, `Binary Ninja`, `Radare2`, `iaito`, `Rizin`, `Cutter`, `JADX`, `Frida`). |
| [Harnesses, Plugins & Cross-Agent Hub](harnesses-and-coop.md) | Multi-client harness generation, `.antigravity-plugin` / `.claude-plugin` / `.cursor-plugin` / `.codex-plugin` bundles, companion rules/skills/agents, and the zero-dependency `mcp_dock_hub.py` coordination server. |

## Core design guarantees

- **Atomic writes & backups**: Existing configs are copied to `<file>.bak-mcp-install` before replacement; temporary files are flushed, fsynced, and renamed into place. Newly created files on Unix use mode `0o600`.
- **Comment preservation**: JSONC files (with `//` or `/* */` comments) are never stripped silently; `mcp-dock-lib-rs` refuses to rewrite them and prints a copy-paste snippet. TOML and YAML edits preserve comments and unrelated keys.
- **Symlink safety**: Homebrew and dotfile-manager symlinks are preserved rather than replaced with ephemeral Cellar paths.
- **Hermetic testing**: All path lookups derive from `mcp_dock_lib_rs::Env`, so tests run against `Env::rooted(temp_dir, os)` without touching real user configs.
- **No `unsafe`, no panics in library code**: `unsafe_code = "forbid"`, `unwrap_used = "deny"`, `expect_used = "deny"`, and `panic = "deny"` are enforced in `Cargo.toml`.
