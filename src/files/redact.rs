//! Leaf secret-detection and redaction helpers shared by [`crate::error`] and [`crate::security`]
//! without creating any circular module dependency.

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
