# Pure-WASM Cloudflare Worker (`proxy-cheap-mcp`)

This directory builds a pure `wasm32-unknown-unknown` Cloudflare Worker exposing all 25 Proxy-Cheap MCP tools, 2 prompts, and the `proxy-cheap://skill` resource over stateless Streamable HTTP MCP (`POST /mcp`, `POST /`, `GET /health`).

## Build and Deploy

Install Rust 1.91 or newer, the `wasm32-unknown-unknown` target and `cargo install worker-build --version 0.9.0 --locked`. MCP requests are denied until a key is configured.

```bash
cd worker
./build.sh
npx wrangler secret put PROXY_CHEAP_API_KEY
npx wrangler secret put PROXY_CHEAP_API_SECRET
npx wrangler secret put MCP_API_KEY
npx wrangler deploy
```

## Environment Variables / Secrets

| Name | Required | Purpose |
| --- | --- | --- |
| `PROXY_CHEAP_API_KEY` | For authenticated tools | Proxy-Cheap API key (`X-Api-Key`) |
| `PROXY_CHEAP_API_SECRET` | For authenticated tools | Proxy-Cheap API secret (`X-Api-Secret`) |
| `PROXY_CHEAP_SESSION_TOKEN` | Alternative | Dashboard session JWT (`Authorization: Bearer`) |
| `PROXY_CHEAP_BASE_URL` | No | Override Proxy-Cheap API base URL (default `https://api.proxy-cheap.com`) |
| `MCP_API_KEY` | Yes | Require `Authorization: Bearer <key>` or `X-API-Key: <key>` (`PROXY_CHEAP_MCP_API_KEY` and `MCP_AUTH_TOKEN` also accepted) |

Public discovery and pricing tools (`list_services`, `get_service_options`, `price_order`, `legacy_get_order_configuration`, `legacy_price_order`, `verify_webhook_signature`) require MCP authentication but no upstream credentials.
