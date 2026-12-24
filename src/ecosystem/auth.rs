//! Authorization setup generator for remote and self-hosted MCP servers.
//!
//! Generates non-secret configuration templates (`${ENV_VAR}` placeholders, never raw tokens),
//! RFC 9728 `/.well-known/oauth-protected-resource` metadata JSON for OAuth 2.1 PKCE flows
//! (Claude.ai Custom Connectors, ChatGPT, LibreChat), `.env.example` files, and human setup
//! instructions so users can sign in cleanly before installing an MCP server.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::json;

/// Authorization strategy required by a remote or self-hosted MCP endpoint.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AuthKind {
    /// No authentication (loopback/local-only or private trusted network).
    None,
    /// HTTP Bearer token referenced via environment variable (e.g. `MY_MCP_TOKEN`).
    BearerToken {
        /// Environment variable holding the bearer token.
        env_var: String,
    },
    /// Custom API-key HTTP header referenced via environment variable.
    ApiKey {
        /// Header name (e.g. `X-API-Key`).
        header_name: String,
        /// Environment variable holding the API key value.
        env_var: String,
    },
    /// HTTP Basic authentication using environment variable placeholders.
    BasicAuth {
        /// Environment variable holding the username.
        user_env_var: String,
        /// Environment variable holding the password.
        pass_env_var: String,
    },
    /// OAuth 2.1 Authorization Code + PKCE flow for user sign-in inside AI clients.
    OAuth2Pkce {
        /// OAuth issuer URL (e.g. `https://auth.example.com`).
        issuer_url: String,
        /// Authorization endpoint URL.
        authorization_url: String,
        /// Token exchange endpoint URL.
        token_url: String,
        /// Public client ID (never embed client secrets in client-side configs).
        client_id: String,
        /// Requested OAuth scopes.
        scopes: Vec<String>,
        /// Optional redirect/callback URI.
        redirect_uri: Option<String>,
    },
}

/// Generated authorization artifacts ready to write, print, or bundle into plugins.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct AuthSetupBundle {
    /// Header map using safe `${ENV_VAR}` placeholders (empty for `None` and `OAuth2Pkce`).
    pub headers: BTreeMap<String, String>,
    /// RFC 9728 `/.well-known/oauth-protected-resource` JSON document (for `OAuth2Pkce`).
    pub protected_resource_metadata_json: Option<String>,
    /// `.env.example` snippet listing required environment variables (with empty placeholders).
    pub env_example: String,
    /// Ordered human setup steps to enable authentication and user sign-in.
    pub steps: Vec<String>,
}

/// Generates a safe, secret-free [`AuthSetupBundle`] for `resource_url` and `auth`.
#[must_use]
pub fn generate_auth_setup(resource_url: &str, auth: &AuthKind) -> AuthSetupBundle {
    let mut headers = BTreeMap::new();
    let mut env_example = String::new();
    let mut steps = Vec::new();
    let mut protected_resource_metadata_json = None;

    match auth {
        AuthKind::None => {
            steps.push(
                "No authentication configured. Bind to 127.0.0.1 for local self-hosted servers."
                    .to_owned(),
            );
        }
        AuthKind::BearerToken { env_var } => {
            headers.insert("Authorization".to_owned(), format!("Bearer ${{{env_var}}}"));
            env_example.push_str(&format!("{env_var}=\n"));
            steps.push(format!(
                "Export `{env_var}` in your shell or secret manager (never commit the token)."
            ));
            steps.push(format!(
                "Verify `{resource_url}` accepts `Authorization: Bearer ${{{env_var}}}`."
            ));
        }
        AuthKind::ApiKey {
            header_name,
            env_var,
        } => {
            headers.insert(header_name.clone(), format!("${{{env_var}}}"));
            env_example.push_str(&format!("{env_var}=\n"));
            steps.push(format!(
                "Export `{env_var}` before starting the AI client so `{header_name}` resolves."
            ));
        }
        AuthKind::BasicAuth {
            user_env_var,
            pass_env_var,
        } => {
            env_example.push_str(&format!("{user_env_var}=\n{pass_env_var}=\n"));
            steps.push(format!(
                "Set `{user_env_var}` and `{pass_env_var}` and pass the base64-encoded Authorization header from your secret manager."
            ));
        }
        AuthKind::OAuth2Pkce {
            issuer_url,
            authorization_url,
            token_url,
            client_id,
            scopes,
            redirect_uri,
        } => {
            let meta = json!({
                "resource": resource_url,
                "authorization_servers": [issuer_url],
                "scopes_supported": scopes,
                "bearer_methods_supported": ["header"],
            });
            protected_resource_metadata_json = serde_json::to_string_pretty(&meta)
                .ok()
                .map(|s| format!("{s}\n"));
            env_example.push_str(&format!(
                "MCP_OAUTH_ISSUER={issuer_url}\nMCP_OAUTH_CLIENT_ID={client_id}\n"
            ));
            steps.push(
                "Serve the generated JSON at `/.well-known/oauth-protected-resource` on your MCP host."
                    .to_owned(),
            );
            steps.push(format!(
                "Configure your OAuth 2.1 provider with PKCE (S256): authorize=`{authorization_url}`, token=`{token_url}`, client_id=`{client_id}`."
            ));
            if let Some(uri) = redirect_uri {
                steps.push(format!("Allowlist redirect URI `{uri}` in your OAuth app."));
            } else {
                steps.push(
                    "Allowlist the AI client's OAuth callback URL (or enable Dynamic Client Registration)."
                        .to_owned(),
                );
            }
            steps.push(
                "When adding the connector in the AI client, complete the browser sign-in prompt to authorize access."
                    .to_owned(),
            );
        }
    }

    AuthSetupBundle {
        headers,
        protected_resource_metadata_json,
        env_example,
        steps,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_bearer_and_oauth_pkce_bundles_without_secrets() {
        let bearer = generate_auth_setup(
            "https://mcp.example.com/mcp",
            &AuthKind::BearerToken {
                env_var: "MY_MCP_TOKEN".to_owned(),
            },
        );
        assert_eq!(
            bearer.headers.get("Authorization").map(String::as_str),
            Some("Bearer ${MY_MCP_TOKEN}")
        );
        assert!(bearer.env_example.contains("MY_MCP_TOKEN="));

        let oauth = generate_auth_setup(
            "https://mcp.example.com/mcp",
            &AuthKind::OAuth2Pkce {
                issuer_url: "https://auth.example.com".to_owned(),
                authorization_url: "https://auth.example.com/authorize".to_owned(),
                token_url: "https://auth.example.com/token".to_owned(),
                client_id: "public-client".to_owned(),
                scopes: vec!["mcp:read".to_owned()],
                redirect_uri: Some("https://claude.ai/api/mcp/auth_callback".to_owned()),
            },
        );
        let meta = oauth.protected_resource_metadata_json.unwrap();
        assert!(meta.contains("authorization_servers"));
        assert!(meta.contains("https://auth.example.com"));
        assert!(oauth.steps.iter().any(|s| s.contains("PKCE")));
    }
}
