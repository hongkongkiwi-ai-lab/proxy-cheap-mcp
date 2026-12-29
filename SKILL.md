---
name: proxy-cheap
description: Order and manage Proxy-Cheap proxies (static residential, datacenter IPv4/IPv6, rotating residential, mobile) with the proxy-cheap CLI or its MCP server. Use when the user asks to buy proxies, compare proxy prices, inspect proxy status, rotate IPs, extend a proxy, add bandwidth, change whitelists/protocols/authentication, or verify Proxy-Cheap webhooks.
license: MIT
---

# Proxy-Cheap (`proxy-cheap`)

`proxy-cheap` is a Rust CLI, Model Context Protocol (MCP) server (stdio, Streamable HTTP, legacy HTTP+SSE), and Cloudflare Worker for the Proxy-Cheap API. Every REST endpoint in the official collection is implemented, plus webhook signature verification and a webhook receiver.

## Installation

```bash
cargo install --git https://github.com/hongkongkiwi/proxy-cheap-mcp --locked
```

Or build from source:

```bash
git clone https://github.com/hongkongkiwi/proxy-cheap-mcp
cd proxy-cheap-mcp
cargo build --release
# Binary name: proxy-cheap (./target/release/proxy-cheap)
```

## Configuration & Environment Variables

| Variable | Required | Default | Description |
| --- | --- | --- | --- |
| `PROXY_CHEAP_API_KEY` | Auth option 1 | unset | Proxy-Cheap API key (`X-Api-Key`). Pair with `PROXY_CHEAP_API_SECRET`. |
| `PROXY_CHEAP_API_SECRET` | Auth option 1 | unset | Proxy-Cheap API secret (`X-Api-Secret`). Pair with `PROXY_CHEAP_API_KEY`. |
| `PROXY_CHEAP_SESSION_TOKEN` | Auth option 2 | unset | Dashboard session JWT (`Authorization: Bearer`) captured via `proxy-cheap login`. |
| `PROXY_CHEAP_BASE_URL` | Optional | `https://api.proxy-cheap.com` | Override Proxy-Cheap API base URL. |
| `PROXY_CHEAP_WEBHOOK_SECRET` | Webhook cmds | unset | HMAC-SHA256 secret for `webhook verify` and `webhook listen`. |
| `PROXY_CHEAP_BROWSER` | Optional | auto-detect | Browser binary path for `proxy-cheap login`. |
| `MCP_API_KEY` | Worker only | unset | Bearer/API key required by Cloudflare Worker (`PROXY_CHEAP_MCP_API_KEY` and `MCP_AUTH_TOKEN` also accepted). |

Precedence: CLI flags, then environment variables, then `~/.config/proxy-cheap/config.toml`. Service listing, setup options, and price calculation are public and work without credentials; ordering and all account/proxy calls require credentials.

### Authentication Commands

```bash
# Browser login (opens Chrome/Edge, captures dashboard JWT, stores in ~/.config/proxy-cheap/config.toml)
proxy-cheap login
proxy-cheap login --environment staging
proxy-cheap login --force
proxy-cheap login --browser "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge"
proxy-cheap logout --browser-data

# Or store API key + secret in config.toml
proxy-cheap config init --api-key YOUR_KEY --api-secret YOUR_SECRET
proxy-cheap config show
```

## CLI Usage

Binary name: `proxy-cheap`. All commands print JSON (`--compact` for one-line JSON). Exit codes: `0` success, `1` local/argument error, `2` missing/invalid credentials/config, `4` API error, `5` network error, `6` webhook signature failure.

### Discover & Price Before Ordering

```bash
proxy-cheap services list
proxy-cheap services options static-residential-ipv4 --plan-id basic
proxy-cheap services options static-datacenter-ipv6

proxy-cheap services price static-residential-ipv4 --plan-id basic --country US --region "New York" --city "New York City" --period-months 1
proxy-cheap services price static-datacenter-ipv4 --plan-id basic --country US --quantity 1 --period-months 1
proxy-cheap services price rotating-residential --traffic 10
```

### Order & Inspect Orders

```bash
# Places a real order and spends account balance!
proxy-cheap services order static-datacenter-ipv4 --plan-id basic --country US --quantity 1 --period-months 1
proxy-cheap orders get <order-id>
proxy-cheap orders proxies <order-id>
```

### Manage Proxies, Account & Webhooks

```bash
proxy-cheap proxies list
proxy-cheap proxies get <proxy-id>
proxy-cheap proxies extend <proxy-id> --months 1
proxy-cheap proxies extend-price <proxy-id> --months 1
proxy-cheap proxies buy-bandwidth <proxy-id> --traffic 10
proxy-cheap proxies bandwidth-price <proxy-id> --traffic 10
proxy-cheap proxies whitelist <proxy-id> --ip 203.0.113.7
proxy-cheap proxies protocols <proxy-id>
proxy-cheap proxies set-protocol <proxy-id> SOCKS5
proxy-cheap proxies auth-types <proxy-id>
proxy-cheap proxies set-auth-type <proxy-id> ip-whitelist --ip 203.0.113.7
proxy-cheap proxies auto-extend enable <proxy-id>
proxy-cheap proxies auto-extend disable <proxy-id>
proxy-cheap proxies rotate-ip <proxy-id>

proxy-cheap account balance
proxy-cheap legacy configuration --network-type RESIDENTIAL_STATIC --country US
proxy-cheap legacy price --network-type RESIDENTIAL_STATIC --country US --quantity 1 --period-months 1

proxy-cheap webhook verify --event proxy.status_changed --event-id evt_123 --body '{"proxyId":1410379,"oldStatus":"ACTIVE","status":"CANCELED"}' --signature sha256=...
proxy-cheap webhook listen --bind 127.0.0.1:8099 --path /webhook --secret "$WEBHOOK_SECRET"
```

## MCP Server Usage

### Stdio (default)

```bash
proxy-cheap mcp serve
```

Example MCP client config:

```json
{
  "mcpServers": {
    "proxy-cheap": {
      "command": "proxy-cheap",
      "args": ["mcp", "serve"],
      "env": {
        "PROXY_CHEAP_API_KEY": "YOUR_KEY",
        "PROXY_CHEAP_API_SECRET": "YOUR_SECRET"
      }
    }
  }
}
```

### Streamable HTTP & Legacy HTTP+SSE

```bash
proxy-cheap mcp serve --transport http
proxy-cheap mcp serve --transport sse
proxy-cheap mcp serve --transport both --bind 127.0.0.1:8080
```

### Cloudflare Worker

`worker/` provides a pure-WASM Cloudflare Worker exposing all 25 Proxy-Cheap MCP tools, prompts, and the `proxy-cheap://skill` resource over stateless Streamable HTTP (`POST /mcp`, `POST /`, `GET /health`):

```bash
cd worker && ./build.sh
npx wrangler secret put PROXY_CHEAP_API_KEY
npx wrangler secret put PROXY_CHEAP_API_SECRET
npx wrangler secret put MCP_API_KEY
npx wrangler deploy
```

## Tools

All 25 MCP tools exposed by `src/mcp/tools.rs`:

- **Services & Pricing**: `list_services`, `get_service_options`, `price_order`
- **Orders**: `place_order`, `get_order`, `get_order_proxies`
- **Proxies**: `list_proxies`, `get_proxy`, `extend_proxy`, `get_period_extension_price`, `buy_proxy_bandwidth`, `get_bandwidth_price`, `update_proxy_whitelist`, `get_proxy_protocols`, `change_proxy_protocol`, `rotate_proxy_ip`, `get_proxy_auth_types`, `change_proxy_auth_type`, `enable_proxy_auto_extend`, `disable_proxy_auto_extend`
- **Account & Webhooks**: `get_account_balance`, `verify_webhook_signature`
- **Legacy Ordering**: `legacy_get_order_configuration`, `legacy_price_order`, `legacy_place_order`

## Rules for Agents

1. Call `list_services` and `get_service_options` before guessing parameters.
2. Always call `price_order` and show the matching price quote before asking for approval for any order, extension, or bandwidth purchase.
3. Confirm with the user before any tool that spends money: `place_order`, `extend_proxy`, `buy_proxy_bandwidth`, `legacy_place_order`, `enable_proxy_auto_extend`.
4. Do not rotate IPs, change protocols, or change authentication methods without explicit confirmation; these break live integrations.
5. Treat returned proxy credentials and stored session tokens as secrets. Never paste them into logs, commits, or third-party services.
6. Quote API errors verbatim. Validation errors name the failing field and code.
