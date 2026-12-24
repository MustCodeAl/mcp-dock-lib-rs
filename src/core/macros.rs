//! Ergonomic declarative macros for common `mcp-dock` workflows with zero proc-macro overhead.
//!
//! These macros complement the builder API in [`mod@crate::dock`] when registering servers, building
//! [`crate::Entry`] values with environment variables, or triggering a zero-config audit in a
//! single line.

/// Builds an [`crate::Entry`] with concise syntax and optional environment variables.
///
/// # Examples
///
/// ```
/// let entry = mcp_dock_lib_rs::dock_entry!("demo", "/usr/local/bin/demo-mcp", ["mcp"]);
/// assert_eq!(entry.name, "demo");
///
/// let with_env = mcp_dock_lib_rs::dock_entry!(
///     "demo",
///     "/usr/local/bin/demo-mcp",
///     ["mcp", "--fast"],
///     { "MODE" => "strict" }
/// );
/// assert_eq!(with_env.spec.env.get("MODE").map(String::as_str), Some("strict"));
/// ```
#[macro_export]
macro_rules! dock_entry {
    ($name:expr, $cmd:expr, [$($arg:expr),* $(,)?]) => {
        $crate::Entry {
            name: ::std::string::String::from($name),
            spec: $crate::LaunchSpec {
                command: ::std::string::String::from($cmd),
                args: ::std::vec![$(::std::string::String::from($arg)),*],
                env: ::std::collections::BTreeMap::new(),
            },
        }
    };
    ($name:expr, $cmd:expr, [$($arg:expr),* $(,)?], { $($k:expr => $v:expr),* $(,)? }) => {
        {
            let mut env = ::std::collections::BTreeMap::new();
            $(
                env.insert(::std::string::String::from($k), ::std::string::String::from($v));
            )*
            $crate::Entry {
                name: ::std::string::String::from($name),
                spec: $crate::LaunchSpec {
                    command: ::std::string::String::from($cmd),
                    args: ::std::vec![$(::std::string::String::from($arg)),*],
                    env,
                },
            }
        }
    };
}

/// Registers the currently running executable into every detected MCP client in one call.
///
/// ```no_run
/// let reports = mcp_dock_lib_rs::dock_install!("my-tool", ["mcp"])?;
/// # Ok::<(), mcp_dock_lib_rs::InstallError>(())
/// ```
#[macro_export]
macro_rules! dock_install {
    ($name:expr, [$($arg:expr),* $(,)?]) => {
        $crate::dock($name, [$($arg),*]).install_detected()
    };
    ($name:expr, [$($arg:expr),* $(,)?], { $($k:expr => $v:expr),* $(,)? }) => {
        $crate::dock($name, [$($arg),*])
            $(.env($k, $v))*
            .install_detected()
    };
}

/// Automatically audits every supported MCP client on the current host without needing an
/// expected server list.
///
/// ```no_run
/// let report = mcp_dock_lib_rs::dock_audit!()?;
/// println!("{}", report.format_human());
/// # Ok::<(), mcp_dock_lib_rs::InstallError>(())
/// ```
#[macro_export]
macro_rules! dock_audit {
    () => {
        $crate::Env::detect().map(|env| $crate::audit_all_clients(&env, &$crate::Client::ALL))
    };
    ($env:expr) => {
        $crate::audit_all_clients($env, &$crate::Client::ALL)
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
