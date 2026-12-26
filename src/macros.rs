//! Expressive declarative macros for common `mcp-dock` workflows with zero proc-macro overhead.
//!
//! All macros expand cleanly against `$crate` paths and are also re-exported in [`crate::prelude`].

/// Builds a [`crate::Dock`] with concise key-value options or shorthand `(name, [args...])`.
///
/// Supported options (in any order, comma-separated):
/// - `command: expr`
/// - `args: [expr, ...]`
/// - `env: { key => val, ... }`
/// - `env_ref: [key, ...]`
/// - `remote_http: expr`
/// - `header: { name => val, ... }`
/// - `scope: user | project | expr`
/// - `clients: expr`
/// - `only: [client, ...]`
/// - `except: [client, ...]`
/// - `overwrite: true | false | expr`
/// - `dry_run: true`
///
/// # Examples
///
/// ```
/// use mcp_dock_lib_rs::{Client, dock};
///
/// let builder = mcp_dock_lib_rs::dock!(
///     "my-tool",
///     command: "/opt/bin/my-tool",
///     args: ["mcp", "--stdio"],
///     env: { "LOG_LEVEL" => "info" },
///     env_ref: ["MY_API_KEY"],
///     scope: project,
///     only: [Client::Cursor, Client::Antigravity],
///     dry_run: true,
/// );
/// let entries = builder.build_entries().expect("entries");
/// assert_eq!(entries[0].name, "my-tool");
/// assert_eq!(entries[0].spec.env.get("MY_API_KEY").map(String::as_str), Some("${MY_API_KEY}"));
///
/// // Shorthand form:
/// let quick = mcp_dock_lib_rs::dock!("my-tool", ["mcp"]);
/// assert_eq!(quick.build_entries().is_ok(), true);
/// ```
#[macro_export]
macro_rules! dock {
    ($name:expr, [$($arg:expr),* $(,)?]) => {
        $crate::Dock::new($name).args([$($arg),*])
    };
    ($name:expr $(, $($rest:tt)*)?) => {{
        let builder = $crate::Dock::new($name);
        $crate::__dock_apply!(builder $(, $($rest)*)?)
    }};
}

#[doc(hidden)]
#[macro_export]
macro_rules! __dock_apply {
    ($b:expr $(,)?) => {
        $b
    };
    ($b:expr, command: $cmd:expr $(, $($rest:tt)*)?) => {
        $crate::__dock_apply!($b.command($cmd) $(, $($rest)*)?)
    };
    ($b:expr, remote_http: $url:expr $(, $($rest:tt)*)?) => {
        $crate::__dock_apply!($b.remote_http($url) $(, $($rest)*)?)
    };
    ($b:expr, args: [$($arg:expr),* $(,)?] $(, $($rest:tt)*)?) => {
        $crate::__dock_apply!($b.args([$($arg),*]) $(, $($rest)*)?)
    };
    ($b:expr, env: { $($k:expr => $v:expr),* $(,)? } $(, $($rest:tt)*)?) => {
        $crate::__dock_apply!($b $(.env($k, $v))* $(, $($rest)*)?)
    };
    ($b:expr, env_ref: [$($k:expr),* $(,)?] $(, $($rest:tt)*)?) => {
        $crate::__dock_apply!($b $(.env_ref($k))* $(, $($rest)*)?)
    };
    ($b:expr, header: { $($k:expr => $v:expr),* $(,)? } $(, $($rest:tt)*)?) => {
        $crate::__dock_apply!($b $(.header($k, $v))* $(, $($rest)*)?)
    };
    ($b:expr, scope: user $(, $($rest:tt)*)?) => {
        $crate::__dock_apply!($b.user_scope() $(, $($rest)*)?)
    };
    ($b:expr, scope: project $(, $($rest:tt)*)?) => {
        $crate::__dock_apply!($b.project_scope() $(, $($rest)*)?)
    };
    ($b:expr, scope: $scope:expr $(, $($rest:tt)*)?) => {
        $crate::__dock_apply!($b.scope($scope) $(, $($rest)*)?)
    };
    ($b:expr, clients: $clients:expr $(, $($rest:tt)*)?) => {
        $crate::__dock_apply!($b.clients($clients) $(, $($rest)*)?)
    };
    ($b:expr, only: [$($c:expr),* $(,)?] $(, $($rest:tt)*)?) => {
        $crate::__dock_apply!($b.only([$($c),*]) $(, $($rest)*)?)
    };
    ($b:expr, except: [$($c:expr),* $(,)?] $(, $($rest:tt)*)?) => {
        $crate::__dock_apply!($b.except([$($c),*]) $(, $($rest)*)?)
    };
    ($b:expr, overwrite: true $(, $($rest:tt)*)?) => {
        $crate::__dock_apply!($b.overwrite($crate::OverwriteMode::Overwrite) $(, $($rest)*)?)
    };
    ($b:expr, overwrite: false $(, $($rest:tt)*)?) => {
        $crate::__dock_apply!($b.overwrite($crate::OverwriteMode::Preserve) $(, $($rest)*)?)
    };
    ($b:expr, overwrite: $mode:expr $(, $($rest:tt)*)?) => {
        $crate::__dock_apply!($b.overwrite($mode) $(, $($rest)*)?)
    };
    ($b:expr, dry_run: true $(, $($rest:tt)*)?) => {
        $crate::__dock_apply!($b.dry_run() $(, $($rest)*)?)
    };
    ($b:expr, dry_run: false $(, $($rest:tt)*)?) => {
        $crate::__dock_apply!($b $(, $($rest)*)?)
    };
    ($b:expr, env_override: $env:expr $(, $($rest:tt)*)?) => {
        $crate::__dock_apply!($b.with_env($env) $(, $($rest)*)?)
    };
}

/// Builds a [`crate::ServerEntry`] with concise syntax and optional environment variables.
///
/// # Examples
///
/// ```
/// let entry = mcp_dock_lib_rs::dock_server!("demo", "/usr/local/bin/demo-mcp", ["mcp"]);
/// assert_eq!(entry.name, "demo");
///
/// let with_env = mcp_dock_lib_rs::dock_server!(
///     "demo",
///     "/usr/local/bin/demo-mcp",
///     ["mcp", "--fast"],
///     { "MODE" => "strict" }
/// );
/// assert_eq!(with_env.spec.env.get("MODE").map(String::as_str), Some("strict"));
/// ```
#[macro_export]
macro_rules! dock_server {
    ($name:expr, $cmd:expr, [$($arg:expr),* $(,)?]) => {
        $crate::ServerEntry::new($name, $cmd, [$($arg),*])
    };
    ($name:expr, $cmd:expr, [$($arg:expr),* $(,)?], { $($k:expr => $v:expr),* $(,)? }) => {
        $crate::ServerEntry::new($name, $cmd, [$($arg),*])
            $(.with_env($k, $v))*
    };
}

/// Compatibility alias for [`dock_server!`].
///
/// ```
/// let entry = mcp_dock_lib_rs::dock_entry!("demo", "/usr/local/bin/demo-mcp", ["mcp"]);
/// assert_eq!(entry.name, "demo");
/// ```
#[macro_export]
macro_rules! dock_entry {
    ($($tt:tt)*) => {
        $crate::dock_server!($($tt)*)
    };
}

/// Declares multiple [`crate::ServerEntry`] items in one `Vec<ServerEntry>`.
///
/// ```
/// let servers = mcp_dock_lib_rs::dock_servers![
///     "main" => ("/opt/bin/my-mcp", ["mcp"]),
///     "dev" => ("/opt/bin/my-mcp", ["mcp", "--dev"], { "LOG_LEVEL" => "debug" }),
/// ];
/// assert_eq!(servers.len(), 2);
/// assert_eq!(servers[1].name, "dev");
/// ```
#[macro_export]
macro_rules! dock_servers {
    ($($name:expr => ($cmd:expr, [$($arg:expr),* $(,)?] $(, { $($k:expr => $v:expr),* $(,)? })?)),* $(,)?) => {
        ::std::vec![
            $(
                $crate::dock_server!($name, $cmd, [$($arg),*] $(, { $($k => $v),* })?)
            ),*
        ]
    };
}

/// Registers the currently running executable into detected or selected MCP clients in one call.
///
/// Supports:
/// - `dock_install!("my-tool", ["mcp"])` -> `Result<DockSummary, InstallError>`
/// - `dock_install!("my-tool", ["mcp"], { "K" => "V" })`
/// - `dock_install!("my-tool", args: ["mcp"], clients: [Client::Cursor], env: { "K" => "V" })`
/// - `dock_install!("my-tool", args: ["mcp"], verify: true)` -> `Result<(DockSummary, Vec<InstallVerification>), InstallError>`
///
/// ```no_run
/// let summary = mcp_dock_lib_rs::dock_install!("my-tool", ["mcp"])?;
/// assert!(summary.is_ok());
/// # Ok::<(), mcp_dock_lib_rs::InstallError>(())
/// ```
#[macro_export]
macro_rules! dock_install {
    ($name:expr, [$($arg:expr),* $(,)?]) => {
        $crate::dock($name, [$($arg),*]).install()
    };
    ($name:expr, [$($arg:expr),* $(,)?], { $($k:expr => $v:expr),* $(,)? }) => {
        $crate::dock($name, [$($arg),*])
            $(.env($k, $v))*
            .install()
    };
    ($name:expr, args: [$($arg:expr),* $(,)?], verify: true $(, $($rest:tt)*)?) => {
        $crate::dock!($name, args: [$($arg),*] $(, $($rest)*)?).install_and_verify()
    };
    ($name:expr, $($rest:tt)+) => {
        $crate::dock!($name, $($rest)+).install()
    };
}

/// Removes a server entry from detected or selected MCP clients in one call.
///
/// ```no_run
/// let summary = mcp_dock_lib_rs::dock_uninstall!("my-tool")?;
/// assert!(summary.is_ok());
/// # Ok::<(), mcp_dock_lib_rs::InstallError>(())
/// ```
#[macro_export]
macro_rules! dock_uninstall {
    ($name:expr) => {
        $crate::Dock::new($name).uninstall()
    };
    ($name:expr, $($rest:tt)+) => {
        $crate::dock!($name, $($rest)+).uninstall()
    };
}

/// Inspects registration status for a server across detected or selected clients.
///
/// ```no_run
/// let statuses = mcp_dock_lib_rs::dock_status!("my-tool", ["mcp"])?;
/// # let _ = statuses;
/// # Ok::<(), mcp_dock_lib_rs::InstallError>(())
/// ```
#[macro_export]
macro_rules! dock_status {
    ($name:expr, [$($arg:expr),* $(,)?]) => {
        $crate::dock($name, [$($arg),*]).status()
    };
    ($name:expr, $($rest:tt)+) => {
        $crate::dock!($name, $($rest)+).status()
    };
}

/// Re-reads and verifies an installed server's configuration across detected or selected clients.
///
/// ```no_run
/// let checks = mcp_dock_lib_rs::dock_verify!("my-tool", ["mcp"])?;
/// # let _ = checks;
/// # Ok::<(), mcp_dock_lib_rs::InstallError>(())
/// ```
#[macro_export]
macro_rules! dock_verify {
    ($name:expr, [$($arg:expr),* $(,)?]) => {
        $crate::dock($name, [$($arg),*]).verify()
    };
    ($name:expr, $($rest:tt)+) => {
        $crate::dock!($name, $($rest)+).verify()
    };
}

/// Audits supported MCP clients on the current host (or a custom `Env` / client list) without
/// needing an expected server list.
///
/// ```no_run
/// let report = mcp_dock_lib_rs::dock_audit!()?;
/// println!("{}", report.format_human());
/// # Ok::<(), mcp_dock_lib_rs::InstallError>(())
/// ```
#[macro_export]
macro_rules! dock_audit {
    () => {
        $crate::audit_detected()
    };
    (clients: [$($c:expr),* $(,)?]) => {
        $crate::Env::detect().map(|env| $crate::audit_all_clients(&env, &[$($c),*]))
    };
    ($env:expr) => {
        $crate::audit_all_clients($env, &$crate::Client::ALL)
    };
    ($env:expr, [$($c:expr),* $(,)?]) => {
        $crate::audit_all_clients($env, &[$($c),*])
    };
}

/// Builds a `Vec<(String, ServerTarget)>` for [`crate::HarnessSpec::new`].
///
/// ```
/// use mcp_dock_lib_rs::ServerTarget;
///
/// let servers = mcp_dock_lib_rs::dock_targets![
///     "demo" => ServerTarget::local_binary("/usr/local/bin/demo-mcp", ["mcp"]),
///     "remote" => ServerTarget::streamable_http("https://mcp.example.com/mcp"),
/// ];
/// assert_eq!(servers.len(), 2);
/// ```
#[macro_export]
macro_rules! dock_targets {
    ($($name:expr => $target:expr),* $(,)?) => {
        ::std::vec![$((::std::string::String::from($name), $target)),*]
    };
}
