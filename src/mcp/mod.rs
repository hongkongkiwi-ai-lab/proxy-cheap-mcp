//! Model Context Protocol server for the Proxy-Cheap API.

#[cfg(feature = "native")]
pub mod http;
pub mod protocol;
#[cfg(feature = "native")]
pub mod stdio;
pub mod tools;

pub use protocol::McpServer;
