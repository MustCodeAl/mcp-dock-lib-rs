//! Verified catalog of external tool, terminal, launcher, editor, and decompiler/RE MCP bridges.
//!
//! Distinguishes tools that do NOT ship their own native `mcp.json` client config (such as iTerm2,
//! Zellij, Tabby, Windows Terminal, tmux/termcp, Continue.dev YAML sequences, Xcode, Emacs, Cherry
//! Studio, Msty, Ghidra, IDA Pro, Binary Ninja, Radare2, iaito, Rizin, Cutter, JADX, and Frida)
//! from native MCP client targets in [`crate::core::client::Client`]. Zero paths are invented.

use serde::Serialize;

use crate::core::client::Client;
use crate::core::env::Env;
use crate::core::protocol::ServerTarget;

/// Broad category of an external MCP bridge or tool integration.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum IntegrationKind {
    /// Decompiler, disassembler, or dynamic instrumentation framework.
    ReverseEngineering,
    /// Terminal session bridge (exposes panes/REPLs to MCP clients).
    TerminalBridge,
    /// Native OS/IDE developer bridge (e.g. Xcode `xcrun mcpbridge`).
    PlatformBridge,
    /// Editor plugin requiring Elisp or manual snippet import.
    EditorPlugin,
    /// Desktop app whose MCP config lives inside internal DB/UI import rather than a plain file.
    UiImportApp,
}

/// Verified metadata and loopback-safe setup recipe for one external tool integration.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct ExternalToolIntegration {
    /// Short stable identifier.
    pub id: &'static str,
    /// Human-readable display name.
    pub title: &'static str,
    /// Category of integration.
    pub kind: IntegrationKind,
    /// Executable names checked on `PATH` during auto-detection.
    pub probe_binaries: &'static [&'static str],
    /// Recommended MCP server package or bridge description.
    pub recommended_bridge: &'static str,
    /// Verified upstream repository or docs URL.
    pub docs_url: &'static str,
    /// Concise prerequisite or setup note.
    pub setup_note: &'static str,
    /// Optional safety warning (e.g. VM isolation for untrusted binaries).
    pub security_warning: Option<&'static str>,
}

const RE_WARNING: &str = "Run decompiler/instrumentation MCP servers on loopback only (127.0.0.1 or stdio) and inside a VM/container when inspecting untrusted binaries.";

/// Verified catalog of external tool, terminal, launcher, editor, and decompiler MCP integrations.
pub const ALL: &[ExternalToolIntegration] = &[
    ExternalToolIntegration {
        id: "iterm2",
        title: "iTerm2 (Python API Terminal Bridge)",
        kind: IntegrationKind::TerminalBridge,
        probe_binaries: &["python3"],
        recommended_bridge: "npx -y iterm-mcp (or sumchattering/iterm2-mcp-server)",
        docs_url: "https://github.com/ferrislucas/iterm-mcp",
        setup_note: "iTerm2 does not read a native mcp.json client config file. Enable Settings -> General -> Magic -> Enable Python API for multi-pane bridges, then register `iterm-mcp` inside your MCP clients (Antigravity, Claude Desktop, Cursor, etc.).",
        security_warning: Some(
            "Terminal MCP bridges can send arbitrary commands and control sequences to active shells; approve destructive tool calls explicitly.",
        ),
    },
    ExternalToolIntegration {
        id: "zellij",
        title: "Zellij (Terminal Multiplexer MCP Bridge)",
        kind: IntegrationKind::TerminalBridge,
        probe_binaries: &["zellij"],
        recommended_bridge: "Zellij CLI / multiplexer MCP bridge (stdio)",
        docs_url: "https://zellij.dev/documentation/",
        setup_note: "Zellij does not read a native mcp.json file; expose panes/tabs to MCP clients by registering a Zellij MCP bridge server in your AI client.",
        security_warning: Some(
            "Terminal multiplexer bridges can write keystrokes into live panes; review destructive actions before approving.",
        ),
    },
    ExternalToolIntegration {
        id: "tabby",
        title: "Tabby Terminal (Plugin / Bridge)",
        kind: IntegrationKind::TerminalBridge,
        probe_binaries: &["tabby"],
        recommended_bridge: "tabby-mcp-stdio / Tabby MCP plugin",
        docs_url: "https://tabby.sh/",
        setup_note: "Tabby Terminal manages plugins inside its app plugin manager rather than a standalone mcp.json file; install a Tabby MCP bridge plugin and connect your MCP client over loopback/stdio.",
        security_warning: Some(
            "Terminal MCP bridges can execute commands in active tabs; bind to loopback/stdio only.",
        ),
    },
    ExternalToolIntegration {
        id: "windows-terminal",
        title: "Windows Terminal (ODR / Shell Bridge)",
        kind: IntegrationKind::TerminalBridge,
        probe_binaries: &["wt", "wt.exe"],
        recommended_bridge: "Windows ODR (`odr.exe`) or local stdio terminal bridge",
        docs_url: "https://learn.microsoft.com/en-us/windows/ai/mcp/overview",
        setup_note: "Windows Terminal does not read a standalone mcp.json config; on Windows 11, register MCP servers through Windows On-Device Registry (`odr.exe`, see `os_integrations`) or a local stdio bridge.",
        security_warning: Some(
            "Restrict terminal bridges to loopback/stdio and require explicit approval for shell writes.",
        ),
    },
    ExternalToolIntegration {
        id: "termcp",
        title: "tmux / TTY Terminal Bridge (termcp / tmux-mcp)",
        kind: IntegrationKind::TerminalBridge,
        probe_binaries: &["tmux"],
        recommended_bridge: "npx -y tmux-mcp (or local stdio TTY bridge)",
        docs_url: "https://github.com/tmux/tmux",
        setup_note: "Expose active tmux sessions/panes to Antigravity, Claude Code, Cursor, or Warp by registering a stdio tmux MCP bridge server.",
        security_warning: Some(
            "A tmux MCP bridge can send input to any attached tmux pane; scope sessions carefully.",
        ),
    },
    ExternalToolIntegration {
        id: "continue",
        title: "Continue.dev (YAML Sequence Config)",
        kind: IntegrationKind::EditorPlugin,
        probe_binaries: &["cn"],
        recommended_bridge: "~/.continue/config.yaml or .continue/mcpServers/*.yaml",
        docs_url: "https://docs.continue.dev/customize/deep-dives/mcp",
        setup_note: "Continue uses YAML sequences (`mcpServers: - name: ...`) in `~/.continue/config.yaml` or per-server `.yaml` files inside `.continue/mcpServers/` (Agent Mode only).",
        security_warning: None,
    },
    ExternalToolIntegration {
        id: "xcode",
        title: "Xcode 26+ (Native mcpbridge)",
        kind: IntegrationKind::PlatformBridge,
        probe_binaries: &["xcrun"],
        recommended_bridge: "xcrun mcpbridge",
        docs_url: "https://developer.apple.com/documentation/xcode/",
        setup_note: "Enable Xcode -> Settings -> Intelligence -> Allow External Agents to Use Xcode Tools, then install `xcrun mcpbridge` into your MCP clients.",
        security_warning: None,
    },
    ExternalToolIntegration {
        id: "emacs",
        title: "Emacs (mcp.el / gptel)",
        kind: IntegrationKind::EditorPlugin,
        probe_binaries: &["emacs"],
        recommended_bridge: "mcp.el (configured in init.el)",
        docs_url: "https://github.com/lizqwerscott/mcp.el",
        setup_note: "Configure MCP servers inside `init.el` via `mcp-hub-servers` rather than overwriting Lisp config automatically.",
        security_warning: None,
    },
    ExternalToolIntegration {
        id: "cherry-studio",
        title: "Cherry Studio (UI Import / Export)",
        kind: IntegrationKind::UiImportApp,
        probe_binaries: &[],
        recommended_bridge: "Settings -> MCP Servers -> Import from JSON",
        docs_url: "https://docs.cherry-ai.com/",
        setup_note: "Cherry Studio persists MCP servers inside its internal app database rather than a standalone editable JSON file; generate a snippet with `mcpServers` and import it via UI.",
        security_warning: None,
    },
    ExternalToolIntegration {
        id: "msty",
        title: "Msty Studio (Toolbox UI Import)",
        kind: IntegrationKind::UiImportApp,
        probe_binaries: &[],
        recommended_bridge: "Toolbox -> MCP Tools -> Add Server",
        docs_url: "https://docs.msty.ai/",
        setup_note: "Msty manages MCP connections inside its Toolbox UI store; paste the stdio command or remote Streamable HTTP URL directly.",
        security_warning: None,
    },
    ExternalToolIntegration {
        id: "ghidra",
        title: "Ghidra (GhidraMCP)",
        kind: IntegrationKind::ReverseEngineering,
        probe_binaries: &["ghidraRun", "analyzeHeadless"],
        recommended_bridge: "LaurieWired/GhidraMCP (plugin + local Python stdio bridge)",
        docs_url: "https://github.com/LaurieWired/GhidraMCP",
        setup_note: "Install the GhidraMCP extension inside Ghidra, start the loopback plugin server, and point your MCP client at the local Python bridge.",
        security_warning: Some(RE_WARNING),
    },
    ExternalToolIntegration {
        id: "ida-pro",
        title: "IDA Pro / IDA Free (ida-pro-mcp / Hex-Rays ida-mcp)",
        kind: IntegrationKind::ReverseEngineering,
        probe_binaries: &["ida64", "ida", "idat64"],
        recommended_bridge: "mrexodia/ida-pro-mcp or HexRaysSA/ida-mcp",
        docs_url: "https://github.com/mrexodia/ida-pro-mcp",
        setup_note: "Install the IDAPython plugin into IDA's `plugins/` folder and connect via loopback RPC or stdio bridge.",
        security_warning: Some(RE_WARNING),
    },
    ExternalToolIntegration {
        id: "binary-ninja",
        title: "Binary Ninja (binaryninja-mcp)",
        kind: IntegrationKind::ReverseEngineering,
        probe_binaries: &["binaryninja"],
        recommended_bridge: "MCPPhalanx/binaryninja-mcp or fosdickio/binary_ninja_mcp",
        docs_url: "https://github.com/MCPPhalanx/binaryninja-mcp",
        setup_note: "Install via Binary Ninja Plugin Manager or checkout into plugins/ to expose HLIL/LLIL and cross-references over loopback.",
        security_warning: Some(RE_WARNING),
    },
    ExternalToolIntegration {
        id: "radare2",
        title: "Radare2 (radare2-mcp / r2mcp)",
        kind: IntegrationKind::ReverseEngineering,
        probe_binaries: &["r2", "radare2", "r2mcp"],
        recommended_bridge: "radareorg/radare2-mcp (install via `r2pm -Uci r2mcp`)",
        docs_url: "https://github.com/radareorg/radare2-mcp",
        setup_note: "Runs natively over stdio (`r2pm -r r2mcp`), HTTP (`r2mcp -H <port>`), or as an r2 core plugin (`r2mcp start`). Pair with `r2ghidra` for decompilation.",
        security_warning: Some(RE_WARNING),
    },
    ExternalToolIntegration {
        id: "iaito",
        title: "iaito (Official radare2 Qt GUI via r2mcp)",
        kind: IntegrationKind::ReverseEngineering,
        probe_binaries: &["iaito"],
        recommended_bridge: "radareorg/radare2-mcp connected to iaito via r2pipe",
        docs_url: "https://github.com/radareorg/iaito",
        setup_note: "iaito is the official radare2 Qt GUI (succeeding Cutter for radare2). Connect `r2mcp` (`r2pm -Uci r2mcp`) over r2pipe or run it as a core plugin inside iaito.",
        security_warning: Some(RE_WARNING),
    },
    ExternalToolIntegration {
        id: "rizin",
        title: "Rizin (rizin-mcp)",
        kind: IntegrationKind::ReverseEngineering,
        probe_binaries: &["rizin", "rz-bin"],
        recommended_bridge: "rizinorg/rizin-mcp",
        docs_url: "https://github.com/rizinorg/rizin-mcp",
        setup_note: "Official Rust-based MCP server exposing Rizin disassembly and `rz-ghidra`/`jsdec` decompilation over stdio.",
        security_warning: Some(RE_WARNING),
    },
    ExternalToolIntegration {
        id: "cutter",
        title: "Cutter (Rizin Qt GUI via CutterMCP)",
        kind: IntegrationKind::ReverseEngineering,
        probe_binaries: &["cutter", "Cutter"],
        recommended_bridge: "ap425q/CutterMCP or restkhz/CutterMCP-plus (Cutter Python plugin)",
        docs_url: "https://github.com/ap425q/CutterMCP",
        setup_note: "Install the CutterMCP Python plugin inside Cutter's plugins directory to expose the active GUI analysis session to MCP clients over loopback.",
        security_warning: Some(RE_WARNING),
    },
    ExternalToolIntegration {
        id: "jadx",
        title: "JADX Android Decompiler (jadx-ai-mcp)",
        kind: IntegrationKind::ReverseEngineering,
        probe_binaries: &["jadx", "jadx-gui"],
        recommended_bridge: "zinja-coder/jadx-ai-mcp",
        docs_url: "https://github.com/zinja-coder/jadx-ai-mcp",
        setup_note: "Install the JADX plugin and connect the stdio bridge to decompile APK/DEX classes and inspect manifests.",
        security_warning: Some(RE_WARNING),
    },
    ExternalToolIntegration {
        id: "frida",
        title: "Frida Dynamic Instrumentation (frida-mcp)",
        kind: IntegrationKind::ReverseEngineering,
        probe_binaries: &["frida", "frida-ps"],
        recommended_bridge: "dnakov/frida-mcp",
        docs_url: "https://github.com/dnakov/frida-mcp",
        setup_note: "Exposes Frida spawn/attach/script injection over stdio for dynamic analysis workflows.",
        security_warning: Some(RE_WARNING),
    },
];

/// Returns all integrations matching `kind`.
#[must_use]
pub fn filter_by_kind(kind: IntegrationKind) -> Vec<&'static ExternalToolIntegration> {
    ALL.iter().filter(|item| item.kind == kind).collect()
}

/// Detects external integrations whose primary binary is present on `PATH`.
#[must_use]
pub fn detect_installed_tools(env: &Env) -> Vec<&'static ExternalToolIntegration> {
    ALL.iter()
        .filter(|item| {
            item.probe_binaries
                .iter()
                .any(|bin| env.find_program(bin).is_some())
        })
        .collect()
}

/// Builds a copy-paste [`ServerTarget`] snippet for common bridge integrations when registering
/// them into a native MCP [`Client`].
#[must_use]
pub fn recommended_target(id: &str) -> Option<ServerTarget> {
    match id {
        "iterm2" => Some(ServerTarget::npx("iterm-mcp", Vec::<String>::new())),
        "xcode" => Some(ServerTarget::local_binary("xcrun", ["mcpbridge"])),
        "radare2" | "iaito" => Some(ServerTarget::local_binary("r2pm", ["-r", "r2mcp"])),
        "frida" => Some(ServerTarget::uvx("frida-mcp", Vec::<String>::new())),
        _ => None,
    }
}

/// Renders an Emacs Lisp `mcp-hub-servers` snippet for `mcp.el` users.
#[must_use]
pub fn render_emacs_mcp_el_snippet(name: &str, command: &str, args: &[String]) -> String {
    let args_el = args
        .iter()
        .map(|a| format!("\"{}\"", a.replace('\\', "\\\\").replace('"', "\\\"")))
        .collect::<Vec<_>>()
        .join(" ");
    let cmd_el = command.replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        "(setq mcp-hub-servers\n  '((\"{name}\" . (:command \"{cmd_el}\" :args ({args_el})))))\n"
    )
}

/// Renders a setup guide in Markdown for `integration`, including a client snippet when available.
#[must_use]
pub fn render_setup_markdown(integration: &ExternalToolIntegration, client: Client) -> String {
    let mut out = format!(
        "## {}\n\n- **Kind**: `{:?}`\n- **Bridge**: `{}`\n- **Docs**: {}\n\n{}\n",
        integration.title,
        integration.kind,
        integration.recommended_bridge,
        integration.docs_url,
        integration.setup_note
    );
    if let Some(warning) = integration.security_warning {
        out.push_str(&format!("\n> Security: {warning}\n"));
    }
    if let Some(target) = recommended_target(integration.id) {
        out.push_str(&format!(
            "\n### {} snippet\n\n```\n{}```\n",
            client.title(),
            target.render_snippet(client, integration.id)
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_covers_re_tools_iterm2_xcode_emacs_and_ui_apps() {
        let re = filter_by_kind(IntegrationKind::ReverseEngineering);
        assert_eq!(re.len(), 9);
        assert!(ALL.iter().any(|i| i.id == "cutter"));
        assert!(ALL.iter().any(|i| i.id == "iaito"));
        assert!(ALL.iter().any(|i| i.id == "iterm2"));
        assert!(ALL.iter().any(|i| i.id == "xcode"));
        assert!(ALL.iter().any(|i| i.id == "emacs"));
        assert!(ALL.iter().all(|i| i.docs_url.starts_with("https://")));

        let el = render_emacs_mcp_el_snippet("demo", "/usr/bin/demo", &["mcp".to_owned()]);
        assert!(el.contains("mcp-hub-servers"));
        assert!(el.contains(":command \"/usr/bin/demo\""));

        let md = render_setup_markdown(
            ALL.iter().find(|i| i.id == "iterm2").expect("iterm2"),
            Client::Antigravity,
        );
        assert!(md.contains("iterm-mcp"));
        assert!(md.contains("Python API"));
    }
}
