//! Security validation helpers protecting configs, headers, URLs, and names from injection,
//! path traversal, accidental secret leakage, and insecure cleartext remote endpoints.

use crate::core::error::InstallError;
use crate::storage::redact::{
    check_endpoint_url, check_env_var_name, check_header, check_safe_name,
};

pub use crate::storage::redact::{
    escape_quoted_scalar, is_insecure_remote_url, looks_like_secret_value, redact_secrets,
};

/// Validates a server entry or asset name against path traversal and control-character injection.
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if `name` is empty or contains characters outside
/// ASCII alphanumeric, `-`, and `_`.
pub fn validate_safe_name(name: &str) -> Result<(), InstallError> {
    check_safe_name(name).map_err(Into::into)
}

/// Validates an environment variable name so callers cannot accidentally pass a literal secret
/// token or shell metacharacters where an env var placeholder belongs.
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if `var_name` is empty, starts with a digit, or contains
/// non-`[A-Z0-9_]` characters.
pub fn validate_env_var_name(var_name: &str) -> Result<(), InstallError> {
    check_env_var_name(var_name).map_err(Into::into)
}

/// Validates an HTTP header name/value pair against CRLF/control-character injection.
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if the header name or value contains control characters.
pub fn validate_header(name: &str, value: &str) -> Result<(), InstallError> {
    check_header(name, value).map_err(Into::into)
}

/// Validates a remote MCP endpoint URL: requires `http://`, `https://`, `ws://`, or `wss://`,
/// rejects embedded `user:pass@` credentials, and rejects whitespace/control characters.
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if the URL is malformed, uses an unsafe scheme, embeds
/// credentials, or contains control characters.
pub fn validate_endpoint_url(url: &str) -> Result<(), InstallError> {
    check_endpoint_url(url).map_err(Into::into)
}

/// Returns `true` when `command` + `args` invoke a shell interpreter string (`sh -c`, `cmd /c`, etc.).
#[must_use]
pub fn is_shell_wrapper(command: &str, args: &[String]) -> bool {
    let base = std::path::Path::new(command)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(command)
        .to_ascii_lowercase();
    let flag = args.first().map(String::as_str);
    match base.as_str() {
        "sh" | "bash" | "zsh" | "dash" | "fish" => matches!(flag, Some("-c" | "-lc" | "-ic")),
        "cmd" | "cmd.exe" => flag.is_some_and(|f| f.eq_ignore_ascii_case("/c")),
        "powershell" | "powershell.exe" | "pwsh" | "pwsh.exe" => flag.is_some_and(|f| {
            f.eq_ignore_ascii_case("-c")
                || f.eq_ignore_ascii_case("-command")
                || f.eq_ignore_ascii_case("-encodedcommand")
        }),
        _ => false,
    }
}

/// Inspects an `npx` invocation, returning `(missing_yes_flag, unpinned_package)`.
#[must_use]
pub fn inspect_npx_args(command: &str, args: &[String]) -> (bool, bool) {
    let base = std::path::Path::new(command)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(command);
    if base != "npx" && base != "npx.cmd" {
        return (false, false);
    }
    let has_yes = args.iter().any(|a| a == "-y" || a == "--yes");
    let pkg = args.iter().find(|a| !a.starts_with('-'));
    let unpinned = pkg.is_some_and(|p| {
        if let Some(rest) = p.strip_prefix('@') {
            !rest.contains('@')
        } else {
            !p.contains('@')
        }
    });
    (!has_yes, unpinned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_traversal_embedded_creds_crlf_and_raw_secret_env_names() {
        assert!(validate_safe_name("../../etc/passwd").is_err());
        assert!(validate_safe_name("good-name_1").is_ok());

        assert!(validate_env_var_name("sk-live-secret123").is_err());
        assert!(validate_env_var_name("MY_MCP_TOKEN").is_ok());

        assert!(validate_header("Authorization", "Bearer ok\r\nX-Evil: 1").is_err());
        assert!(validate_header("Authorization", "Bearer ${TOKEN}").is_ok());

        assert!(validate_endpoint_url("file:///etc/passwd").is_err());
        assert!(validate_endpoint_url("https://user:pass@mcp.example.com/mcp").is_err());
        assert!(validate_endpoint_url("https://mcp.example.com/mcp").is_ok());

        assert!(is_insecure_remote_url("http://mcp.example.com/mcp"));
        assert!(!is_insecure_remote_url("http://127.0.0.1:8931/mcp"));
        assert!(!is_insecure_remote_url("wss://mcp.example.com/ws"));

        assert_eq!(escape_quoted_scalar("a\nb\"c\\d"), "\"a\\nb\\\"c\\\\d\"");
    }

    #[test]
    fn detects_and_redacts_secrets_shells_and_unpinned_npx() {
        assert!(looks_like_secret_value(
            "API_KEY",
            "sk-live1234567890abcdef"
        ));
        assert!(!looks_like_secret_value("API_KEY", "${MY_API_KEY}"));
        assert!(looks_like_secret_value("Authorization", "Bearer abc123def"));
        let redacted = redact_secrets("  \"API_KEY\": \"sk-live1234567890abcdef\",\n");
        assert!(!redacted.contains("sk-live1234567890abcdef"));
        assert!(redacted.contains("<REDACTED>"));

        assert!(is_shell_wrapper(
            "/bin/sh",
            &["-c".to_owned(), "foo".to_owned()]
        ));
        assert!(!is_shell_wrapper("/opt/bin/sbrs-mcp", &["mcp".to_owned()]));
        assert_eq!(
            inspect_npx_args("npx", &["@scope/pkg".to_owned()]),
            (true, true)
        );
        assert_eq!(
            inspect_npx_args("npx", &["-y".to_owned(), "@scope/pkg@1.2.3".to_owned()]),
            (false, false)
        );
    }
}
