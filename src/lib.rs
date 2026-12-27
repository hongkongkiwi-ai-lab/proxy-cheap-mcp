//! CLI, MCP server, and agent skill for the Proxy-Cheap API.

pub mod api;
#[cfg(feature = "native")]
pub mod browser;
#[cfg(feature = "native")]
pub mod cli;
#[cfg(feature = "native")]
pub mod config;
pub mod error;
pub mod http_backend;
#[cfg(feature = "native")]
pub mod login;
pub mod mcp;
pub mod skill;
pub mod webhook;

pub use api::ProxyCheapClient;
#[cfg(feature = "native")]
pub use config::ClientConfig;
pub use error::{Error, Result};
