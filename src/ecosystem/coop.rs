//! Sub-agent, cross-agent, and CLI/IDE/App collaboration hub generator and installer.
//!
//! Generates a self-contained, zero-dependency Python 3 stdio MCP server (`mcp_dock_hub.py`) backed
//! by a local owner-only blackboard directory (`.mcp-hub/` by default). Any AI client that speaks
//! stdio MCP (Google Antigravity, Claude Code, Codex, Cursor, VS Code, JetBrains, Windsurf,
//! Gemini CLI, Goose, Amazon Q, Claude Desktop, Raycast, LM Studio, Jan, Warp) can share the same
//! presence roster, message bus, TTL path locks, atomic task board, blackboard memory, and
//! structured handoffs with zero network exposure.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::core::apply::{Job, Scope, Task, perform};
use crate::core::client::Client;
use crate::core::entry::{Entry, LaunchSpec};
use crate::core::env::Env;
use crate::core::error::InstallError;
use crate::core::report::ClientReport;
use crate::health::security::validate_safe_name;
use crate::storage::atomic::{self as fsx, DryRunMode};

use super::assets::{CompanionAsset, CompanionKind, install_companions};

/// Specification for generating and installing a local cross-agent collaboration hub.
#[derive(Clone, Debug)]
pub struct CoopHubSpec {
    /// MCP server name registered in clients (e.g. `agent-hub`).
    pub server_name: String,
    /// Directory where shared blackboard state (`state.json`, `BOARD.md`) is stored.
    pub state_dir: PathBuf,
    /// Python 3 interpreter invoked by clients (defaults to `"python3"`).
    pub python_command: String,
    /// Default path-lock TTL in seconds.
    pub lock_ttl_secs: u64,
    /// Install a companion `AGENTS.md` instruction block guiding agents to coordinate.
    pub install_instruction: bool,
}

impl CoopHubSpec {
    /// Creates a default hub spec writing state into `state_dir`.
    #[must_use]
    pub fn new(server_name: impl Into<String>, state_dir: impl Into<PathBuf>) -> Self {
        Self {
            server_name: server_name.into(),
            state_dir: state_dir.into(),
            python_command: "python3".to_owned(),
            lock_ttl_secs: 600,
            install_instruction: true,
        }
    }
}

/// Result from [`generate_coop_hub`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CoopHubReport {
    /// Path to the generated `mcp_dock_hub.py` server script.
    pub script_path: PathBuf,
    /// Path to the shared state directory.
    pub state_dir: PathBuf,
    /// Whether files were written to disk.
    pub written: bool,
}

/// Result from [`install_coop_hub`].
#[derive(Clone, Debug)]
pub struct CoopHubInstallReport {
    /// Generated server script details.
    pub hub: CoopHubReport,
    /// Per-client install reports.
    pub client_reports: Vec<ClientReport>,
}

/// Generates the standalone zero-dependency `mcp_dock_hub.py` stdio MCP coordination server.
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if `spec.server_name` fails validation or writing fails.
pub fn generate_coop_hub(
    out_dir: &Path,
    spec: &CoopHubSpec,
    mode: DryRunMode,
) -> Result<CoopHubReport, InstallError> {
    validate_safe_name(&spec.server_name)?;
    let script_path = out_dir.join("mcp_dock_hub.py");
    if !mode.is_dry_run() {
        let code = render_hub_python(spec.lock_ttl_secs);
        fsx::replace(&script_path, code.as_bytes()).map_err(|source| InstallError::Io {
            path: Some(script_path.clone()),
            context: "cannot write collaboration hub script".to_owned(),
            source,
        })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o700))
                .map_err(|source| InstallError::Io {
                    path: Some(script_path.clone()),
                    context: "cannot chmod 0700 collaboration hub script".to_owned(),
                    source,
                })?;
        }
    }
    Ok(CoopHubReport {
        script_path,
        state_dir: spec.state_dir.clone(),
        written: !mode.is_dry_run(),
    })
}

/// Generates `mcp_dock_hub.py` and installs it across all `clients` in `scope`, optionally
/// writing a shared `AGENTS.md` instruction block.
///
/// # Errors
/// Returns [`InstallError`] if hub generation or companion instruction installation fails.
pub fn install_coop_hub(
    env: &Env,
    clients: &[Client],
    scope: Scope,
    spec: &CoopHubSpec,
    out_dir: &Path,
    mode: DryRunMode,
) -> Result<CoopHubInstallReport, InstallError> {
    let hub = generate_coop_hub(out_dir, spec, mode)?;
    let mut env_vars = std::collections::BTreeMap::new();
    env_vars.insert(
        "MCP_DOCK_HUB_DIR".to_owned(),
        spec.state_dir.display().to_string(),
    );
    env_vars.insert(
        "MCP_DOCK_LOCK_TTL".to_owned(),
        spec.lock_ttl_secs.to_string(),
    );
    let entry = Entry {
        name: spec.server_name.clone(),
        spec: LaunchSpec {
            command: spec.python_command.clone(),
            args: vec![hub.script_path.display().to_string()],
            env: env_vars,
        },
    };
    let job = Job {
        env,
        scope,
        dry_run: mode.is_dry_run(),
    };
    let task = Task::Install {
        entries: std::slice::from_ref(&entry),
        force: true,
    };
    let client_reports: Vec<ClientReport> = clients
        .iter()
        .map(|&client| perform(&job, client, &task))
        .collect();
    if spec.install_instruction {
        let instruction = format!(
            "Coordinate with peer CLI, IDE, Desktop App, and sub-agent sessions via the `{}` MCP hub:\n\
             1. Call `hub_register` and `hub_presence` before editing files.\n\
             2. Claim target paths with `hub_claim_paths` and release them when finished.\n\
             3. Use `hub_task_*`, `hub_post_message`, `hub_read_messages`, `hub_blackboard_*`, and `hub_handoff` to share decisions and handoffs cleanly.\n",
            spec.server_name
        );
        let asset =
            CompanionAsset::from_inline(CompanionKind::Instruction, &spec.server_name, instruction);
        install_companions(env, clients, scope, &[asset], mode)?;
    }
    Ok(CoopHubInstallReport {
        hub,
        client_reports,
    })
}

fn render_hub_python(default_ttl_secs: u64) -> String {
    const TEMPLATE: &str = r####"#!/usr/bin/env python3
"""mcp-dock local multi-agent coordination hub (stdio MCP, zero external deps).

Connects sub-agents, cross-agent peers, CLIs, IDEs, and desktop apps over one local
owner-only blackboard directory (MCP_DOCK_HUB_DIR).
"""
import contextlib
import json
import os
import pathlib
import sys
import time
import uuid

try:
    import fcntl
except ImportError:
    fcntl = None

HUB_DIR = pathlib.Path(os.environ.get("MCP_DOCK_HUB_DIR", ".mcp-hub")).expanduser().resolve()
STATE_FILE = HUB_DIR / "state.json"
BOARD_FILE = HUB_DIR / "BOARD.md"
LOCK_FILE = HUB_DIR / ".lock"
DEFAULT_TTL = int(os.environ.get("MCP_DOCK_LOCK_TTL", "__DEFAULT_TTL__"))
MAX_MSG_LEN = 16384


def ensure_dir():
    HUB_DIR.mkdir(parents=True, exist_ok=True)
    if os.name == "posix":
        os.chmod(HUB_DIR, 0o700)


@contextlib.contextmanager
def file_lock():
    ensure_dir()
    with open(LOCK_FILE, "a+", encoding="utf-8") as fh:
        if os.name == "posix":
            os.chmod(LOCK_FILE, 0o600)
        if fcntl is not None:
            fcntl.flock(fh.fileno(), fcntl.LOCK_EX)
        try:
            yield
        finally:
            if fcntl is not None:
                fcntl.flock(fh.fileno(), fcntl.LOCK_UN)


def default_state():
    return {"agents": {}, "messages": [], "locks": {}, "tasks": {}, "blackboard": {}, "handoffs": []}


def load_state():
    if not STATE_FILE.exists():
        return default_state()
    try:
        data = json.loads(STATE_FILE.read_text(encoding="utf-8"))
        for k, v in default_state().items():
            data.setdefault(k, v)
        return data
    except Exception:
        return default_state()


def prune_locks(state):
    now = time.time()
    expired = [p for p, info in state["locks"].items() if info.get("expires_at", 0) <= now]
    for p in expired:
        del state["locks"][p]


def render_board(state):
    lines = ["# MCP Cross-Agent Coordination Board", ""]
    lines.append("## Active Agents")
    for aid, info in sorted(state["agents"].items()):
        lines.append(f"- `{aid}` ({info.get('role', 'agent')} / {info.get('client_kind', 'cli')}) status={info.get('status', 'active')}")
    lines.append("\n## Path Locks")
    for path, info in sorted(state["locks"].items()):
        lines.append(f"- `{path}` held by `{info.get('agent')}`")
    lines.append("\n## Tasks")
    for tid, t in sorted(state["tasks"].items()):
        lines.append(f"- [{t.get('status', 'open')}] `{tid}`: {t.get('title')} (owner={t.get('owner') or '-'})")
    lines.append("\n## Recent Messages")
    for m in state["messages"][-20:]:
        lines.append(f"- #{m['seq']} `{m['from']}` -> `{m['to']}`: {m['body'][:160]}")
    tmp = BOARD_FILE.with_suffix(".tmp")
    tmp.write_text("\n".join(lines) + "\n", encoding="utf-8")
    if os.name == "posix":
        os.chmod(tmp, 0o600)
    os.replace(tmp, BOARD_FILE)


def save_state(state):
    prune_locks(state)
    tmp = STATE_FILE.with_suffix(".tmp")
    tmp.write_text(json.dumps(state, indent=2), encoding="utf-8")
    if os.name == "posix":
        os.chmod(tmp, 0o600)
    os.replace(tmp, STATE_FILE)
    render_board(state)


TOOLS = [
    {"name": "hub_register", "description": "Register this CLI, IDE, app, or sub-agent on the shared hub.", "inputSchema": {"type": "object", "properties": {"agent": {"type": "string"}, "role": {"type": "string"}, "client_kind": {"type": "string", "enum": ["cli", "ide", "app", "subagent", "web"]}}, "required": ["agent"]}},
    {"name": "hub_presence", "description": "List online agents, active path locks, open tasks, and message count.", "inputSchema": {"type": "object", "properties": {}}},
    {"name": "hub_post_message", "description": "Post a message to @all or a specific peer agent inbox.", "inputSchema": {"type": "object", "properties": {"from": {"type": "string"}, "to": {"type": "string"}, "body": {"type": "string"}}, "required": ["from", "body"]}},
    {"name": "hub_read_messages", "description": "Read messages after a cursor sequence number.", "inputSchema": {"type": "object", "properties": {"agent": {"type": "string"}, "since": {"type": "integer"}}}},
    {"name": "hub_claim_paths", "description": "Claim TTL file/glob locks so concurrent agents avoid overwriting each other.", "inputSchema": {"type": "object", "properties": {"agent": {"type": "string"}, "paths": {"type": "array", "items": {"type": "string"}}, "ttl_secs": {"type": "integer"}}, "required": ["agent", "paths"]}},
    {"name": "hub_release_paths", "description": "Release held file/glob locks.", "inputSchema": {"type": "object", "properties": {"agent": {"type": "string"}, "paths": {"type": "array", "items": {"type": "string"}}}, "required": ["agent"]}},
    {"name": "hub_task_create", "description": "Create a shared task on the coordination board.", "inputSchema": {"type": "object", "properties": {"title": {"type": "string"}, "details": {"type": "string"}, "created_by": {"type": "string"}}, "required": ["title"]}},
    {"name": "hub_task_claim", "description": "Atomically claim an open task.", "inputSchema": {"type": "object", "properties": {"task_id": {"type": "string"}, "agent": {"type": "string"}}, "required": ["task_id", "agent"]}},
    {"name": "hub_task_update", "description": "Update task status (open, in_progress, blocked, done) and note.", "inputSchema": {"type": "object", "properties": {"task_id": {"type": "string"}, "status": {"type": "string"}, "note": {"type": "string"}}, "required": ["task_id", "status"]}},
    {"name": "hub_task_list", "description": "List all tasks on the shared board.", "inputSchema": {"type": "object", "properties": {}}},
    {"name": "hub_blackboard_set", "description": "Store a shared decision, finding, or artifact pointer.", "inputSchema": {"type": "object", "properties": {"key": {"type": "string"}, "value": {"type": "string"}, "author": {"type": "string"}}, "required": ["key", "value"]}},
    {"name": "hub_blackboard_get", "description": "Read one or all blackboard entries.", "inputSchema": {"type": "object", "properties": {"key": {"type": "string"}}}},
    {"name": "hub_handoff", "description": "Record a structured handoff between CLI, IDE, app, or sub-agent sessions.", "inputSchema": {"type": "object", "properties": {"from": {"type": "string"}, "to": {"type": "string"}, "summary": {"type": "string"}, "paths": {"type": "array", "items": {"type": "string"}}}, "required": ["from", "summary"]}},
]


def handle_tool(name, args):
    now = time.time()
    with file_lock():
        state = load_state()
        prune_locks(state)
        if name == "hub_register":
            aid = str(args["agent"])[:64]
            state["agents"][aid] = {
                "role": str(args.get("role", "agent"))[:64],
                "client_kind": str(args.get("client_kind", "cli"))[:32],
                "status": "active",
                "last_seen": now,
            }
            save_state(state)
            return {"ok": True, "agent": aid}
        if name == "hub_presence":
            return {"agents": state["agents"], "locks": state["locks"], "tasks_count": len(state["tasks"]), "messages_count": len(state["messages"]), "board_path": str(BOARD_FILE)}
        if name == "hub_post_message":
            body = str(args["body"])[:MAX_MSG_LEN]
            seq = (state["messages"][-1]["seq"] + 1) if state["messages"] else 1
            msg = {"seq": seq, "from": str(args["from"])[:64], "to": str(args.get("to", "@all"))[:64], "body": body, "ts": now}
            state["messages"].append(msg)
            state["messages"] = state["messages"][-500:]
            save_state(state)
            return msg
        if name == "hub_read_messages":
            since = int(args.get("since", 0))
            agent = args.get("agent")
            items = [m for m in state["messages"] if m["seq"] > since and (not agent or m["to"] in ("@all", agent, f"@{agent}"))]
            return {"messages": items}
        if name == "hub_claim_paths":
            aid = str(args["agent"])[:64]
            ttl = max(10, min(int(args.get("ttl_secs", DEFAULT_TTL)), 86400))
            conflicts = []
            for p in args["paths"]:
                holder = state["locks"].get(p)
                if holder and holder.get("agent") != aid:
                    conflicts.append({"path": p, "held_by": holder.get("agent")})
            if conflicts:
                return {"ok": False, "conflicts": conflicts}
            for p in args["paths"]:
                state["locks"][p] = {"agent": aid, "expires_at": now + ttl}
            save_state(state)
            return {"ok": True, "claimed": args["paths"], "expires_in": ttl}
        if name == "hub_release_paths":
            aid = str(args["agent"])[:64]
            targets = args.get("paths") or list(state["locks"].keys())
            released = []
            for p in targets:
                holder = state["locks"].get(p)
                if holder and holder.get("agent") == aid:
                    del state["locks"][p]
                    released.append(p)
            save_state(state)
            return {"ok": True, "released": released}
        if name == "hub_task_create":
            tid = uuid.uuid4().hex[:8]
            state["tasks"][tid] = {"id": tid, "title": str(args["title"])[:200], "details": str(args.get("details", ""))[:2000], "status": "open", "owner": None, "created_by": args.get("created_by", ""), "updated_at": now}
            save_state(state)
            return state["tasks"][tid]
        if name == "hub_task_claim":
            tid = str(args["task_id"])
            task = state["tasks"].get(tid)
            if not task:
                return {"ok": False, "error": f"unknown task {tid}"}
            if task.get("owner") and task["owner"] != args["agent"]:
                return {"ok": False, "error": f"already owned by {task['owner']}"}
            task["owner"] = str(args["agent"])[:64]
            task["status"] = "in_progress"
            task["updated_at"] = now
            save_state(state)
            return {"ok": True, "task": task}
        if name == "hub_task_update":
            tid = str(args["task_id"])
            task = state["tasks"].get(tid)
            if not task:
                return {"ok": False, "error": f"unknown task {tid}"}
            task["status"] = str(args["status"])[:32]
            if "note" in args:
                task["note"] = str(args["note"])[:2000]
            task["updated_at"] = now
            save_state(state)
            return {"ok": True, "task": task}
        if name == "hub_task_list":
            return {"tasks": list(state["tasks"].values())}
        if name == "hub_blackboard_set":
            state["blackboard"][str(args["key"])[:128]] = {"value": str(args["value"])[:MAX_MSG_LEN], "author": str(args.get("author", ""))[:64], "updated_at": now}
            save_state(state)
            return {"ok": True}
        if name == "hub_blackboard_get":
            key = args.get("key")
            return {"entry": state["blackboard"].get(key)} if key else {"entries": state["blackboard"]}
        if name == "hub_handoff":
            item = {"id": uuid.uuid4().hex[:8], "from": str(args["from"])[:64], "to": str(args.get("to", "@all"))[:64], "summary": str(args["summary"])[:MAX_MSG_LEN], "paths": args.get("paths", []), "ts": now}
            state["handoffs"].append(item)
            state["handoffs"] = state["handoffs"][-200:]
            save_state(state)
            return {"ok": True, "handoff": item}
        raise ValueError(f"unknown tool: {name}")


def send(msg):
    sys.stdout.write(json.dumps(msg) + "\n")
    sys.stdout.flush()


def main():
    for raw in sys.stdin:
        line = raw.strip()
        if not line:
            continue
        try:
            req = json.loads(line)
        except Exception as exc:
            send({"jsonrpc": "2.0", "id": None, "error": {"code": -32700, "message": str(exc)}})
            continue
        method = req.get("method")
        req_id = req.get("id")
        if method == "initialize":
            send({"jsonrpc": "2.0", "id": req_id, "result": {"protocolVersion": "2025-03-26", "capabilities": {"tools": {}}, "serverInfo": {"name": "mcp-dock-hub", "version": "0.3.0"}}})
        elif method == "notifications/initialized":
            continue
        elif method == "tools/list":
            send({"jsonrpc": "2.0", "id": req_id, "result": {"tools": TOOLS}})
        elif method == "tools/call":
            params = req.get("params") or {}
            try:
                res = handle_tool(params.get("name"), params.get("arguments") or {})
                send({"jsonrpc": "2.0", "id": req_id, "result": {"content": [{"type": "text", "text": json.dumps(res, indent=2)}]}})
            except Exception as exc:
                send({"jsonrpc": "2.0", "id": req_id, "result": {"content": [{"type": "text", "text": str(exc)}], "isError": True}})
        elif req_id is not None:
            send({"jsonrpc": "2.0", "id": req_id, "error": {"code": -32601, "message": f"method not found: {method}"}})


if __name__ == "__main__":
    main()
"####;
    TEMPLATE.replace("__DEFAULT_TTL__", &default_ttl_secs.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_hub_script_and_installs_across_clients() {
        let dir = tempfile::tempdir().expect("tempdir");
        let env = Env::rooted(dir.path(), crate::core::env::Os::Mac);
        let state_dir = dir.path().join(".mcp-hub");
        let spec = CoopHubSpec::new("agent-hub", &state_dir);
        let installed = install_coop_hub(
            &env,
            &[Client::Antigravity, Client::Cursor, Client::ClaudeDesktop],
            Scope::User,
            &spec,
            &dir.path().join("hub"),
            DryRunMode::Apply,
        )
        .expect("install hub");
        assert!(installed.hub.script_path.exists());
        let py = std::fs::read_to_string(&installed.hub.script_path).expect("read");
        assert!(py.contains("hub_claim_paths"));
        assert!(py.contains("hub_handoff"));
        assert_eq!(installed.client_reports.len(), 3);
    }
}
