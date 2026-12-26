# Audit, Errors, Security & Integrity

## Post-install verification (`verify_install` / `install_and_verify_detected`)

Verify immediately after installing that the config exists, parses cleanly, matches every expected `Entry` without drift, points to an executable command, contains no plaintext secrets, and has owner-only (`0o600`) Unix permissions:

```rust
let (reports, checks) = mcp_dock_lib_rs::dock("my-tool", ["mcp"]).install_and_verify_detected()?;
assert!(checks.iter().all(|v| v.verified));
```

For live MCP protocol verification (`initialize` handshake + `list_tools`), enable `features = ["rmcp-client"]` and call `mcp_dock_lib_rs::rmcp::probe_entry(&entry, timeout).await?`.

## Secrets management (`mcp_dock_lib_rs::health::secrets`)

Keep credentials out of `mcp.json`, `config.toml`, and `config.yaml`:

- `SecretRef::EnvVar { name }`: writes `${NAME}` placeholders only (`Dock::secret("API_KEY", &secret_ref)?` or `Dock::env_ref("API_KEY")`).
- `SecretRef::Keychain { service, account }`: `store_keychain_secret` / `resolve_secret` via macOS `security` Keychain and Linux FreeDesktop `secret-tool` (stdin piped, never in `ps`), with Windows Credential Manager guidance.
- `SecretRef::File { path }`: `write_secret_file` writes atomically with `0o600` on Unix; `resolve_secret` warns if permissions are wider than `0o600`.
- `SecretRef::Command { program, args }`: resolves secrets from `op`, `pass`, `bw`, etc. without a shell.
- `audit_env_secrets(&env)`: flags plaintext secrets in `env` maps (always redacted).

## Automatic problematic-install detection (`audit_all_clients`)

Call `mcp_dock_lib_rs::audit_detected()?` (or `mcp_dock_lib_rs::dock_audit!()?`, or `mcp_dock_lib_rs::audit_all_clients(&env, &Client::ALL)`) with **no expected server list**. It automatically scans every user and project config and returns an `AuditReport` sorted from most severe to least severe:

```rust
let report = mcp_dock_lib_rs::dock_audit!()?;
println!("{}", report.format_human());
assert!(report.is_healthy());
```

| Code | Severity | What it detects |
| --- | --- | --- |
| `PlaintextSecret` | `Critical` | Hardcoded API keys/tokens/passwords (`sk-`, `ghp_`, `AKIA`, `AIza`, `Bearer ...`, etc.) in `env` (always redacted as `<REDACTED>`). |
| `BrokenSymlink` | `Critical` | Dangling config or binary symlink. |
| `MalformedConfig` | `Critical` | Syntax errors in JSON, TOML, or YAML (extracts `line:column`). |
| `MissingBinary` | `High` | Absolute command path missing from disk. |
| `WrongRootKey` | `High` | `mcpServers` used where client expects `servers` (VS Code / Visual Studio) or `context_servers` (Zed). |
| `InsecureTransport` | `High` | Cleartext `http://` or `ws://` targeting a non-loopback host. |
| `ShellWrapper` | `High` | Command runs via `sh -c`, `bash -c`, `cmd /c`, or `powershell -Command`. |
| `NpxMissingYes` | `High` | `npx` omits `-y`/`--yes`, hanging stdio clients on confirmation prompts. |
| `MissingCli` | `High` | Required CLI binary (`claude`) missing from `PATH`. |
| `DuplicateAcrossScopes` | `Medium` | Same server defined in both user and project configs (shadowing risk). |
| `ConfigSkew` | `Medium` | Same server registered with different command/args across clients. |
| `UnpinnedNpx` | `Medium` | `npx` package lacks an explicit `@version`. |
| `StaleHomebrewCellar` | `Medium` | Binary points inside a versioned Homebrew Cellar path instead of `PREFIX/bin/`. |
| `LegacyPath` | `Low` | Deprecated path such as `~/.codeium/windsurf`, `~/.kimi/mcp.json`, or `~/.omp/mcp.json`. |
| `WorldReadableConfig` | `Low` | Unix config containing `env` or `headers` readable by group/others. |

For expected-entry validation and atomic repair, use `mcp_dock_lib_rs::diagnose(...)` and `mcp_dock_lib_rs::doctor_fix(...)`.

## Compiler-style errors (`ErrorReport`)

Every `InstallError` exposes a stable code (`MCPDOCK-E001`..`MCPDOCK-E009`), `diagnostic()`, `render_pretty()`, and `to_json()`:

```rust
if let Err(err) = mcp_dock_lib_rs::dock("my-tool", ["mcp"]).install_detected() {
    eprintln!("{}", err.render_pretty());
}
```

Output includes:

- Error code and summary (`error[MCPDOCK-E005]: ...`)
- Exact `--> path:line:col` when parse location is available
- Secret-redacted source excerpt with `^ here` caret pointer
- Plain-English `why:` explanation and numbered `fix:` actions

## Security helpers (`mcp_dock_lib_rs::health::security`)

- `validate_safe_name`: enforces `1..=128` ASCII `[A-Za-z0-9_-]`.
- `validate_env_var_name`: rejects literal secret values where env var names belong.
- `validate_header`: blocks CRLF and control-character header injection.
- `validate_endpoint_url`: requires `http`/`https`/`ws`/`wss` and rejects embedded `user:pass@` credentials.
- `is_insecure_remote_url`: flags non-loopback `http://` and `ws://`.
- `redact_secrets` / `looks_like_secret_value`: masks credentials in errors, excerpts, and audit output.
- `escape_quoted_scalar`: safe escaping for YAML/TOML double-quoted scalars.
- Unix writes in `storage::atomic::replace` assign `0o600` to newly created config files and preserve existing permissions on edits.

## Auth setup generator (`mcp_dock_lib_rs::ecosystem::auth`)

Generates secret-free Bearer, API-key, Basic, and OAuth 2.1 PKCE setup bundles (placeholder env vars only, never writes raw tokens).

## Tool integrity & prompt token budgets (`mcp_dock_lib_rs::health::integrity`)

- `fingerprint_tool` / `compare_tool_snapshots`: FNV-1a digest over tool name, description, JSON Schema, `destructiveHint`, and `readOnlyHint`. Weakening `destructiveHint` (`true` -> `false`/`None`) or claiming `readOnlyHint: true` flags `quarantine_recommended = true`.
- `estimate_tool_tokens` / `estimate_server_budget`: estimates initial prompt token overhead per server and flags `lazy_discovery_recommended = true` above `4,000` tokens.
