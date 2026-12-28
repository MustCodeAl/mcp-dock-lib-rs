//! Registering with one client, or removing the registration: which file or which command
//! changes for each client, and the checks that come first.

use std::path::{Path, PathBuf};

use serde_json::json;

use crate::storage::atomic::DryRunMode;
use crate::storage::codec::{ConflictPolicy, StorageEntry, StorageOp};
use crate::storage::{jsonfile, tomlfile, yamlfile};

use crate::core::client::{Client, Kind};
use crate::core::env::Env;
use crate::core::external::{Cmd, codex_has_mcp_commands};
use crate::core::report::{
    ClientReport, EntryReport, InstallError, Preview, Problem, Status, apply_storage_result,
    problem_from_storage,
};
use crate::core::spec::entry::{
    Decision, Entry, Existing, OverwriteMode, decide, existing_from_storage,
};

/// Where a registration lives.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Scope {
    #[default]
    /// The user's own config, for every project.
    User,
    /// The config file in the current folder.
    Project,
}

impl Scope {
    fn word(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Project => "project",
        }
    }
}

/// Execution context shared across clients in one install, uninstall, or repair request.
#[derive(Clone, Copy, Debug)]
pub struct InstallPlan<'a> {
    /// Target machine environment.
    pub env: &'a Env,
    /// User or project config scope.
    pub scope: Scope,
    /// Preview planned edits without modifying disk or running external commands.
    pub dry_run: bool,
}

/// Compatibility alias for [`InstallPlan`].
pub type Job<'a> = InstallPlan<'a>;

/// Action applied to one client's MCP registrations.
#[derive(Clone, Copy, Debug)]
pub enum DockAction<'a> {
    /// Register `entries`.
    Install {
        /// Server entries to register.
        entries: &'a [Entry],
        /// Replace a different entry of the same name.
        force: bool,
    },
    /// Remove the entries called `names`.
    Uninstall {
        /// Registered server entry keys targeted for removal.
        names: &'a [String],
    },
    /// Make the config hold `write`, replacing what is there under those names, and remove
    /// `remove`, all in one read and one write.
    Repair {
        /// Entries that must be present as specified.
        write: &'a [Entry],
        /// Names of entries to remove.
        remove: &'a [String],
    },
}

/// Compatibility alias for [`DockAction`].
pub type Task<'a> = DockAction<'a>;

/// Printed for Claude Desktop with every install and uninstall.
pub const CLAUDE_DESKTOP_WARNING: &str = "the Claude app rewrites claude_desktop_config.json \
while it runs, and an entry written while it ran was dropped: quit Claude before this \
and open it again after";

/// Printed for Raycast so users know Raycast manages `mcp-config.json` inside its extension store.
pub const RAYCAST_CONFIG_WARNING: &str = "Raycast manages its live mcp-config.json inside its \
extension storage directory rather than a fixed path: run Manage MCP Servers -> Show Config File \
in Finder (and pass that path to install_to_path), or import/paste the snippet via Manage MCP Servers";

/// Printed for Chatbox so users know Chatbox primarily imports MCP servers via UI or deep links.
pub const CHATBOX_CONFIG_WARNING: &str = "Chatbox Desktop primarily manages MCP servers in \
Settings -> MCP (or via chatbox://mcp/install?server=<base64> deep links); verify the server appears \
in Settings -> MCP after restarting Chatbox";

/// The config file for `client` in `scope`, or the reason there is none.
fn location(job: &Job<'_>, client: Client) -> Result<PathBuf, Problem> {
    match job.scope {
        Scope::User => client.user_path(job.env).ok_or_else(|| {
            Problem::refused(format!(
                "{} is documented for macOS and Windows only, so mcp-install has no config \
                 location for it on this system",
                client.title()
            ))
        }),
        Scope::Project => client.project_path(job.env).ok_or_else(|| {
            Problem::refused(format!(
                "{} has no project config for --scope project ({}); use --scope user",
                client.title(),
                client.no_project_reason()
            ))
        }),
    }
}

/// Executes `action` against `client` according to `plan`.
pub fn execute(plan: &InstallPlan<'_>, client: Client, action: &DockAction<'_>) -> ClientReport {
    perform(plan, client, action)
}

/// Registers with `client`, or removes the registration, as `task` says.
pub fn perform(job: &Job<'_>, client: Client, task: &Task<'_>) -> ClientReport {
    let mut report = ClientReport::new(client);
    if client == Client::ClaudeDesktop {
        report.warnings.push(CLAUDE_DESKTOP_WARNING.to_owned());
    } else if client == Client::Raycast {
        report.warnings.push(RAYCAST_CONFIG_WARNING.to_owned());
    } else if client == Client::Chatbox {
        report.warnings.push(CHATBOX_CONFIG_WARNING.to_owned());
    }
    let path = match location(job, client) {
        Ok(path) => path,
        Err(problem) => {
            report.problem = Some(problem);
            return report;
        }
    };
    report.location = path.display().to_string();
    match client.kind() {
        Kind::Json => json_client(job, client, &path, task, &mut report),
        Kind::ClaudeCli => claude_code(job, &path, task, &mut report),
        Kind::Codex => codex(job, &path, task, &mut report),
        Kind::Toml => write_toml(job, &path, task, &mut report),
        Kind::TomlArray => write_toml_array(job, &path, task, &mut report),
        Kind::Yaml => write_yaml(job, &path, task, &mut report, yamlfile::YamlSchema::Hermes),
        Kind::GooseYaml => write_yaml(job, &path, task, &mut report, yamlfile::YamlSchema::Goose),
    }
    report
}

/// The entries `client` holds in `scope`, for `clients` to show. Empty when the config is not
/// there or the client has none for that scope.
///
/// # Errors
///
/// A message when the config exists but cannot be read.
pub fn registered(env: &Env, client: Client, scope: Scope) -> Result<Existing, InstallError> {
    let path = match scope {
        Scope::User => client.user_path(env),
        Scope::Project => client.project_path(env),
    };
    let Some(path) = path.filter(|path| path.exists()) else {
        return Ok(Existing::new());
    };
    match client.kind() {
        Kind::Json | Kind::ClaudeCli => {
            let Some(layout) = client.layout() else {
                return Ok(Existing::new());
            };
            Ok(existing_from_storage(jsonfile::read_existing(
                &path, &layout,
            )?))
        }
        Kind::Codex | Kind::Toml => Ok(existing_from_storage(tomlfile::read_existing(&path)?)),
        Kind::TomlArray => Ok(existing_from_storage(tomlfile::read_existing_array(&path)?)),
        Kind::Yaml => Ok(existing_from_storage(yamlfile::read_existing(&path)?)),
        Kind::GooseYaml => Ok(existing_from_storage(yamlfile::read_existing_with(
            &path,
            yamlfile::YamlSchema::Goose,
        )?)),
    }
}

fn storage_entries_for_task(task: &Task<'_>) -> Vec<StorageEntry> {
    match *task {
        Task::Install { entries, .. } => entries.iter().map(Entry::to_storage).collect(),
        Task::Uninstall { .. } => Vec::new(),
        Task::Repair { write, .. } => write.iter().map(Entry::to_storage).collect(),
    }
}

fn build_storage_ops<'a>(task: &'a Task<'a>, owned: &'a [StorageEntry]) -> Vec<StorageOp<'a>> {
    match *task {
        Task::Install { force, .. } => {
            let policy = if force {
                ConflictPolicy::Overwrite
            } else {
                ConflictPolicy::Preserve
            };
            owned
                .iter()
                .map(|entry| StorageOp::Upsert { entry, policy })
                .collect()
        }
        Task::Uninstall { names } => names
            .iter()
            .map(|name| StorageOp::Remove { name })
            .collect(),
        Task::Repair { remove, .. } => owned
            .iter()
            .map(|entry| StorageOp::Upsert {
                entry,
                policy: ConflictPolicy::Overwrite,
            })
            .chain(remove.iter().map(|name| StorageOp::Remove { name }))
            .collect(),
    }
}

fn json_client(
    job: &Job<'_>,
    client: Client,
    path: &Path,
    task: &Task<'_>,
    report: &mut ClientReport,
) {
    let Some(layout) = client.layout() else {
        return;
    };
    let owned = storage_entries_for_task(task);
    let ops = build_storage_ops(task, &owned);
    let mode = if job.dry_run {
        DryRunMode::DryRun
    } else {
        DryRunMode::Apply
    };
    match jsonfile::apply(path, &layout, &ops, mode) {
        Ok(applied) => apply_storage_result(report, applied),
        Err(problem) => {
            let mut problem = problem_from_storage(problem);
            if client == Client::Vscode {
                add_vscode_command(&mut problem, task);
            }
            report.problem = Some(problem);
        }
    }
}

/// VS Code's own `code --add-mcp` writes into a file with comments without losing them, so a
/// refusal to rewrite such a file names it too.
fn add_vscode_command(problem: &mut Problem, task: &Task<'_>) {
    let (
        Problem::Refused {
            by_hand: Some(text),
            ..
        },
        Task::Install { entries, .. },
    ) = (problem, task)
    else {
        return;
    };
    text.push_str("\nor with VS Code's own command, which keeps the comments:");
    for entry in *entries {
        let mut definition = json!({
            "name": entry.name,
            "command": entry.spec.command,
            "args": entry.spec.args,
        });
        if !entry.spec.env.is_empty() {
            definition["env"] = json!(entry.spec.env);
        }
        let cmd = Cmd {
            program: PathBuf::from("code"),
            args: vec!["--add-mcp".to_owned(), definition.to_string()],
            cwd: None,
        };
        text.push('\n');
        text.push_str(&cmd.display());
    }
}

/// One entry's part of a run through a client's own commands.
struct Step {
    name: String,
    status: Status,
    cmds: Vec<Cmd>,
}

fn register_step(
    existing: &Existing,
    entry: &Entry,
    overwrite: OverwriteMode,
    add: &impl Fn(&Entry) -> Cmd,
    remove: &impl Fn(&str) -> Cmd,
) -> Step {
    let (status, cmds) = match decide(existing.get(&entry.name), &entry.spec, overwrite) {
        Decision::Add => (Status::Added, vec![add(entry)]),
        Decision::Replace => (Status::Replaced, vec![remove(&entry.name), add(entry)]),
        Decision::Unchanged => (Status::Unchanged, Vec::new()),
        Decision::Conflict => (Status::Conflict, Vec::new()),
    };
    Step {
        name: entry.name.clone(),
        status,
        cmds,
    }
}

fn unregister_step(existing: &Existing, name: &str, remove: &impl Fn(&str) -> Cmd) -> Step {
    let (status, cmds) = if existing.contains_key(name) {
        (Status::Removed, vec![remove(name)])
    } else {
        (Status::Absent, Vec::new())
    };
    Step {
        name: name.to_owned(),
        status,
        cmds,
    }
}

/// The steps that bring the client from `existing` to what `task` asks for.
fn plan_steps(
    task: &Task<'_>,
    existing: &Existing,
    add: impl Fn(&Entry) -> Cmd,
    remove: impl Fn(&str) -> Cmd,
) -> Vec<Step> {
    match *task {
        Task::Install { entries, force } => {
            let overwrite = if force {
                OverwriteMode::Overwrite
            } else {
                OverwriteMode::Preserve
            };
            entries
                .iter()
                .map(|entry| register_step(existing, entry, overwrite, &add, &remove))
                .collect()
        }
        Task::Uninstall { names } => names
            .iter()
            .map(|name| unregister_step(existing, name, &remove))
            .collect(),
        Task::Repair {
            write,
            remove: removals,
        } => write
            .iter()
            .map(|entry| register_step(existing, entry, OverwriteMode::Overwrite, &add, &remove))
            .chain(
                removals
                    .iter()
                    .map(|name| unregister_step(existing, name, &remove)),
            )
            .collect(),
    }
}

/// Runs the steps, or shows their commands in a dry run. A client whose program is not on
/// `PATH` is refused with the commands to type, in a dry run too, because the real run would
/// stop there.
#[derive(Clone, Copy, Eq, PartialEq)]
enum ProgramPresence {
    Found,
    Missing,
}

fn drive(
    job: &Job<'_>,
    report: &mut ClientReport,
    steps: Vec<Step>,
    program: &str,
    presence: ProgramPresence,
) {
    if presence == ProgramPresence::Missing && steps.iter().any(|step| !step.cmds.is_empty()) {
        let by_hand = steps
            .iter()
            .flat_map(|step| &step.cmds)
            .map(Cmd::display)
            .collect::<Vec<_>>()
            .join("\n");
        report.entries.extend(
            steps
                .into_iter()
                .filter(|step| step.cmds.is_empty())
                .map(|step| EntryReport {
                    name: step.name,
                    status: step.status,
                }),
        );
        report.problem = Some(Problem::Refused {
            reason: format!("`{program}` is not on PATH, so mcp-install cannot run it"),
            by_hand: Some(by_hand),
        });
        return;
    }
    if job.dry_run {
        for step in steps {
            report
                .preview
                .extend(step.cmds.iter().map(|cmd| Preview::Command(cmd.display())));
            report.entries.push(EntryReport {
                name: step.name,
                status: step.status,
            });
        }
        return;
    }
    for step in steps {
        for cmd in &step.cmds {
            if let Err(err) = cmd.run() {
                report.problem = Some(Problem::Failed(err.to_string()));
                return;
            }
        }
        report.entries.push(EntryReport {
            name: step.name,
            status: step.status,
        });
    }
}

/// Claude Code: `claude mcp add-json` and `claude mcp remove` write, because the CLI owns
/// `~/.claude.json` (large, and written by Claude Code at the same time). The files are only
/// read, to tell an entry that is there from one that is not.
fn claude_code(job: &Job<'_>, path: &Path, task: &Task<'_>, report: &mut ClientReport) {
    let Some(layout) = Client::ClaudeCode.layout() else {
        return;
    };
    let existing = match jsonfile::read_existing(path, &layout) {
        Ok(existing) => existing_from_storage(existing),
        Err(err) => {
            report.problem = Some(Problem::Failed(err.to_string()));
            return;
        }
    };
    let found = job.env.find_program("claude");
    let program = found.clone().unwrap_or_else(|| PathBuf::from("claude"));
    let scope = job.scope.word();
    let cwd = (job.scope == Scope::Project).then(|| job.env.cwd.clone());
    let steps = plan_steps(
        task,
        &existing,
        |entry| Cmd {
            program: program.clone(),
            args: vec![
                "mcp".to_owned(),
                "add-json".to_owned(),
                "--scope".to_owned(),
                scope.to_owned(),
                entry.name.clone(),
                layout.encode_spec(&entry.spec.to_storage()).to_string(),
            ],
            cwd: cwd.clone(),
        },
        |name| Cmd {
            program: program.clone(),
            args: vec![
                "mcp".to_owned(),
                "remove".to_owned(),
                "--scope".to_owned(),
                scope.to_owned(),
                name.to_owned(),
            ],
            cwd: cwd.clone(),
        },
    );
    let presence = if found.is_some() {
        ProgramPresence::Found
    } else {
        ProgramPresence::Missing
    };
    drive(job, report, steps, "claude", presence);
}

/// Writes `[mcp_servers.NAME]` tables into `path`.
///
/// Grok Build's config is this format
/// (<https://docs.x.ai/build/features/mcp-servers>), and so is Codex's when
/// `codex mcp` is not available.
fn write_toml(job: &Job<'_>, path: &Path, task: &Task<'_>, report: &mut ClientReport) {
    let owned = storage_entries_for_task(task);
    let ops = build_storage_ops(task, &owned);
    let mode = if job.dry_run {
        DryRunMode::DryRun
    } else {
        DryRunMode::Apply
    };
    match tomlfile::apply(path, &ops, mode) {
        Ok(applied) => apply_storage_result(report, applied),
        Err(problem) => report.problem = Some(problem_from_storage(problem)),
    }
}

/// Writes `[[mcp_servers]]` array-of-tables entries into `path` (Mistral Vibe).
fn write_toml_array(job: &Job<'_>, path: &Path, task: &Task<'_>, report: &mut ClientReport) {
    let owned = storage_entries_for_task(task);
    let ops = build_storage_ops(task, &owned);
    let mode = if job.dry_run {
        DryRunMode::DryRun
    } else {
        DryRunMode::Apply
    };
    match tomlfile::apply_array(path, &ops, mode) {
        Ok(applied) => apply_storage_result(report, applied),
        Err(problem) => report.problem = Some(problem_from_storage(problem)),
    }
}

/// Writes YAML entries (`mcp_servers:` for Hermes, `extensions:` for Goose) into `path`.
fn write_yaml(
    job: &Job<'_>,
    path: &Path,
    task: &Task<'_>,
    report: &mut ClientReport,
    schema: yamlfile::YamlSchema,
) {
    let owned = storage_entries_for_task(task);
    let ops = build_storage_ops(task, &owned);
    let mode = if job.dry_run {
        DryRunMode::DryRun
    } else {
        DryRunMode::Apply
    };
    match yamlfile::apply_with(path, &ops, mode, schema) {
        Ok(applied) => apply_storage_result(report, applied),
        Err(problem) => report.problem = Some(problem_from_storage(problem)),
    }
}

/// Codex: `codex mcp add` and `codex mcp remove` when the installed `codex` has them (for user
/// scope), otherwise the `[mcp_servers.NAME]` tables of `config.toml` (including project-scoped
/// `.codex/config.toml`).
fn codex(job: &Job<'_>, path: &Path, task: &Task<'_>, report: &mut ClientReport) {
    if job.scope == Scope::Project {
        write_toml(job, path, task, report);
        return;
    }
    let found = job
        .env
        .find_program("codex")
        .filter(|program| codex_has_mcp_commands(program));
    let Some(program) = found else {
        write_toml(job, path, task, report);
        return;
    };
    let existing = match tomlfile::read_existing(path) {
        Ok(existing) => existing_from_storage(existing),
        Err(err) => {
            report.problem = Some(Problem::Failed(err.to_string()));
            return;
        }
    };
    let steps = plan_steps(
        task,
        &existing,
        |entry| {
            let mut args = vec!["mcp".to_owned(), "add".to_owned(), entry.name.clone()];
            for (key, value) in &entry.spec.env {
                args.push("--env".to_owned());
                args.push(format!("{key}={value}"));
            }
            args.push("--".to_owned());
            args.push(entry.spec.command.clone());
            args.extend(entry.spec.args.iter().cloned());
            Cmd {
                program: program.clone(),
                args,
                cwd: None,
            }
        },
        |name| Cmd {
            program: program.clone(),
            args: vec!["mcp".to_owned(), "remove".to_owned(), name.to_owned()],
            cwd: None,
        },
    );
    drive(job, report, steps, "codex", ProgramPresence::Found);
}
