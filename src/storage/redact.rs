//! Leaf secret-detection, redaction, scalar escaping, and pure string validation helpers.
//!
//! Keeping these primitives in Layer 0 lets `core` validate names, headers, URLs, and env maps
//! without depending upward on `health::security` or `health::secrets`.

use std::collections::BTreeMap;

const TOKEN_PREFIXES: &[&str] = &[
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
];

const SENSITIVE_KEYS: &[&str] = &[
    "secret",
    "token",
    "password",
    "passwd",
    "api_key",
    "apikey",
    "authorization",
    "client_secret",
    "private_key",
];

/// Failure returned when validating an identifier, environment variable name, HTTP header, or URL.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum ValidationError {
    /// Server or asset name violated `[A-Za-z0-9_-]{1,128}`.
    #[error("unsafe identifier `{name}`: use 1..=128 ASCII letters, digits, `-`, or `_`")]
    UnsafeName {
        /// Rejected identifier string.
        name: String,
    },
    /// Environment variable name was empty.
    #[error("environment variable name cannot be empty")]
    EmptyEnvVarName,
    /// Environment variable name did not match `[A-Za-z_][A-Za-z0-9_]*`.
    #[error(
        "invalid environment variable name `{name}` (pass a variable name like `MY_MCP_TOKEN`, not a raw secret)"
    )]
    InvalidEnvVarName {
        /// Rejected environment variable name.
        name: String,
    },
    /// HTTP header name was empty or contained invalid characters.
    #[error("invalid HTTP header name `{name}`")]
    InvalidHeaderName {
        /// Rejected header name.
        name: String,
    },
    /// HTTP header value contained CRLF or NUL characters.
    #[error("HTTP header `{name}` contains forbidden control characters")]
    InvalidHeaderValue {
        /// Header name whose value was rejected.
        name: String,
    },
    /// Endpoint URL was empty or contained whitespace/control characters.
    #[error("invalid MCP endpoint URL `{url}`")]
    InvalidEndpointUrl {
        /// Rejected URL string.
        url: String,
    },
    /// Endpoint URL omitted its scheme (`https://`, `http://`, `wss://`, or `ws://`).
    #[error(
        "MCP endpoint URL `{url}` must include a scheme (`https://`, `http://`, `wss://`, or `ws://`)"
    )]
    MissingUrlScheme {
        /// Rejected URL string.
        url: String,
    },
    /// Endpoint URL used a scheme outside `https`, `http`, `wss`, or `ws`.
    #[error("unsupported MCP URL scheme `{scheme}`; expected https, http, wss, or ws")]
    UnsupportedUrlScheme {
        /// Rejected scheme portion.
        scheme: String,
    },
    /// Endpoint URL had an empty authority/host segment.
    #[error("MCP endpoint URL `{url}` is missing a host")]
    MissingUrlHost {
        /// Rejected URL string.
        url: String,
    },
    /// Endpoint URL embedded `user:pass@host` credentials.
    #[error(
        "MCP endpoint URL must not embed credentials (`user:pass@host`); use AuthKind/headers with `${{ENV_VAR}}` instead"
    )]
    EmbeddedUrlCredentials,
}

/// Validates a server entry or asset name against path traversal and control-character injection.
///
/// # Errors
/// Returns [`ValidationError::UnsafeName`] when `name` is empty, longer than 128 bytes, or
/// contains characters outside ASCII alphanumeric, `-`, and `_`.
pub(crate) fn check_safe_name(name: &str) -> Result<(), ValidationError> {
    let ok = !name.is_empty()
        && name.len() <= 128
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if ok {
        Ok(())
    } else {
        Err(ValidationError::UnsafeName {
            name: name.to_owned(),
        })
    }
}

/// Validates an environment variable name (`[A-Za-z_][A-Za-z0-9_]*`).
///
/// # Errors
/// Returns [`ValidationError::EmptyEnvVarName`] or [`ValidationError::InvalidEnvVarName`].
pub(crate) fn check_env_var_name(var_name: &str) -> Result<(), ValidationError> {
    let mut chars = var_name.chars();
    let Some(first) = chars.next() else {
        return Err(ValidationError::EmptyEnvVarName);
    };
    let valid_first = first.is_ascii_alphabetic() || first == '_';
    let valid_rest = chars.all(|c| c.is_ascii_alphanumeric() || c == '_');
    if valid_first && valid_rest {
        Ok(())
    } else {
        Err(ValidationError::InvalidEnvVarName {
            name: var_name.to_owned(),
        })
    }
}

/// Validates an HTTP header name/value pair against CRLF and control-character injection.
///
/// # Errors
/// Returns [`ValidationError::InvalidHeaderName`] or [`ValidationError::InvalidHeaderValue`].
pub(crate) fn check_header(name: &str, value: &str) -> Result<(), ValidationError> {
    if name.is_empty()
        || name
            .chars()
            .any(|c| c.is_ascii_control() || c == ':' || c == ' ')
    {
        return Err(ValidationError::InvalidHeaderName {
            name: name.to_owned(),
        });
    }
    if value.chars().any(|c| c == '\r' || c == '\n' || c == '\0') {
        return Err(ValidationError::InvalidHeaderValue {
            name: name.to_owned(),
        });
    }
    Ok(())
}

/// Validates a remote MCP endpoint URL (`http`, `https`, `ws`, `wss`), rejecting embedded creds.
///
/// # Errors
/// Returns a [`ValidationError`] describing why `url` was rejected.
pub(crate) fn check_endpoint_url(url: &str) -> Result<(), ValidationError> {
    if url.is_empty()
        || url
            .chars()
            .any(|c| c.is_ascii_control() || c.is_whitespace())
    {
        return Err(ValidationError::InvalidEndpointUrl {
            url: url.to_owned(),
        });
    }
    let Some((scheme, rest)) = url.split_once("://") else {
        return Err(ValidationError::MissingUrlScheme {
            url: url.to_owned(),
        });
    };
    if !matches!(scheme, "https" | "http" | "wss" | "ws") {
        return Err(ValidationError::UnsupportedUrlScheme {
            scheme: scheme.to_owned(),
        });
    }
    let authority = rest.split('/').next().unwrap_or(rest);
    if authority.is_empty() {
        return Err(ValidationError::MissingUrlHost {
            url: url.to_owned(),
        });
    }
    if authority.contains('@') {
        return Err(ValidationError::EmbeddedUrlCredentials);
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
    if is_placeholder_value(trimmed) {
        return false;
    }
    if trimmed.len() >= 12 && TOKEN_PREFIXES.iter().any(|p| trimmed.starts_with(p)) {
        return true;
    }
    if has_auth_scheme_token(trimmed) {
        return true;
    }
    let lower = key.to_ascii_lowercase();
    let sensitive = SENSITIVE_KEYS.iter().any(|k| lower.contains(k)) || lower == "auth";
    sensitive && trimmed.len() >= 16 && !trimmed.starts_with('<')
}

fn is_placeholder_value(trimmed: &str) -> bool {
    trimmed.is_empty()
        || trimmed.starts_with('$')
        || (trimmed.starts_with('{') && trimmed.ends_with('}'))
        || trimmed.contains("${")
        || trimmed.eq_ignore_ascii_case("your_token_here")
        || trimmed.eq_ignore_ascii_case("changeme")
}

fn has_auth_scheme_token(trimmed: &str) -> bool {
    let rest = trimmed
        .strip_prefix("Bearer ")
        .or_else(|| trimmed.strip_prefix("bearer "))
        .or_else(|| trimmed.strip_prefix("Basic "))
        .or_else(|| trimmed.strip_prefix("basic "));
    rest.is_some_and(|raw| {
        let token = raw.trim();
        !token.is_empty() && !token.starts_with('$') && !token.starts_with('<')
    })
}

/// Returns redacted warning messages for any environment entry that appears to hold a plaintext
/// secret instead of a `${VAR}` placeholder.
#[must_use]
pub(crate) fn audit_env_secret_messages(env: &BTreeMap<String, String>) -> Vec<String> {
    env.iter()
        .filter(|(k, v)| looks_like_secret_value(k, v))
        .map(|(k, _)| {
            format!(
                "env `{k}` appears to contain a plaintext secret (<REDACTED>); use `SecretRef::env_var(\"{k}\")` instead"
            )
        })
        .collect()
}

/// Redacts common token prefixes, bearer/basic credentials, and sensitive quoted assignments.
#[must_use]
pub fn redact_secrets(text: &str) -> String {
    let lines_out: Vec<String> = text.lines().map(redact_line).collect();
    let mut joined = lines_out.join("\n");
    if text.ends_with('\n') {
        joined.push('\n');
    }
    joined
}

fn redact_line(line: &str) -> String {
    if let Some(redacted) = redact_sensitive_assignment(line) {
        return redacted;
    }
    redact_token_prefixes(line)
}

fn redact_sensitive_assignment(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    if !SENSITIVE_KEYS.iter().any(|k| lower.contains(k)) {
        return None;
    }
    for sep in [":", "="] {
        let Some((lhs, rhs)) = line.split_once(sep) else {
            continue;
        };
        let rhs_trim = rhs.trim();
        let inner = rhs_trim
            .trim_end_matches(',')
            .trim_matches('"')
            .trim_matches('\'');
        if looks_like_secret_value(lhs, inner) {
            let trailing = if rhs_trim.ends_with(',') { "," } else { "" };
            let quote = match rhs_trim.as_bytes().first() {
                Some(b'"') => "\"",
                Some(b'\'') => "'",
                _ => "",
            };
            return Some(format!("{lhs}{sep} {quote}<REDACTED>{quote}{trailing}"));
        }
    }
    None
}

fn redact_token_prefixes(line: &str) -> String {
    let mut out = line.to_owned();
    for prefix in TOKEN_PREFIXES {
        if *prefix == "pk_live_" || *prefix == "sk_live_" || *prefix == "ASIA" {
            continue;
        }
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
