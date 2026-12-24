//! Security validation helpers protecting configs, headers, URLs, and names from injection,
//! path traversal, accidental secret leakage, and insecure cleartext remote endpoints.

use crate::error::InstallError;

/// Validates a server entry or asset name against path traversal and control-character injection.
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if `name` is empty or contains characters outside
/// ASCII alphanumeric, `-`, and `_`.
pub fn validate_safe_name(name: &str) -> Result<(), InstallError> {
    let ok = !name.is_empty()
        && name.len() <= 128
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if ok {
        Ok(())
    } else {
        Err(InstallError::ConfigRead(format!(
            "unsafe identifier `{name}`: use 1..=128 ASCII letters, digits, `-`, or `_`"
        )))
    }
}

/// Validates an environment variable name so callers cannot accidentally pass a literal secret
/// token or shell metacharacters where an env var placeholder belongs.
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if `var_name` is empty, starts with a digit, or contains
/// non-`[A-Z0-9_]` characters.
pub fn validate_env_var_name(var_name: &str) -> Result<(), InstallError> {
    let mut chars = var_name.chars();
    let Some(first) = chars.next() else {
        return Err(InstallError::ConfigRead(
            "environment variable name cannot be empty".to_owned(),
        ));
    };
    let valid_first = first.is_ascii_alphabetic() || first == '_';
    let valid_rest = chars.all(|c| c.is_ascii_alphanumeric() || c == '_');
    if valid_first && valid_rest {
        Ok(())
    } else {
        Err(InstallError::ConfigRead(format!(
            "invalid environment variable name `{var_name}` (pass a variable name like `MY_MCP_TOKEN`, not a raw secret)"
        )))
    }
}

/// Validates an HTTP header name/value pair against CRLF/control-character injection.
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if the header name or value contains control characters.
pub fn validate_header(name: &str, value: &str) -> Result<(), InstallError> {
    if name.is_empty()
        || name
            .chars()
            .any(|c| c.is_ascii_control() || c == ':' || c == ' ')
    {
        return Err(InstallError::ConfigRead(format!(
            "invalid HTTP header name `{name}`"
        )));
    }
    if value.chars().any(|c| c == '\r' || c == '\n' || c == '\0') {
        return Err(InstallError::ConfigRead(format!(
            "HTTP header `{name}` contains forbidden control characters"
        )));
    }
    Ok(())
}

/// Validates a remote MCP endpoint URL: requires `http://`, `https://`, `ws://`, or `wss://`,
/// rejects embedded `user:pass@` credentials, and rejects whitespace/control characters.
///
/// # Errors
/// Returns [`InstallError::ConfigRead`] if the URL is malformed, uses an unsafe scheme, embeds
/// credentials, or contains control characters.
pub fn validate_endpoint_url(url: &str) -> Result<(), InstallError> {
    if url.is_empty()
        || url
            .chars()
            .any(|c| c.is_ascii_control() || c.is_whitespace())
    {
        return Err(InstallError::ConfigRead(format!(
            "invalid MCP endpoint URL `{url}`"
        )));
    }
    let Some((scheme, rest)) = url.split_once("://") else {
        return Err(InstallError::ConfigRead(format!(
            "MCP endpoint URL `{url}` must include a scheme (`https://`, `http://`, `wss://`, or `ws://`)"
        )));
    };
    if !matches!(scheme, "https" | "http" | "wss" | "ws") {
        return Err(InstallError::ConfigRead(format!(
            "unsupported MCP URL scheme `{scheme}`; expected https, http, wss, or ws"
        )));
    }
    let authority = rest.split('/').next().unwrap_or(rest);
    if authority.is_empty() {
        return Err(InstallError::ConfigRead(format!(
            "MCP endpoint URL `{url}` is missing a host"
        )));
    }
    if authority.contains('@') {
        return Err(InstallError::ConfigRead(
            "MCP endpoint URL must not embed credentials (`user:pass@host`); use AuthKind/headers with `${ENV_VAR}` instead".to_owned(),
        ));
    }
    Ok(())
}

/// Returns `true` when `url` uses cleartext `http://` or `ws://` for a non-loopback host.
#[must_use]
pub fn is_insecure_remote_url(url: &str) -> bool {
    let cleartext = url.starts_with("http://") || url.starts_with("ws://");
    let loopback =
        url.contains("://127.0.0.1") || url.contains("://localhost") || url.contains("://[::1]");
    cleartext && !loopback
}

/// Escapes control characters and quotes for safe single-line double-quoted YAML/TOML scalars.
#[must_use]
pub fn escape_quoted_scalar(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Returns `true` when `key`/`value` look like a hardcoded credential rather than an env placeholder.
#[must_use]
pub fn looks_like_secret_value(key: &str, value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('$')
        || (trimmed.starts_with('{') && trimmed.ends_with('}'))
        || trimmed.contains("${")
        || trimmed.eq_ignore_ascii_case("your_token_here")
        || trimmed.eq_ignore_ascii_case("changeme")
    {
        return false;
    }
    let known_prefix = [
        "sk-",
        "pk_live_",
        "sk_live_",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "github_pat_",
        "AKIA",
        "ASIA",
        "AIza",
        "xoxb-",
        "xoxp-",
        "glpat-",
    ]
    .iter()
    .any(|prefix| trimmed.starts_with(prefix));
    if known_prefix && trimmed.len() >= 12 {
        return true;
    }
    if let Some(rest) = trimmed
        .strip_prefix("Bearer ")
        .or_else(|| trimmed.strip_prefix("bearer "))
        .or_else(|| trimmed.strip_prefix("Basic "))
        .or_else(|| trimmed.strip_prefix("basic "))
    {
        let token = rest.trim();
        return !token.is_empty() && !token.starts_with('$') && !token.starts_with('<');
    }
    let k = key.to_ascii_lowercase();
    let sensitive_key = k.contains("secret")
        || k.contains("token")
        || k.contains("password")
        || k.contains("passwd")
        || k.contains("api_key")
        || k.contains("apikey")
        || k.contains("private_key")
        || k.contains("client_secret")
        || k == "authorization"
        || k == "auth";
    sensitive_key && trimmed.len() >= 16 && !trimmed.starts_with('<')
}

/// Redacts common token prefixes, bearer/basic credentials, and sensitive quoted assignments.
#[must_use]
pub fn redact_secrets(text: &str) -> String {
    let mut lines_out = Vec::new();
    for line in text.lines() {
        lines_out.push(redact_line(line));
    }
    let mut joined = lines_out.join("\n");
    if text.ends_with('\n') {
        joined.push('\n');
    }
    joined
}

fn redact_line(line: &str) -> String {
    let lower = line.to_ascii_lowercase();
    let has_sensitive_key = [
        "secret",
        "token",
        "password",
        "passwd",
        "api_key",
        "apikey",
        "authorization",
        "client_secret",
        "private_key",
    ]
    .iter()
    .any(|k| lower.contains(k));
    if has_sensitive_key {
        for sep in [":", "="] {
            if let Some((lhs, rhs)) = line.split_once(sep) {
                let rhs_trim = rhs.trim();
                let inner = rhs_trim
                    .trim_end_matches(',')
                    .trim_matches('"')
                    .trim_matches('\'');
                if looks_like_secret_value(lhs, inner) {
                    let trailing = if rhs_trim.ends_with(',') { "," } else { "" };
                    let quote = if rhs_trim.starts_with('"') {
                        "\""
                    } else if rhs_trim.starts_with('\'') {
                        "'"
                    } else {
                        ""
                    };
                    return format!("{lhs}{sep} {quote}<REDACTED>{quote}{trailing}");
                }
            }
        }
    }
    let mut out = line.to_owned();
    for prefix in [
        "sk-",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "github_pat_",
        "AKIA",
        "AIza",
        "xoxb-",
        "xoxp-",
        "glpat-",
    ] {
        while let Some(pos) = out.find(prefix) {
            let tail = &out[pos..];
            let end_rel = tail
                .find(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
                .unwrap_or(tail.len());
            if end_rel <= prefix.len() + 6 {
                break;
            }
            out.replace_range(pos..pos + end_rel, "<REDACTED>");
        }
    }
    out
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
