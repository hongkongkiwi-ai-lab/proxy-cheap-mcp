//! Proxy-Cheap REST API client.

pub mod types;

pub use types::*;

use std::sync::Arc;
#[cfg(feature = "native")]
use std::time::Duration;

#[cfg(feature = "native")]
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, HeaderValue, RETRY_AFTER};
#[cfg(feature = "native")]
use reqwest::{Client, Method, StatusCode};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

#[cfg(feature = "native")]
use crate::config::ClientConfig;
use crate::error::{Error, Result};
use crate::http_backend::{HttpBackend, HttpMethod};

pub const DEFAULT_API_BASE_URL: &str = "https://api.proxy-cheap.com";

/// The live API wraps `GET /proxies` in an object, while the documented and
/// order-scoped responses are bare arrays. Accept both.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum ProxyList {
    Array(Vec<Proxy>),
    Wrapped { proxies: Vec<Proxy> },
}

impl ProxyList {
    fn into_vec(self) -> Vec<Proxy> {
        match self {
            Self::Array(proxies) | Self::Wrapped { proxies } => proxies,
        }
    }
}

/// Whether a request is safe to replay when the API reports a transient error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Retry {
    /// Read-only or idempotent: retry 429, 5xx, and network errors.
    Safe,
    /// May spend money or change state without idempotence: never retry.
    Never,
}

#[derive(Debug, Clone)]
enum Credentials {
    ApiKey { key: String, secret: String },
    Bearer(String),
}

#[derive(Clone)]
enum Transport {
    #[cfg(feature = "native")]
    Reqwest(Client),
    Custom(Arc<dyn HttpBackend>),
}

impl std::fmt::Debug for Transport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            #[cfg(feature = "native")]
            Self::Reqwest(_) => f.write_str("Transport::Reqwest"),
            Self::Custom(_) => f.write_str("Transport::Custom"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ProxyCheapClient {
    transport: Transport,
    base_url: String,
    credentials: Option<Credentials>,
    #[cfg(feature = "native")]
    max_retries: u32,
}

impl ProxyCheapClient {
    #[cfg(feature = "native")]
    pub fn new(config: &ClientConfig) -> Result<Self> {
        let credentials = resolve_credentials(
            config.api_key.as_deref(),
            config.api_secret.as_deref(),
            config.session_token.as_deref(),
        );

        let http = Client::builder()
            .timeout(Duration::from_secs(config.timeout_secs))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(format!(
                "proxy-cheap-mcp/{} (+https://github.com/hongkongkiwi/proxy-cheap-mcp)",
                env!("CARGO_PKG_VERSION")
            ))
            .build()?;

        Ok(Self {
            transport: Transport::Reqwest(http),
            base_url: config.base_url.clone(),
            credentials,
            max_retries: config.max_retries,
        })
    }

    /// Construct a client backed by a custom [`HttpBackend`] (for example a
    /// Cloudflare Worker `Fetch` adapter).
    pub fn with_backend(
        base_url: Option<&str>,
        api_key: Option<&str>,
        api_secret: Option<&str>,
        session_token: Option<&str>,
        backend: Arc<dyn HttpBackend>,
    ) -> Self {
        let base_url = base_url
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_API_BASE_URL)
            .trim_end_matches('/')
            .to_string();
        let credentials = resolve_credentials(api_key, api_secret, session_token);
        Self {
            transport: Transport::Custom(backend),
            base_url,
            credentials,
            #[cfg(feature = "native")]
            max_retries: 0,
        }
    }

    pub fn has_credentials(&self) -> bool {
        self.credentials.is_some()
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    // -- Services and setup -------------------------------------------------

    /// List orderable services and their plans. Public endpoint.
    pub async fn list_services(&self) -> Result<ServicesResponse> {
        self.get_json("/v2/order", false).await
    }

    /// Fetch the order options for a service. Public endpoint.
    pub async fn service_options(
        &self,
        service_id: &str,
        plan_id: Option<&str>,
    ) -> Result<ServiceOptions> {
        let path = format!("/v2/order/{}", encode_segment(service_id));
        let body = match plan_id {
            Some(plan_id) if !plan_id.is_empty() => serde_json::json!({ "planId": plan_id }),
            _ => serde_json::json!({}),
        };
        self.post_json(&path, &body, false, Retry::Safe).await
    }

    /// Price an order configuration. Public endpoint.
    pub async fn price(&self, service_id: &str, request: &PriceRequest) -> Result<PriceResponse> {
        let path = format!("/v2/order/{}/price", encode_segment(service_id));
        self.post_json(&path, request, false, Retry::Safe).await
    }

    /// Place an order. Spends account balance.
    pub async fn place_order(
        &self,
        service_id: &str,
        request: &OrderRequest,
    ) -> Result<OrderResponse> {
        let path = format!("/v2/order/{}/execute", encode_segment(service_id));
        self.post_json(&path, request, true, Retry::Never).await
    }

    // -- Orders -------------------------------------------------------------

    pub async fn get_order(&self, order_id: &str) -> Result<OrderResponse> {
        let path = format!("/orders/{}", encode_segment(order_id));
        self.get_json(&path, true).await
    }

    pub async fn order_proxies(&self, order_id: &str) -> Result<Vec<Proxy>> {
        let path = format!("/orders/{}/proxies", encode_segment(order_id));
        let list: ProxyList = self.get_json(&path, true).await?;
        Ok(list.into_vec())
    }

    // -- Proxies ------------------------------------------------------------

    pub async fn list_proxies(&self) -> Result<Vec<Proxy>> {
        let list: ProxyList = self.get_json("/proxies", true).await?;
        Ok(list.into_vec())
    }

    pub async fn get_proxy(&self, proxy_id: &str) -> Result<Proxy> {
        let path = format!("/proxies/{}", encode_segment(proxy_id));
        self.get_json(&path, true).await
    }

    pub async fn extend_proxy(
        &self,
        proxy_id: &str,
        request: &ExtendPeriodRequest,
    ) -> Result<Proxy> {
        let path = format!("/proxies/{}/extend-period", encode_segment(proxy_id));
        self.post_json(&path, request, true, Retry::Never).await
    }

    pub async fn period_extension_price(&self, proxy_id: &str, months: u32) -> Result<PriceQuote> {
        let path = format!(
            "/proxies/{}/period-extension-price",
            encode_segment(proxy_id)
        );
        self.post_json(
            &path,
            &serde_json::json!({ "periodInMonths": months }),
            true,
            Retry::Safe,
        )
        .await
    }

    pub async fn buy_bandwidth(&self, proxy_id: &str, bandwidth_gb: u32) -> Result<Proxy> {
        let path = format!("/proxies/{}/buy-bandwidth", encode_segment(proxy_id));
        self.post_json(
            &path,
            &BandwidthRequest {
                bandwidth: bandwidth_gb,
            },
            true,
            Retry::Never,
        )
        .await
    }

    pub async fn bandwidth_price(&self, proxy_id: &str, bandwidth_gb: u32) -> Result<PriceQuote> {
        let path = format!("/proxies/{}/bandwidth-price", encode_segment(proxy_id));
        self.post_json(
            &path,
            &BandwidthRequest {
                bandwidth: bandwidth_gb,
            },
            true,
            Retry::Safe,
        )
        .await
    }

    pub async fn update_whitelist(&self, proxy_id: &str, ips: &[String]) -> Result<Proxy> {
        let path = format!("/proxies/{}/whitelist-ip", encode_segment(proxy_id));
        let request = WhitelistRequest { ips: ips.to_vec() };
        self.post_json(&path, &request, true, Retry::Safe).await
    }

    pub async fn protocol_options(&self, proxy_id: &str) -> Result<ProtocolOptions> {
        let path = format!("/proxies/{}/change-protocol", encode_segment(proxy_id));
        self.get_json(&path, true).await
    }

    pub async fn change_protocol(&self, proxy_id: &str, protocol: Protocol) -> Result<()> {
        let path = format!("/proxies/{}/change-protocol", encode_segment(proxy_id));
        let request = ChangeProtocolRequest { new_type: protocol };
        self.post_empty(&path, &request, true, Retry::Safe).await
    }

    /// Assigns a new public IP. Static mobile proxies only.
    pub async fn rotate_ip(&self, proxy_id: &str) -> Result<()> {
        let path = format!("/proxies/{}/rotate-ip", encode_segment(proxy_id));
        self.post_empty(&path, &serde_json::json!({}), true, Retry::Never)
            .await
    }

    pub async fn auth_type_options(&self, proxy_id: &str) -> Result<AuthTypeOptions> {
        let path = format!(
            "/proxies/{}/change-authentication-type",
            encode_segment(proxy_id)
        );
        self.get_json(&path, true).await
    }

    pub async fn change_auth_type(
        &self,
        proxy_id: &str,
        auth_type: AuthType,
        ips: Vec<String>,
    ) -> Result<()> {
        let path = format!(
            "/proxies/{}/change-authentication-type",
            encode_segment(proxy_id)
        );
        let request = ChangeAuthTypeRequest {
            new_auth_type: auth_type,
            ips,
        };
        self.post_empty(&path, &request, true, Retry::Safe).await
    }

    pub async fn set_auto_extend(&self, proxy_id: &str, enabled: bool) -> Result<()> {
        let action = if enabled { "enable" } else { "disable" };
        let path = format!(
            "/proxies/{}/auto-extend/{}",
            encode_segment(proxy_id),
            action
        );
        self.post_empty(&path, &serde_json::json!({}), true, Retry::Safe)
            .await
    }

    // -- Account ------------------------------------------------------------

    pub async fn balance(&self) -> Result<Balance> {
        self.get_json("/account/balance", true).await
    }

    // -- Deprecated v1 ordering API ----------------------------------------

    pub async fn legacy_configuration(
        &self,
        request: &LegacyOrderRequest,
    ) -> Result<LegacyConfigurationResponse> {
        self.post_json("/order/configuration", request, false, Retry::Safe)
            .await
    }

    pub async fn legacy_price(&self, request: &LegacyOrderRequest) -> Result<PriceQuote> {
        self.post_json("/order/price", request, false, Retry::Safe)
            .await
    }

    pub async fn legacy_execute(&self, request: &LegacyOrderRequest) -> Result<OrderResponse> {
        self.post_json("/order/execute", request, true, Retry::Never)
            .await
    }

    // -- Transport ----------------------------------------------------------

    async fn get_json<T: DeserializeOwned>(&self, path: &str, auth_required: bool) -> Result<T> {
        let (status, body) = self
            .send(HttpMethod::Get, path, None, auth_required, Retry::Safe)
            .await?;
        parse_json(status, &body)
    }

    async fn post_json<T: DeserializeOwned>(
        &self,
        path: &str,
        body: &(impl Serialize + ?Sized),
        auth_required: bool,
        retry: Retry,
    ) -> Result<T> {
        let body = serde_json::to_vec(body)?;
        let (status, bytes) = self
            .send(HttpMethod::Post, path, Some(body), auth_required, retry)
            .await?;
        parse_json(status, &bytes)
    }

    async fn post_empty(
        &self,
        path: &str,
        body: &(impl Serialize + ?Sized),
        auth_required: bool,
        retry: Retry,
    ) -> Result<()> {
        let body = serde_json::to_vec(body)?;
        let (status, bytes) = self
            .send(HttpMethod::Post, path, Some(body), auth_required, retry)
            .await?;
        if !bytes.is_empty() {
            match serde_json::from_slice::<serde_json::Value>(&bytes) {
                Ok(value) if value.get("errors").is_some_and(|errors| !errors.is_null()) => {
                    return Err(Error::from_json(status, value));
                }
                Ok(_) => {}
                Err(_) => return Err(Error::from_response(status, &bytes)),
            }
        }
        Ok(())
    }

    async fn send(
        &self,
        method: HttpMethod,
        path: &str,
        body: Option<Vec<u8>>,
        auth_required: bool,
        retry: Retry,
    ) -> Result<(u16, Vec<u8>)> {
        if auth_required && self.credentials.is_none() {
            return Err(Error::MissingCredentials);
        }

        let url = format!("{}{}", self.base_url, path);

        match &self.transport {
            #[cfg(feature = "native")]
            Transport::Reqwest(http) => {
                let reqwest_method = match method {
                    HttpMethod::Get => Method::GET,
                    HttpMethod::Post => Method::POST,
                };
                let retryable = retry == Retry::Safe;
                let mut attempt = 0u32;

                loop {
                    let mut request = http
                        .request(reqwest_method.clone(), &url)
                        .header(ACCEPT, HeaderValue::from_static("application/json"));

                    if let Some(credentials) = &self.credentials {
                        request = match credentials {
                            Credentials::ApiKey { key, secret } => request
                                .header("X-Api-Key", key)
                                .header("X-Api-Secret", secret),
                            Credentials::Bearer(token) => {
                                request.header(AUTHORIZATION, format!("Bearer {token}"))
                            }
                        };
                    }
                    if let Some(body) = &body {
                        request = request
                            .header(CONTENT_TYPE, HeaderValue::from_static("application/json"))
                            .body(body.clone());
                    }

                    // A POST that may have spent money must never be replayed, not even
                    // on 429: only read-only and idempotent operations are retried.
                    let retryable_status = |status: StatusCode| {
                        retryable
                            && (status == StatusCode::TOO_MANY_REQUESTS
                                || status.is_server_error())
                    };

                    match request.send().await {
                        Ok(response) if response.status().is_success() => {
                            let status = response.status().as_u16();
                            let bytes = response.bytes().await?;
                            return Ok((status, bytes.to_vec()));
                        }
                        Ok(response) => {
                            let status = response.status();
                            let retry_after = response
                                .headers()
                                .get(RETRY_AFTER)
                                .and_then(|value| value.to_str().ok())
                                .and_then(|value| value.trim().parse::<u64>().ok())
                                .map(Duration::from_secs);
                            let bytes = response.bytes().await?;
                            if retryable_status(status) && attempt < self.max_retries {
                                attempt += 1;
                                tokio::time::sleep(retry_after.unwrap_or_else(|| backoff(attempt)))
                                    .await;
                                continue;
                            }
                            return Err(Error::from_response(status.as_u16(), &bytes));
                        }
                        Err(error)
                            if (error.is_timeout() || error.is_connect())
                                && retryable
                                && attempt < self.max_retries =>
                        {
                            attempt += 1;
                            tokio::time::sleep(backoff(attempt)).await;
                            continue;
                        }
                        Err(error) => return Err(Error::Network(error)),
                    }
                }
            }
            Transport::Custom(backend) => {
                let _ = retry;
                let mut headers: Vec<(&str, String)> =
                    vec![("Accept", "application/json".to_string())];
                if let Some(credentials) = &self.credentials {
                    match credentials {
                        Credentials::ApiKey { key, secret } => {
                            headers.push(("X-Api-Key", key.clone()));
                            headers.push(("X-Api-Secret", secret.clone()));
                        }
                        Credentials::Bearer(token) => {
                            headers.push(("Authorization", format!("Bearer {token}")));
                        }
                    }
                }
                if body.is_some() {
                    headers.push(("Content-Type", "application/json".to_string()));
                }
                let header_refs: Vec<(&str, &str)> =
                    headers.iter().map(|(k, v)| (*k, v.as_str())).collect();
                let response = backend
                    .send(method, &url, &header_refs, body.as_deref())
                    .await?;
                if (200..300).contains(&response.status) {
                    Ok((response.status, response.body))
                } else {
                    Err(Error::from_response(response.status, &response.body))
                }
            }
        }
    }
}

fn resolve_credentials(
    api_key: Option<&str>,
    api_secret: Option<&str>,
    session_token: Option<&str>,
) -> Option<Credentials> {
    match (api_key, api_secret) {
        (Some(key), Some(secret)) if !key.trim().is_empty() && !secret.trim().is_empty() => {
            Some(Credentials::ApiKey {
                key: key.to_string(),
                secret: secret.to_string(),
            })
        }
        _ => session_token
            .filter(|token| !token.trim().is_empty())
            .map(|token| Credentials::Bearer(token.to_string())),
    }
}

fn parse_json<T: DeserializeOwned>(status: u16, body: &[u8]) -> Result<T> {
    if body.is_empty() {
        return Err(Error::Api {
            status,
            message: "the API returned an empty body".to_string(),
            body: None,
        });
    }
    let value: serde_json::Value = serde_json::from_slice(body).map_err(|error| Error::Api {
        status,
        message: format!("could not parse the API response as JSON: {error}"),
        body: serde_json::from_slice(body).ok(),
    })?;
    // Some endpoints report rejected input with HTTP 200 and an `errors` object
    // (for example an invalid coupon code on the price endpoint).
    if value.get("errors").is_some_and(|errors| !errors.is_null()) {
        return Err(Error::from_json(status, value));
    }
    serde_json::from_value(value).map_err(|error| Error::Api {
        status,
        message: format!("could not parse the API response: {error}"),
        body: serde_json::from_slice(body).ok(),
    })
}

#[cfg(feature = "native")]
fn backoff(attempt: u32) -> Duration {
    Duration::from_millis(250u64.saturating_mul(2u64.saturating_pow(attempt.min(6))))
}

fn encode_segment(segment: &str) -> String {
    let mut encoded = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char);
            }
            other => {
                use std::fmt::Write as _;
                let _ = write!(encoded, "%{other:02X}");
            }
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_path_segments() {
        assert_eq!(
            encode_segment("static-residential-ipv4"),
            "static-residential-ipv4"
        );
        assert_eq!(encode_segment("a/b c"), "a%2Fb%20c");
    }

    #[test]
    fn backoff_grows() {
        assert!(backoff(1) < backoff(3));
    }
}
