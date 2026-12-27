//! Pluggable async HTTP backend trait so `ProxyCheapClient` runs on both native
//! (`reqwest`) and `wasm32-unknown-unknown` (Cloudflare Workers `Fetch`).

use async_trait::async_trait;

use crate::error::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpMethod {
    Get,
    Post,
}

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

#[async_trait]
pub trait HttpBackend: Send + Sync {
    async fn send(
        &self,
        method: HttpMethod,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
    ) -> Result<HttpResponse>;
}
