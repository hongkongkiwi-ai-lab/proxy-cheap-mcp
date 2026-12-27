//! Pure-WASM Cloudflare Worker exposing the Proxy-Cheap MCP server over
//! stateless Streamable HTTP MCP (`POST /mcp`, `POST /`, `GET /health`).

use std::sync::Arc;

use async_trait::async_trait;
use proxy_cheap_mcp::api::ProxyCheapClient;
use proxy_cheap_mcp::error::{Error, Result as CoreResult};
use proxy_cheap_mcp::http_backend::{HttpBackend, HttpMethod, HttpResponse};
use proxy_cheap_mcp::mcp::McpServer;
use serde_json::{Value, json};
use worker::{Context, Env, Fetch, Headers, Method, Request, RequestInit, Response, event};

const SERVER_NAME: &str = "proxy-cheap-mcp";
const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Default)]
struct WorkerHttpClient;

#[async_trait]
impl HttpBackend for WorkerHttpClient {
    async fn send(
        &self,
        method: HttpMethod,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
    ) -> CoreResult<HttpResponse> {
        let url = url.to_string();
        let headers: Vec<(String, String)> = headers
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        let body = body.map(|b| b.to_vec());

        // Workers fetch uses !Send JS futures; run on the isolate's local
        // executor and bridge the result over a Send oneshot channel.
        let (sender, receiver) = futures::channel::oneshot::channel();
        wasm_bindgen_futures::spawn_local(async move {
            let result = request_inner(method, &url, &headers, body.as_deref()).await;
            let _ = sender.send(result);
        });
        receiver
            .await
            .map_err(|_| Error::Network("worker fetch task cancelled".to_string()))?
    }
}

async fn request_inner(
    method: HttpMethod,
    url: &str,
    headers: &[(String, String)],
    body: Option<&[u8]>,
) -> CoreResult<HttpResponse> {
    let request_headers = Headers::new();
    request_headers
        .set(
            "User-Agent",
            &format!(
                "{SERVER_NAME}/{SERVER_VERSION} (+https://github.com/hongkongkiwi/proxy-cheap-mcp)"
            ),
        )
        .map_err(|e| Error::Network(format!("setting User-Agent: {e}")))?;
    for (k, v) in headers {
        request_headers
            .set(k, v)
            .map_err(|e| Error::Network(format!("setting header {k}: {e}")))?;
    }

    let worker_method = match method {
        HttpMethod::Get => Method::Get,
        HttpMethod::Post => Method::Post,
    };

    let mut init = RequestInit::new();
    if !is_https(url) {
        return Err(Error::Network("HTTPS required".into()));
    }
    init.with_redirect(worker::RequestRedirect::Error)
        .with_method(worker_method)
        .with_headers(request_headers);
    if let Some(bytes) = body {
        let text = String::from_utf8(bytes.to_vec())
            .map_err(|e| Error::Network(format!("request body is not UTF-8: {e}")))?;
        init.with_body(Some(wasm_bindgen::JsValue::from_str(&text)));
    }

    let request = Request::new_with_init(url, &init)
        .map_err(|e| Error::Network(format!("building request to {url}: {e}")))?;
    let mut response = Fetch::Request(request)
        .send()
        .await
        .map_err(|e| Error::Network(format!("fetching {url}: {e}")))?;
    let status = response.status_code();
    let bytes = response
        .bytes()
        .await
        .map_err(|e| Error::Network(format!("reading body from {url}: {e}")))?;

    Ok(HttpResponse {
        status,
        body: bytes,
    })
}

fn env_var(env: &Env, key: &str) -> Option<String> {
    env.var(key)
        .ok()
        .map(|v| v.to_string())
        .or_else(|| env.secret(key).ok().map(|v| v.to_string()))
        .filter(|v| !v.trim().is_empty())
}

fn server_from_env(env: &Env) -> McpServer {
    let base_url = env_var(env, "PROXY_CHEAP_BASE_URL");
    let api_key = env_var(env, "PROXY_CHEAP_API_KEY");
    let api_secret = env_var(env, "PROXY_CHEAP_API_SECRET");
    let session_token = env_var(env, "PROXY_CHEAP_SESSION_TOKEN");
    let client = ProxyCheapClient::with_backend(
        base_url.as_deref(),
        api_key.as_deref(),
        api_secret.as_deref(),
        session_token.as_deref(),
        Arc::new(WorkerHttpClient),
    );
    McpServer::new(Arc::new(client))
}

fn cors(mut response: Response) -> worker::Result<Response> {
    let headers = response.headers_mut();
    headers.set("Access-Control-Allow-Origin", "*")?;
    headers.set(
        "Access-Control-Allow-Headers",
        "Content-Type, Authorization, X-API-Key, Mcp-Session-Id, MCP-Protocol-Version",
    )?;
    headers.set("Access-Control-Allow-Methods", "GET, POST, OPTIONS")?;
    headers.set(
        "Access-Control-Expose-Headers",
        "Mcp-Session-Id, MCP-Protocol-Version",
    )?;
    Ok(response)
}

fn json_response(value: &Value) -> worker::Result<Response> {
    cors(Response::from_json(value)?)
}

fn authorized(req: &Request, env: &Env) -> bool {
    let expected = ["MCP_API_KEY", "PROXY_CHEAP_MCP_API_KEY", "MCP_AUTH_TOKEN"]
        .iter()
        .find_map(|name| env_var(env, name));
    let Some(expected) = expected else {
        return false;
    };
    let bearer = req
        .headers()
        .get("Authorization")
        .ok()
        .flatten()
        .and_then(|value| {
            value.split_once(' ').and_then(|(scheme, key)| {
                scheme
                    .eq_ignore_ascii_case("Bearer")
                    .then(|| key.trim().to_owned())
            })
        });
    let api_key = req.headers().get("X-API-Key").ok().flatten();
    bearer.is_some_and(|v| constant_time_eq(v.as_bytes(), expected.as_bytes()))
        || api_key.is_some_and(|v| constant_time_eq(v.as_bytes(), expected.as_bytes()))
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (l, r) in left.iter().zip(right.iter()) {
        diff |= l ^ r;
    }
    diff == 0
}

#[event(fetch)]
async fn main(mut req: Request, env: Env, _ctx: Context) -> worker::Result<Response> {
    let path = req.path();
    if req.method() == Method::Options {
        return cors(Response::empty()?.with_status(204));
    }
    if path == "/health" {
        return json_response(&json!({
            "status": "ok",
            "service": SERVER_NAME,
            "version": SERVER_VERSION,
            "transport": "streamable-http",
            "runtime": "cloudflare-workers"
        }));
    }
    if path != "/mcp" && path != "/" && !path.starts_with("/mcp/") {
        return cors(Response::error("Not found", 404)?);
    }
    if req.method() != Method::Post {
        return cors(Response::error("Use POST for Streamable HTTP MCP", 405)?);
    }
    if !authorized(&req, &env) {
        return cors(Response::error("Unauthorized", 401)?);
    }

    let payload: Value = match req.json().await {
        Ok(value) => value,
        Err(error) => {
            return json_response(&json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": { "code": -32700, "message": format!("Parse error: {error}") }
            }))
            .map(|response| response.with_status(400));
        }
    };

    let server = server_from_env(&env);
    match server.handle(payload).await {
        Some(response) => json_response(&response),
        None => cors(Response::empty()?.with_status(202)),
    }
}

fn is_https(url: &str) -> bool {
    worker::Url::parse(url).is_ok_and(|u| u.scheme() == "https" && u.has_host())
}

#[test]
fn requires_https_regardless_of_case() {
    assert!(is_https("HTTPS://example.com/v1"));
    assert!(is_https("hTtPs://example.com/v1"));
    assert!(!is_https("http://example.com"));
    assert!(!is_https("https://"));
}
