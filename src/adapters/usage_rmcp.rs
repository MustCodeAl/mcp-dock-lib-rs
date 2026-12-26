//! Automatic `usage-rs` / `usage-lib` -> `rmcp` wrapper.
//!
//! Turn any `usage-rs` CLI (`MyCli::to_kdl()` or a parsed [`usage_lib::Spec`]) into a live
//! `rmcp::ServerHandler` without writing MCP tool schemas by hand:
//!
//! ```no_run
//! # fn run(kdl: &str) -> Result<(), mcp_dock_lib_rs::InstallError> {
//! let server = mcp_dock_lib_rs::usage_rmcp::UsageMcpServer::from_kdl(kdl, "/path/to/my-cli")?;
//! // Install into every detected AI client on the machine:
//! let _reports = mcp_dock_lib_rs::rmcp::install_detected(&server, ["mcp"])?;
//! # Ok(())
//! # }
//! ```

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;

use rmcp::handler::server::ServerHandler;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ErrorData,
    Implementation, ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig,
    Tool, ToolAnnotations,
};
use rmcp::service::{RequestContext, RoleServer};
use serde_json::{Map, Value, json};
use usage_lib::Spec;
use usage_lib::spec::arg::SpecArg;
use usage_lib::spec::cmd::SpecCommand;
use usage_lib::spec::effect::SpecCommandEffect;
use usage_lib::spec::flag::SpecFlag;

use crate::error::InstallError;

/// One generated MCP tool mapped back to its CLI subcommand path and argument metadata.
#[derive(Clone, Debug)]
struct MappedCommand {
    cmd_path: Vec<String>,
    args: Vec<ArgMapping>,
    flags: Vec<FlagMapping>,
}

#[derive(Clone, Debug)]
struct ArgMapping {
    key: String,
    variadic: bool,
}

#[derive(Clone, Debug)]
struct FlagMapping {
    key: String,
    long_flag: String,
    takes_value: bool,
    variadic: bool,
}

/// Converts a parsed [`usage_lib::Spec`] into `rmcp` [`Tool`] definitions with generated JSON
/// Schemas and [`ToolAnnotations`] derived from `usage`'s `effect = read|write|destructive`.
#[must_use]
pub fn usage_tools(spec: &Spec) -> Vec<Tool> {
    let skip = BTreeSet::new();
    let mut prefix = Vec::new();
    let mut out = Vec::new();
    collect_commands(&spec.cmd, &mut prefix, &skip, &mut out);
    out.into_iter().map(|(tool, _)| tool).collect()
}

/// `rmcp` [`ServerHandler`] synthesized directly from a `usage-rs` CLI specification.
///
/// Every visible leaf subcommand becomes an MCP tool whose JSON Schema is derived from the
/// command's flags, choices, defaults, and positional arguments, and whose
/// [`ToolAnnotations`] come directly from `effect = read|write|destructive`.
/// Invoking a tool executes `binary <subcommand...> <mapped-args...>` without a shell.
#[derive(Clone)]
pub struct UsageMcpServer {
    name: String,
    version: String,
    instructions: String,
    binary: PathBuf,
    commands: Arc<BTreeMap<String, MappedCommand>>,
    tool_list: Arc<[Tool]>,
}

impl std::fmt::Debug for UsageMcpServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UsageMcpServer")
            .field("name", &self.name)
            .field("version", &self.version)
            .field("binary", &self.binary)
            .field("tool_count", &self.tool_list.len())
            .finish()
    }
}

impl UsageMcpServer {
    /// Builds a [`UsageMcpServer`] from a `usage-rs` KDL spec string (e.g. `MyCli::to_kdl()`).
    ///
    /// # Errors
    /// Returns [`InstallError::ConfigRead`] if `kdl` is not a valid Usage KDL specification.
    pub fn from_kdl(kdl: &str, binary: impl Into<PathBuf>) -> Result<Self, InstallError> {
        let spec: Spec = kdl.parse().map_err(|source| InstallError::External {
            context: "invalid Usage KDL spec".to_owned(),
            source: Box::new(source),
        })?;
        Ok(Self::from_spec(&spec, binary, &[]))
    }

    /// Builds a [`UsageMcpServer`] from a parsed [`Spec`], skipping any subcommand whose full
    /// name (e.g. `"mcp"`, `"completions"`, `"spec"`) appears in `skip_commands`.
    #[must_use]
    pub fn from_spec(spec: &Spec, binary: impl Into<PathBuf>, skip_commands: &[&str]) -> Self {
        let skip: BTreeSet<&str> = skip_commands.iter().copied().collect();
        let mut prefix = Vec::new();
        let mut mapped = Vec::new();
        collect_commands(&spec.cmd, &mut prefix, &skip, &mut mapped);
        let mut commands = BTreeMap::new();
        let mut tool_list = Vec::with_capacity(mapped.len());
        for (tool, mapping) in mapped {
            commands.insert(tool.name.as_ref().to_owned(), mapping);
            tool_list.push(tool);
        }
        let name = if !spec.bin.is_empty() {
            spec.bin.as_str()
        } else if !spec.name.is_empty() {
            spec.name.as_str()
        } else {
            "usage-cli"
        }
        .to_owned();
        let version = spec.version.as_deref().unwrap_or("0.1.0").to_owned();
        let instructions = spec.about.as_deref().map_or_else(
            || format!("MCP wrapper generated automatically from `{name}` Usage CLI spec."),
            str::to_owned,
        );
        Self {
            name,
            version,
            instructions,
            binary: binary.into(),
            commands: Arc::new(commands),
            tool_list: Arc::from(tool_list),
        }
    }

    /// Returns the generated `rmcp` tool catalog.
    #[must_use]
    pub fn tools(&self) -> &[Tool] {
        &self.tool_list
    }

    fn build_argv<'a>(
        mapping: &'a MappedCommand,
        arguments: Option<&'a Map<String, Value>>,
    ) -> Result<Vec<Cow<'a, str>>, ErrorData> {
        let mut argv: Vec<Cow<'a, str>> = mapping
            .cmd_path
            .iter()
            .map(|segment| Cow::Borrowed(segment.as_str()))
            .collect();
        if let Some(map) = arguments {
            for flag in &mapping.flags {
                let Some(val) = map.get(&flag.key) else {
                    continue;
                };
                if val.is_null() {
                    continue;
                }
                if !flag.takes_value {
                    if val.as_bool() == Some(true) {
                        argv.push(Cow::Borrowed(flag.long_flag.as_str()));
                    }
                } else if flag.variadic {
                    let items = val.as_array().ok_or_else(|| {
                        ErrorData::invalid_params(
                            format!("flag `{}` expects an array of strings", flag.key),
                            None,
                        )
                    })?;
                    for item in items {
                        argv.push(Cow::Borrowed(flag.long_flag.as_str()));
                        argv.push(value_to_cli_string(item));
                    }
                } else {
                    argv.push(Cow::Borrowed(flag.long_flag.as_str()));
                    argv.push(value_to_cli_string(val));
                }
            }

            let mut needs_sep = false;
            for arg in &mapping.args {
                let Some(val) = map.get(&arg.key) else {
                    continue;
                };
                if val.is_null() {
                    continue;
                }
                if arg.variadic {
                    let items = val.as_array().ok_or_else(|| {
                        ErrorData::invalid_params(
                            format!("argument `{}` expects an array of strings", arg.key),
                            None,
                        )
                    })?;
                    for item in items {
                        let s = value_to_cli_string(item);
                        if !needs_sep && s.starts_with('-') {
                            argv.push(Cow::Borrowed("--"));
                            needs_sep = true;
                        }
                        argv.push(s);
                    }
                } else {
                    let s = value_to_cli_string(val);
                    if !needs_sep && s.starts_with('-') {
                        argv.push(Cow::Borrowed("--"));
                        needs_sep = true;
                    }
                    argv.push(s);
                }
            }
        }
        Ok(argv)
    }
}

#[expect(
    clippy::manual_async_fn,
    reason = "rmcp::ServerHandler declares methods returning `impl Future`"
)]
impl ServerHandler for UsageMcpServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(
                self.name.as_str(),
                self.version.as_str(),
            ))
            .with_instructions(self.instructions.as_str())
    }

    fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> impl std::future::Future<Output = Result<ListToolsResult, ErrorData>> + '_ {
        async move {
            Ok(ListToolsResult {
                tools: self.tool_list.to_vec(),
                ..Default::default()
            })
        }
    }

    fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> impl std::future::Future<Output = Result<CallToolResponse, ErrorData>> + '_ {
        async move {
            let Some(mapping) = self.commands.get(request.name.as_ref()) else {
                return Err(ErrorData::invalid_params(
                    format!("unknown tool `{}`", request.name),
                    None,
                ));
            };
            let argv = Self::build_argv(mapping, request.arguments.as_ref())?;
            let output = match tokio::process::Command::new(&self.binary)
                .args(argv.iter().map(Cow::as_ref))
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output()
                .await
            {
                Ok(output) => output,
                Err(err) => {
                    return Err(ErrorData::internal_error(
                        format!("failed running `{}`: {err}", self.binary.display()),
                        Some(serde_json::json!({ "io_kind": format!("{:?}", err.kind()) })),
                    ));
                }
            };
            let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
            let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
            let body = if output.status.success() {
                if stdout.is_empty() { stderr } else { stdout }
            } else if stderr.is_empty() {
                stdout
            } else if stdout.is_empty() {
                stderr
            } else {
                format!("{stdout}\n{stderr}")
            };
            let result = if output.status.success() {
                CallToolResult::success(vec![ContentBlock::text(body)])
            } else {
                CallToolResult::error(vec![ContentBlock::text(body)])
            };
            Ok(CallToolResponse::Complete(result))
        }
    }
}

fn collect_commands<'a>(
    cmd: &'a SpecCommand,
    prefix: &mut Vec<&'a str>,
    skip: &BTreeSet<&str>,
    out: &mut Vec<(Tool, MappedCommand)>,
) {
    for (sub_name, sub) in &cmd.subcommands {
        if sub.hide || skip.contains(sub_name.as_str()) {
            continue;
        }
        prefix.push(sub_name.as_str());
        if !skip.contains(prefix.join(" ").as_str()) {
            collect_visible_command(sub, prefix, skip, out);
        }
        prefix.pop();
    }
}

fn collect_visible_command<'a>(
    sub: &'a SpecCommand,
    prefix: &mut Vec<&'a str>,
    skip: &BTreeSet<&str>,
    out: &mut Vec<(Tool, MappedCommand)>,
) {
    if !sub.subcommands.values().any(|child| !child.hide) {
        out.push(build_mapped_command(sub, prefix));
        return;
    }
    collect_commands(sub, prefix, skip, out);
    if !sub.subcommand_required && (!sub.args.is_empty() || !sub.flags.is_empty()) {
        out.push(build_mapped_command(sub, prefix));
    }
}

fn build_mapped_command(cmd: &SpecCommand, path: &[&str]) -> (Tool, MappedCommand) {
    let tool_name = path
        .iter()
        .map(|s| s.replace('-', "_"))
        .collect::<Vec<_>>()
        .join("_");
    let description = cmd
        .help_long
        .as_deref()
        .or(cmd.help.as_deref())
        .unwrap_or("CLI subcommand")
        .to_owned();

    let mut properties = Map::new();
    let mut required = Vec::new();
    let mut flag_maps = Vec::new();
    let mut arg_maps = Vec::new();

    for flag in &cmd.flags {
        if let Some((schema, fm)) = flag_schema(flag) {
            if flag.required {
                required.push(json!(&fm.key));
            }
            properties.insert(fm.key.clone(), schema);
            flag_maps.push(fm);
        }
    }
    for arg in &cmd.args {
        if arg.hide {
            continue;
        }
        let key = sanitize_key(&arg.name);
        let schema = arg_schema(arg);
        if arg.required {
            required.push(json!(&key));
        }
        properties.insert(key.clone(), schema);
        arg_maps.push(ArgMapping {
            key,
            variadic: arg.var,
        });
    }

    let mut schema_obj = Map::new();
    schema_obj.insert("type".to_owned(), json!("object"));
    schema_obj.insert("properties".to_owned(), Value::Object(properties));
    if !required.is_empty() {
        schema_obj.insert("required".to_owned(), Value::Array(required));
    }

    let annotations = annotations_for_effect(cmd.effect);
    let tool =
        Tool::new(tool_name, description, Arc::new(schema_obj)).with_annotations(annotations);

    (
        tool,
        MappedCommand {
            cmd_path: path.iter().map(|segment| (*segment).to_owned()).collect(),
            args: arg_maps,
            flags: flag_maps,
        },
    )
}

fn flag_schema(flag: &SpecFlag) -> Option<(Value, FlagMapping)> {
    if flag.hide || flag.builtin {
        return None;
    }
    let long = flag.long.first()?;
    let key = sanitize_key(long);
    let mut obj = Map::new();
    if let Some(help) = flag.help.as_deref().or(flag.help_first_line.as_deref()) {
        obj.insert("description".to_owned(), json!(help));
    }
    let takes_value = flag.arg.is_some();
    if !takes_value {
        obj.insert("type".to_owned(), json!("boolean"));
    } else if flag.var {
        obj.insert("type".to_owned(), json!("array"));
        let mut items = Map::new();
        items.insert("type".to_owned(), json!("string"));
        if let Some(arg) = &flag.arg {
            insert_choices(&mut items, arg);
        }
        obj.insert("items".to_owned(), Value::Object(items));
    } else {
        obj.insert("type".to_owned(), json!("string"));
        if let Some(arg) = &flag.arg {
            insert_choices(&mut obj, arg);
        }
    }
    if let Some(default) = flag.default.first() {
        obj.insert("default".to_owned(), json!(default));
    }
    Some((
        Value::Object(obj),
        FlagMapping {
            key,
            long_flag: format!("--{long}"),
            takes_value,
            variadic: flag.var,
        },
    ))
}

fn arg_schema(arg: &SpecArg) -> Value {
    let mut obj = Map::new();
    if let Some(help) = arg.help.as_deref().or(arg.help_first_line.as_deref()) {
        obj.insert("description".to_owned(), json!(help));
    }
    if arg.var {
        obj.insert("type".to_owned(), json!("array"));
        let mut items = Map::new();
        items.insert("type".to_owned(), json!("string"));
        insert_choices(&mut items, arg);
        obj.insert("items".to_owned(), Value::Object(items));
    } else {
        obj.insert("type".to_owned(), json!("string"));
        insert_choices(&mut obj, arg);
    }
    if let Some(default) = arg.default.first() {
        obj.insert("default".to_owned(), json!(default));
    }
    Value::Object(obj)
}

fn insert_choices(obj: &mut Map<String, Value>, arg: &SpecArg) {
    if let Some(choices) = &arg.choices
        && !choices.choices.is_empty()
    {
        obj.insert("enum".to_owned(), json!(&choices.choices));
    }
}

fn annotations_for_effect(effect: Option<SpecCommandEffect>) -> ToolAnnotations {
    match effect {
        Some(SpecCommandEffect::Read) => ToolAnnotations::new()
            .read_only(true)
            .destructive(false)
            .idempotent(true),
        Some(SpecCommandEffect::Write) => {
            ToolAnnotations::new().read_only(false).destructive(false)
        }
        Some(SpecCommandEffect::Destructive) => {
            ToolAnnotations::new().read_only(false).destructive(true)
        }
        None => ToolAnnotations::new(),
    }
}

fn sanitize_key(raw: &str) -> String {
    raw.replace('-', "_")
}

fn value_to_cli_string(value: &Value) -> Cow<'_, str> {
    match value {
        Value::String(s) => Cow::Borrowed(s.as_str()),
        Value::Bool(b) => Cow::Owned(b.to_string()),
        Value::Number(n) => Cow::Owned(n.to_string()),
        other => Cow::Owned(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_usage_kdl_into_rmcp_tools_with_effects_and_argv() {
        let kdl = r#"
bin "demo"
version "1.2.3"
about "Demo CLI"
cmd "check" help="Run checks" effect="read" {
    flag "--strict" help="Fail on warnings"
    flag "--format <FORMAT>" help="Output format" {
        choices "human" "json"
    }
    arg "[path]" help="Target path"
}
cmd "clean" help="Remove files" effect="destructive" {
    flag "--force" help="Skip prompt"
}
"#;
        let server = UsageMcpServer::from_kdl(kdl, "/bin/echo").unwrap();
        assert_eq!(server.get_info().server_info.name, "demo");
        assert_eq!(server.tools().len(), 2);

        let check = server.tools().iter().find(|t| t.name == "check").unwrap();
        assert_eq!(
            check.annotations.as_ref().and_then(|a| a.read_only_hint),
            Some(true)
        );
        let clean = server.tools().iter().find(|t| t.name == "clean").unwrap();
        assert_eq!(
            clean.annotations.as_ref().and_then(|a| a.destructive_hint),
            Some(true)
        );

        let mapping = server.commands.get("check").unwrap();
        let mut args = Map::new();
        args.insert("strict".into(), json!(true));
        args.insert("format".into(), json!("json"));
        args.insert("path".into(), json!("-weird"));
        let argv = UsageMcpServer::build_argv(mapping, Some(&args)).unwrap();
        assert_eq!(
            argv,
            vec!["check", "--strict", "--format", "json", "--", "-weird"]
        );
    }
}
