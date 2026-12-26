//! Online web AI clients, workflow builders, cloud SDKs, local self-hosted HTTP/WS endpoints,
//! and remote MCP server setup guides.
//!
//! Covers 18 verified web/cloud/workflow platforms (plus a dedicated helper for Google
//! Antigravity's `~/.gemini/config/mcp_config.json` `serverUrl` format so desktop/IDE/CLI users
//! can wire remote servers directly).

use serde::Serialize;

use crate::core::client::Client;
use crate::core::protocol::ServerTarget;

use super::auth::{AuthKind, generate_auth_setup};

/// Whether a network MCP server runs locally (self-hosted) or on a remote host.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ServerLocation {
    /// Local self-hosted daemon (e.g. `http://127.0.0.1:8931/mcp` or `ws://127.0.0.1:8931/ws`).
    LocalSelfHosted,
    /// Remote cloud or private-network server (e.g. `https://mcp.example.com/mcp`).
    Remote,
}

/// Supported online web AI platforms, workflow builders, and SDKs for remote/self-hosted MCP.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum WebClient {
    /// Claude.ai web custom connectors (Settings -> Connectors).
    ClaudeWeb,
    /// ChatGPT remote MCP connectors (Developer Mode / Apps).
    ChatGptWeb,
    /// Open WebUI self-hosted web interface (Admin Panel -> Integrations / External Tools).
    OpenWebUi,
    /// LibreChat self-hosted web interface (`librechat.yaml`).
    LibreChat,
    /// TypingMind web UI (`typingmind-mcp` / remote MCP connectors).
    TypingMind,
    /// LobeChat web UI (Settings -> Connectors / MCP Marketplace).
    LobeChat,
    /// AnythingLLM Docker / web server (`storage/plugins/anythingllm_mcp_servers.json`).
    AnythingLlmWeb,
    /// Perplexity web custom connectors.
    Perplexity,
    /// Mistral Le Chat (Intelligence -> Connectors -> Custom MCP Connector).
    MistralLeChat,
    /// Grok web (`grok.com/connectors`).
    GrokWeb,
    /// Dust workspace (Spaces -> Tools -> Remote MCP).
    Dust,
    /// n8n workflow automation (MCP Client Tool node).
    N8n,
    /// Dify agentic workflow platform (External MCP Tools).
    Dify,
    /// Flowise Agentflows (Custom MCP node).
    Flowise,
    /// Langflow MCP client (`streamable-http` `/mcp`).
    Langflow,
    /// Zapier MCP custom connector dashboard (`mcp.zapier.com`).
    Zapier,
    /// Vercel AI SDK (`createMCPClient` / remote MCP TypeScript snippet).
    VercelAiSdk,
    /// Cloudflare Workers / Agents SDK remote MCP snippet.
    CloudflareAgents,
}

impl WebClient {
    /// Every supported online web, workflow, and cloud SDK client.
    pub const ALL: [Self; 18] = [
        Self::ClaudeWeb,
        Self::ChatGptWeb,
        Self::OpenWebUi,
        Self::LibreChat,
        Self::TypingMind,
        Self::LobeChat,
        Self::AnythingLlmWeb,
        Self::Perplexity,
        Self::MistralLeChat,
        Self::GrokWeb,
        Self::Dust,
        Self::N8n,
        Self::Dify,
        Self::Flowise,
        Self::Langflow,
        Self::Zapier,
        Self::VercelAiSdk,
        Self::CloudflareAgents,
    ];

    /// Display name.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::ClaudeWeb => "Claude.ai (Web Connectors)",
            Self::ChatGptWeb => "ChatGPT (Web MCP Connectors)",
            Self::OpenWebUi => "Open WebUI",
            Self::LibreChat => "LibreChat",
            Self::TypingMind => "TypingMind",
            Self::LobeChat => "LobeChat",
            Self::AnythingLlmWeb => "AnythingLLM (Docker / Web)",
            Self::Perplexity => "Perplexity (Web Connectors)",
            Self::MistralLeChat => "Mistral Le Chat",
            Self::GrokWeb => "Grok (Web Connectors)",
            Self::Dust => "Dust",
            Self::N8n => "n8n",
            Self::Dify => "Dify",
            Self::Flowise => "Flowise",
            Self::Langflow => "Langflow",
            Self::Zapier => "Zapier MCP",
            Self::VercelAiSdk => "Vercel AI SDK",
            Self::CloudflareAgents => "Cloudflare Agents SDK",
        }
    }

    /// Official documentation link.
    #[must_use]
    pub const fn docs(self) -> &'static str {
        match self {
            Self::ClaudeWeb => {
                "https://support.claude.com/en/articles/11175166-about-custom-integrations-using-remote-mcp"
            }
            Self::ChatGptWeb => "https://platform.openai.com/docs/mcp",
            Self::OpenWebUi => "https://docs.openwebui.com/features/mcp/",
            Self::LibreChat => "https://www.librechat.ai/docs/features/mcp",
            Self::TypingMind => "https://docs.typingmind.com/",
            Self::LobeChat => "https://lobehub.com/docs",
            Self::AnythingLlmWeb => "https://docs.anythingllm.com/mcp-compatibility/overview",
            Self::Perplexity => "https://docs.perplexity.ai/",
            Self::MistralLeChat => "https://docs.mistral.ai/",
            Self::GrokWeb => "https://docs.x.ai/",
            Self::Dust => "https://docs.dust.tt/",
            Self::N8n => "https://docs.n8n.io/",
            Self::Dify => "https://docs.dify.ai/",
            Self::Flowise => "https://docs.flowiseai.com/",
            Self::Langflow => "https://docs.langflow.org/",
            Self::Zapier => "https://mcp.zapier.com/",
            Self::VercelAiSdk => "https://sdk.vercel.ai/docs",
            Self::CloudflareAgents => "https://developers.cloudflare.com/agents/",
        }
    }

    /// Whether this platform is a cloud-hosted SaaS client that cannot reach `127.0.0.1`.
    #[must_use]
    pub const fn is_cloud_hosted(self) -> bool {
        matches!(
            self,
            Self::ClaudeWeb
                | Self::ChatGptWeb
                | Self::Perplexity
                | Self::MistralLeChat
                | Self::GrokWeb
                | Self::Dust
                | Self::Zapier
        )
    }
}

/// Complete setup instructions and config snippet for connecting a web AI client.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct WebClientSetup {
    /// Target web client.
    pub client: WebClient,
    /// Display name.
    pub title: &'static str,
    /// Whether the endpoint is local self-hosted or remote.
    pub location: ServerLocation,
    /// Validated `http://`, `https://`, `ws://`, or `wss://` endpoint URL without embedded credentials.
    pub endpoint_url: String,
    /// Copy-paste config snippet (YAML, JSON, TS, or URL).
    pub config_snippet: String,
    /// Ordered step-by-step instructions.
    pub steps: Vec<String>,
    /// Official docs link.
    pub docs_url: &'static str,
}

/// URL scheme used by [`local_self_hosted_http`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum HttpScheme {
    /// Plain `http://` (typically for loopback development).
    #[default]
    Http,
    /// Encrypted `https://`.
    Https,
}

/// Remote network transport protocol used by [`remote_server`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum RemoteTransport {
    /// Streamable HTTP / HTTPS MCP transport.
    #[default]
    StreamableHttp,
    /// WebSocket (`ws://` / `wss://`) MCP transport.
    WebSocket,
}

/// Builds a local self-hosted [`ServerTarget`] bound to `host:port` using `scheme`.
#[must_use]
pub fn local_self_hosted_http(
    host: &str,
    port: u16,
    path: &str,
    scheme: HttpScheme,
) -> ServerTarget {
    let scheme_str = match scheme {
        HttpScheme::Http => "http",
        HttpScheme::Https => "https",
    };
    let normalized = if path.starts_with('/') {
        path.to_owned()
    } else {
        format!("/{path}")
    };
    ServerTarget::streamable_http(format!("{scheme_str}://{host}:{port}{normalized}"))
}

/// Builds a remote HTTPS or WSS [`ServerTarget`] from a full endpoint URL.
#[must_use]
pub fn remote_server(url: impl Into<String>, transport: RemoteTransport) -> ServerTarget {
    match transport {
        RemoteTransport::StreamableHttp => ServerTarget::streamable_http(url),
        RemoteTransport::WebSocket => ServerTarget::websocket(url),
    }
}

/// Renders Google Antigravity's remote `serverUrl` snippet for `~/.gemini/config/mcp_config.json`.
#[must_use]
pub fn antigravity_remote_setup(name: &str, endpoint_url: &str, auth: &AuthKind) -> String {
    let auth_bundle = generate_auth_setup(endpoint_url, auth);
    let mut target = ServerTarget::streamable_http(endpoint_url);
    for (k, v) in auth_bundle.headers {
        target = target.with_header(k, v);
    }
    target.render_snippet(Client::Antigravity, name)
}

/// Generates ready-to-follow installation steps and config snippets for `client` using
/// `endpoint_url` and `auth`.
#[must_use]
pub fn generate_web_client_setup(
    client: WebClient,
    name: &str,
    endpoint_url: &str,
    auth: &AuthKind,
) -> WebClientSetup {
    let location = if is_loopback_url(endpoint_url) {
        ServerLocation::LocalSelfHosted
    } else {
        ServerLocation::Remote
    };
    let auth_bundle = generate_auth_setup(endpoint_url, auth);

    let (config_snippet, mut steps) = match client {
        WebClient::ClaudeWeb => (
            format!("Connector URL: {endpoint_url}\n"),
            vec![
                "Open claude.ai -> Settings -> Connectors -> Add custom connector.".to_owned(),
                format!("Enter name `{name}` and paste URL `{endpoint_url}`."),
            ],
        ),
        WebClient::ChatGptWeb => (
            format!("MCP Endpoint URL: {endpoint_url}\n"),
            vec![
                "Open ChatGPT -> Settings -> Connectors / Developer Mode -> New MCP Server."
                    .to_owned(),
                format!("Enter name `{name}` and paste URL `{endpoint_url}`."),
            ],
        ),
        WebClient::OpenWebUi => (
            format!(
                "{{\n  \"id\": \"{name}\",\n  \"type\": \"mcp\",\n  \"url\": \"{endpoint_url}\"\n}}\n"
            ),
            vec![
                "Open Open WebUI -> Admin Panel -> Settings -> Integrations (or External Tools)."
                    .to_owned(),
                format!("Click '+' -> MCP, set URL `{endpoint_url}` and Connection ID `{name}`."),
                "Click Verify Connection and save. (For stdio-only servers, wrap with `mcpo`.)"
                    .to_owned(),
            ],
        ),
        WebClient::LibreChat => {
            let mut yaml = format!(
                "mcpServers:\n  {name}:\n    type: {}\n    url: \"{endpoint_url}\"\n",
                if endpoint_url.ends_with("/sse") {
                    "sse"
                } else {
                    "streamable-http"
                }
            );
            if let AuthKind::OAuth2Pkce {
                authorization_url,
                token_url,
                client_id,
                redirect_uri,
                ..
            } = auth
            {
                yaml.push_str("    oauth:\n");
                yaml.push_str(&format!(
                    "      authorization_url: \"{authorization_url}\"\n"
                ));
                yaml.push_str(&format!("      token_url: \"{token_url}\"\n"));
                yaml.push_str(&format!("      client_id: \"{client_id}\"\n"));
                if let Some(uri) = redirect_uri {
                    yaml.push_str(&format!("      redirect_uri: \"{uri}\"\n"));
                }
            }
            (
                yaml,
                vec![
                    "Add the snippet below under `mcpServers:` in `librechat.yaml`.".to_owned(),
                    "Restart LibreChat so it reloads `librechat.yaml`.".to_owned(),
                ],
            )
        }
        WebClient::TypingMind => (
            format!(
                "{{\n  \"mcpServers\": {{\n    \"{name}\": {{\n      \"url\": \"{endpoint_url}\"\n    }}\n  }}\n}}\n"
            ),
            vec![
                "Open TypingMind -> Plugins -> Model Context Protocol -> Add Remote Server."
                    .to_owned(),
                format!("Paste `{endpoint_url}` (or use `typingmind-mcp` for local stdio servers)."),
            ],
        ),
        WebClient::LobeChat => (
            format!(
                "{{\n  \"identifier\": \"{name}\",\n  \"type\": \"streamable-http\",\n  \"url\": \"{endpoint_url}\"\n}}\n"
            ),
            vec![
                "Open LobeChat -> Settings -> Connectors / MCP -> Add Custom MCP Server."
                    .to_owned(),
                format!("Enter identifier `{name}` and endpoint `{endpoint_url}`."),
            ],
        ),
        WebClient::AnythingLlmWeb => (
            format!(
                "{{\n  \"mcpServers\": {{\n    \"{name}\": {{\n      \"type\": \"streamable\",\n      \"url\": \"{endpoint_url}\"\n    }}\n  }}\n}}\n"
            ),
            vec![
                "Edit `/app/server/storage/plugins/anythingllm_mcp_servers.json` (Docker) or use Agent Skills -> MCP UI."
                    .to_owned(),
                "Reload servers in the AnythingLLM MCP Management panel.".to_owned(),
            ],
        ),
        WebClient::Perplexity => (
            format!("Connector URL: {endpoint_url}\n"),
            vec![
                "Open Perplexity -> Settings -> Connectors -> Add Custom Connector.".to_owned(),
                format!("Register `{name}` with Streamable HTTP URL `{endpoint_url}`."),
            ],
        ),
        WebClient::MistralLeChat => (
            format!("Connector URL: {endpoint_url}\n"),
            vec![
                "Open Le Chat -> Intelligence -> Connectors -> Add Custom MCP Connector."
                    .to_owned(),
                format!("Enter `{name}`, Streamable HTTP URL `{endpoint_url}`, and configure auth."),
            ],
        ),
        WebClient::GrokWeb => (
            format!("Connector URL: {endpoint_url}\n"),
            vec![
                "Open https://grok.com/connectors -> Add Custom MCP Connector.".to_owned(),
                format!("Paste server URL `{endpoint_url}` and name `{name}`."),
            ],
        ),
        WebClient::Dust => (
            format!("Remote MCP URL: {endpoint_url}\n"),
            vec![
                "Open Dust Workspace -> Spaces -> Tools -> Add Remote MCP Server.".to_owned(),
                format!("Set name `{name}`, URL `{endpoint_url}`, and complete OAuth or header setup."),
            ],
        ),
        WebClient::N8n => (
            format!(
                "{{\n  \"endpoint\": \"{endpoint_url}\",\n  \"serverTransport\": \"httpStreamable\"\n}}\n"
            ),
            vec![
                "Add an `MCP Client Tool` node to your n8n workflow.".to_owned(),
                format!("Set Server Transport to `HTTP Streamable` and Endpoint to `{endpoint_url}`."),
            ],
        ),
        WebClient::Dify => (
            format!(
                "{{\n  \"server_identifier\": \"{name}\",\n  \"url\": \"{endpoint_url}\",\n  \"transport\": \"streamable_http\"\n}}\n"
            ),
            vec![
                "Open Dify -> Tools -> MCP -> Add MCP Server (HTTP).".to_owned(),
                format!("Enter URL `{endpoint_url}` and identifier `{name}`."),
            ],
        ),
        WebClient::Flowise => (
            format!(
                "{{\n  \"name\": \"{name}\",\n  \"transport\": \"streamable_http\",\n  \"url\": \"{endpoint_url}\"\n}}\n"
            ),
            vec![
                "Add a `Custom MCP` node inside your Flowise Agentflow.".to_owned(),
                format!("Set endpoint URL `{endpoint_url}` and paste auth headers from env vars."),
            ],
        ),
        WebClient::Langflow => (
            format!(
                "{{\n  \"mcpServers\": {{\n    \"{name}\": {{\n      \"url\": \"{endpoint_url}\"\n    }}\n  }}\n}}\n"
            ),
            vec![
                "Open Langflow -> Settings -> MCP Servers -> Add MCP Server.".to_owned(),
                format!("Choose Streamable HTTP, enter `{name}` and `{endpoint_url}`."),
            ],
        ),
        WebClient::Zapier => (
            format!("Remote MCP URL: {endpoint_url}\n"),
            vec![
                "Open https://mcp.zapier.com/ -> Add remote MCP server or connect via OAuth."
                    .to_owned(),
                format!("Supply `{endpoint_url}` using Streamable HTTP transport."),
            ],
        ),
        WebClient::VercelAiSdk => (
            format!(
                "import {{ experimental_createMCPClient as createMCPClient }} from 'ai';\n\nconst client = await createMCPClient({{\n  transport: {{ type: 'sse', url: '{endpoint_url}' }},\n}});\n"
            ),
            vec![
                "Install `ai` and configure the remote URL via `process.env.MCP_URL`.".to_owned(),
                "Pass `await client.tools()` into `generateText` or `streamText`.".to_owned(),
            ],
        ),
        WebClient::CloudflareAgents => (
            format!(
                "await this.mcp.connect('{endpoint_url}', {{ name: '{name}' }});\n"
            ),
            vec![
                "Inside a Cloudflare Agent class, register the remote MCP server via `this.mcp.connect(...)`.".to_owned(),
                "Store bearer tokens in Worker Secrets (`wrangler secret put`), never in `wrangler.toml`.".to_owned(),
            ],
        ),
    };

    if location == ServerLocation::LocalSelfHosted && client.is_cloud_hosted() {
        steps.push(
            "Note: cloud web clients cannot reach 127.0.0.1 directly; expose via an HTTPS reverse proxy or tunnel."
                .to_owned(),
        );
    }
    steps.extend(auth_bundle.steps);

    WebClientSetup {
        client,
        title: client.title(),
        location,
        endpoint_url: endpoint_url.to_owned(),
        config_snippet,
        steps,
        docs_url: client.docs(),
    }
}

fn is_loopback_url(url: &str) -> bool {
    url.contains("://127.0.0.1") || url.contains("://localhost") || url.contains("://[::1]")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_librechat_oauth_and_flags_loopback_for_cloud_web() {
        let oauth = AuthKind::OAuth2Pkce {
            issuer_url: "https://auth.example.com".to_owned(),
            authorization_url: "https://auth.example.com/authorize".to_owned(),
            token_url: "https://auth.example.com/token".to_owned(),
            client_id: "librechat".to_owned(),
            scopes: vec!["mcp".to_owned()],
            redirect_uri: Some("http://localhost:3080/api/mcp/demo/oauth/callback".to_owned()),
        };
        let libre = generate_web_client_setup(
            WebClient::LibreChat,
            "demo",
            "https://mcp.example.com/mcp",
            &oauth,
        );
        assert_eq!(libre.location, ServerLocation::Remote);
        assert!(libre.config_snippet.contains("oauth:"));
        assert!(libre.config_snippet.contains("client_id: \"librechat\""));

        let claude = generate_web_client_setup(
            WebClient::ClaudeWeb,
            "demo",
            "http://127.0.0.1:8931/mcp",
            &AuthKind::None,
        );
        assert_eq!(claude.location, ServerLocation::LocalSelfHosted);
        assert!(claude.steps.iter().any(|s| s.contains("127.0.0.1")));
    }

    #[test]
    fn covers_all_18_web_clients_and_antigravity_server_url() {
        assert_eq!(WebClient::ALL.len(), 18);
        for client in WebClient::ALL {
            let setup = generate_web_client_setup(
                client,
                "demo",
                "https://mcp.example.com/mcp",
                &AuthKind::None,
            );
            assert!(!setup.config_snippet.is_empty(), "{client:?}");
            assert!(!setup.steps.is_empty(), "{client:?}");
            assert!(setup.docs_url.starts_with("https://"), "{client:?}");
        }
        let agy = antigravity_remote_setup("demo", "https://mcp.example.com/mcp", &AuthKind::None);
        assert!(agy.contains("\"serverUrl\": \"https://mcp.example.com/mcp\""));

        let local_http = local_self_hosted_http("127.0.0.1", 8931, "mcp", HttpScheme::Http);
        let local_https = local_self_hosted_http("127.0.0.1", 8931, "/mcp", HttpScheme::Https);
        assert!(matches!(
            local_http,
            ServerTarget::StreamableHttp { ref url, .. } if url == "http://127.0.0.1:8931/mcp"
        ));
        assert!(matches!(
            local_https,
            ServerTarget::StreamableHttp { ref url, .. } if url == "https://127.0.0.1:8931/mcp"
        ));

        let ws = remote_server("wss://mcp.example.com/ws", RemoteTransport::WebSocket);
        let http = remote_server(
            "https://mcp.example.com/mcp",
            RemoteTransport::StreamableHttp,
        );
        assert!(matches!(ws, ServerTarget::WebSocket { .. }));
        assert!(matches!(http, ServerTarget::StreamableHttp { .. }));
    }
}
