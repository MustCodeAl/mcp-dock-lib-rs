# Harnesses, Plugins & Cross-Agent Hub

## MCP harness generator (`mcp_dock_lib_rs::ecosystem::harness`)

Generate a self-contained, multi-client MCP harness bundle (always including Google Antigravity in default presets):

```rust
let servers = mcp_dock_lib_rs::dock_targets![
    "demo" => mcp_dock_lib_rs::ServerTarget::local_binary("/usr/local/bin/demo-mcp", ["mcp"]),
];
let spec = mcp_dock_lib_rs::HarnessSpec::new("team-harness", servers);
let report = mcp_dock_lib_rs::generate_harness(
    std::path::Path::new("./dist/harness"),
    &spec,
    mcp_dock_lib_rs::DryRunMode::Apply,
)?;
```

Presets: `Minimal`, `MultiClient` (default), `SecurityAudit`, `ReverseEngineering`, `CrossAgentTeam`.

Generated layout:

```text
harness/
├── mcp-dock.harness.toml   # Canonical multi-client sync manifest
├── policy.json             # Loopback, secret, payload cap, allowlist/denylist policy
├── eval-cases.json         # Starter initialize / tools-list / policy checks
├── verify.sh               # Portable smoke-test script
├── clients/                # Per-client configs (antigravity.json, goose.yaml, ...)
├── os/                     # macOS launchd .plist and Linux systemd .service units
└── bridges/README.md       # mcpo (Open WebUI) & supergateway stdio-to-HTTP snippets
```

## Plugin bundles & companion files (`plugin_gen`, `assets`)

Install inline or file-backed instruction, rule, agent, and skill files alongside your server (using `<!-- mcp-dock:<name>:begin/end -->` markers inside shared `AGENTS.md` / `CLAUDE.md` files so user edits stay intact):

```rust
let assets = [
    mcp_dock_lib_rs::CompanionAsset::from_inline(
        mcp_dock_lib_rs::CompanionKind::Instruction,
        "my-tool",
        "Use `my-tool` MCP for project tasks.",
    ),
];
mcp_dock_lib_rs::install_companions(
    &env,
    &detected,
    mcp_dock_lib_rs::Scope::Project,
    &assets,
    mcp_dock_lib_rs::DryRunMode::Apply,
)?;
```

Generate complete installable plugin bundles (`Antigravity`, `ClaudeCode`, `Cursor`, `Codex`, or `All`):

```rust
let spec = mcp_dock_lib_rs::PluginBundleSpec {
    name: "my-tool".into(),
    version: "1.0.0".into(),
    description: "My MCP plugin".into(),
    author: Some("Acme".into()),
    server: mcp_dock_lib_rs::ServerTarget::websocket_port("127.0.0.1", 8931, "/ws"),
    companions: assets.to_vec(),
};
mcp_dock_lib_rs::generate_plugin_bundle(
    std::path::Path::new("./dist/plugin"),
    &spec,
    mcp_dock_lib_rs::PluginTarget::All,
    mcp_dock_lib_rs::DryRunMode::Apply,
)?;
```

## Cross-agent collaboration hub (`mcp_dock_lib_rs::ecosystem::coop`)

Generate a zero-dependency Python 3 stdio MCP server (`mcp_dock_hub.py`) and install it into CLIs, IDEs (including Google Antigravity, Cursor, VS Code, JetBrains), terminals, and desktop apps so sub-agents and cross-agent sessions coordinate safely over one local directory (`MCP_DOCK_HUB_DIR`, owner-only `0o700`/`0o600`, zero network exposure):

```rust
let spec = mcp_dock_lib_rs::CoopHubSpec::new("agent-hub", "/path/to/project/.mcp-hub");
let installed = mcp_dock_lib_rs::install_coop_hub(
    &env,
    &[mcp_dock_lib_rs::Client::Antigravity, mcp_dock_lib_rs::Client::ClaudeCode, mcp_dock_lib_rs::Client::Cursor],
    mcp_dock_lib_rs::Scope::User,
    &spec,
    std::path::Path::new("/path/to/hub"),
    mcp_dock_lib_rs::DryRunMode::Apply,
)?;
```

Tools exposed by `mcp_dock_hub.py`:

- `hub_register`, `hub_presence`
- `hub_post_message`, `hub_read_messages` (cursor-based inbox, `@agent`/`@all`)
- `hub_claim_paths`, `hub_release_paths` (TTL file/glob locks preventing concurrent overwrites)
- `hub_task_create`, `hub_task_claim`, `hub_task_update`, `hub_task_list`
- `hub_blackboard_set`, `hub_blackboard_get` (mirrored to human-readable `BOARD.md`)
- `hub_handoff` (structured CLI/IDE/App/sub-agent handoff packet)
