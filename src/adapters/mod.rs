//! Layer 5: optional framework, router, OpenAPI, and terminal UI adapters.
//!
//! Every adapter is behind an opt-in Cargo feature so core library users compile zero async
//! runtime or UI dependencies.

#[cfg(feature = "openapi")]
pub mod openapi;
#[cfg(feature = "rmcp")]
pub mod rmcp;
#[cfg(feature = "rmcp-router")]
pub mod rmcp_router;
#[cfg(feature = "rmcp")]
pub(crate) mod rmcp_support;
#[cfg(feature = "rust-mcp-sdk")]
pub mod rust_mcp_sdk;
#[cfg(feature = "tui")]
pub mod tui;
