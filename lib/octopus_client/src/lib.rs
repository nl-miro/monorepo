//! Blocking transport for Octopus v2. No retries or redirect following.

#[cfg(test)]
mod tests;

use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::DateTime;
use chrono::Utc;
use reqwest::Client;
use reqwest::Error as ReqwestError;
use reqwest::StatusCode;
use reqwest::Url;
use reqwest::header::AUTHORIZATION;
use reqwest::header::CONTENT_TYPE;
use reqwest::header::HeaderMap;
use reqwest::header::HeaderName;
use reqwest::header::HeaderValue;
use reqwest::header::RETRY_AFTER;
use reqwest::redirect::Policy;
use reqwest::retry::never as reqwest_retry_never;
use serde::{Deserialize, Serialize};
use serde_json::{from_slice, to_vec};
use std::collections::BTreeMap;
use std::fmt::Display;
use std::fmt::Formatter;
use std::fmt::Result as FmtResult;
use std::time::Duration;
use tokio::runtime::Handle;
use tokio::time::timeout as tokio_time_timeout;
use uuid::Uuid;

/// Default caller deadline; Octopus itself imposes no request deadline.
pub const TIMEOUT: Duration = Duration::from_secs(120);
/// The largest reply body accepted, matching Octopus's decoded body limit.
pub const MAX_BODY_BYTES: usize = 16 * 1024 * 1024;

const REQUEST_ID: HeaderName = HeaderName::from_static("x-octopus-request-id");
pub const MAX_ENVELOPE_BYTES: usize = 24 * 1024 * 1024;

/// The client could not be configured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    #[error("must be an HTTP(S) origin without credentials, path, query or fragment")]
    InvalidOrigin,
    #[error("must be a non-empty bearer token usable in an HTTP header")]
    InvalidToken,
    #[error("HTTP client could not be configured")]
    Client,
}

/// Why a reply was not a valid Octopus page reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ProtocolError {
    #[error("missing or invalid X-Octopus-Request-Id")]
    RequestId,
    #[error("invalid envelope (request {request_id})")]
    Envelope { request_id: Uuid },
}

/// A page request that produced no Octopus reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum FetchError {
    #[error("target must be an absolute HTTPS URL without credentials")]
    InvalidTarget,
    #[error("Octopus request failed")]
    Transport,
    #[error("Octopus request timed out")]
    Timeout,
    #[error("Octopus reply body could not be read (request {request_id})")]
    Body { request_id: Uuid },
    #[error("Octopus reply body exceeds the configured size limit (request {request_id})")]
    BodyTooLarge { request_id: Uuid },
    #[error("Octopus reply violates the protocol: {0}")]
    Protocol(#[from] ProtocolError),
    #[error(
        "Octopus service error {code} http_status={status} request={request_id} retry_after={retry_after:?}"
    )]
    Service {
        code: ServiceCode,
        status: u16,
        request_id: Uuid,
        retry_after: Option<RetryAfter>,
    },
}

/// Service failures, distinct from target HTTP statuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceCode {
    InvalidRequest,
    Unauthorized,
    RequestTooLarge,
    DomainNotConfigured,
    DomainBusy,
    ChallengeFailed,
    IdentitiesExhausted,
    ServiceUnavailable,
    ZephyrUnavailable,
    NoExitsAvailable,
    FetchFailed,
    ProxyFailed,
    TargetTimeout,
}
impl ServiceCode {
    pub fn status(self) -> u16 {
        match self {
            Self::InvalidRequest => 400,
            Self::Unauthorized => 401,
            Self::RequestTooLarge => 413,
            Self::DomainNotConfigured => 422,
            Self::DomainBusy => 429,
            Self::ChallengeFailed => 429,
            Self::IdentitiesExhausted => 429,
            Self::ServiceUnavailable => 503,
            Self::ZephyrUnavailable => 503,
            Self::NoExitsAvailable => 503,
            Self::FetchFailed => 502,
            Self::ProxyFailed => 502,
            Self::TargetTimeout => 504,
        }
    }
}
impl Display for ServiceCode {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        let name = match self {
            Self::InvalidRequest => "invalid_request",
            Self::Unauthorized => "unauthorized",
            Self::RequestTooLarge => "request_too_large",
            Self::DomainNotConfigured => "domain_not_configured",
            Self::DomainBusy => "domain_busy",
            Self::ChallengeFailed => "challenge_failed",
            Self::IdentitiesExhausted => "identities_exhausted",
            Self::ServiceUnavailable => "service_unavailable",
            Self::ZephyrUnavailable => "zephyr_unavailable",
            Self::NoExitsAvailable => "no_exits_available",
            Self::FetchFailed => "fetch_failed",
            Self::ProxyFailed => "proxy_failed",
            Self::TargetTimeout => "target_timeout",
        };
        formatter.write_str(name)
    }
}

#[derive(Serialize)]
struct Request<'a> {
    url: &'a str,
    method: &'a str,
    headers: &'a BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    body: Option<&'a str>,
}
#[derive(Deserialize)]
struct Envelope {
    request_id: String,
    target: Option<Target>,
    error: Option<ServiceError>,
}
#[derive(Deserialize)]
struct Target {
    status: u16,
    headers: Vec<[String; 2]>,
    body: String,
    body_encoding: String,
}
#[derive(Deserialize)]
struct ServiceError {
    code: ServiceCode,
    #[serde(rename = "message")]
    _message: String,
}

/// The earliest retry time a reply indicated in `Retry-After`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetryAfter {
    Seconds(u64),
    Date(DateTime<Utc>),
}

impl RetryAfter {
    /// Delay seconds or an HTTP date (IMF-fixdate); anything else is `None`.
    pub fn parse(value: &str) -> Option<Self> {
        let value = value.trim();
        if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) {
            return value.parse().ok().map(Self::Seconds);
        }
        let date = DateTime::parse_from_rfc2822(value).ok()?;

        Some(Self::Date(date.with_timezone(&Utc)))
    }
}

impl Display for RetryAfter {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        match self {
            Self::Seconds(seconds) => write!(formatter, "{seconds}s"),
            Self::Date(date) => write!(formatter, "{}", date.to_rfc3339()),
        }
    }
}

/// A validated target response. Service failures are returned as FetchError.
#[derive(Debug, Clone)]
pub struct PageReply {
    pub status: StatusCode,
    pub headers: HeaderMap,
    /// Raw bytes; not guaranteed to be UTF-8.
    pub body: Vec<u8>,
    pub request_id: Uuid,
    pub retry_after: Option<RetryAfter>,
}

impl PageReply {
    /// Whether the body is a document that passed Octopus classification.
    pub fn is_success(&self) -> bool {
        self.status.is_success()
    }
}

#[derive(Debug, Clone)]
pub struct OctopusClient {
    client: Client,
    page_url: Url,
    authorization: HeaderValue,
    runtime: Handle,
    timeout: Duration,
}

impl OctopusClient {
    pub fn new(origin: &str, token: &str, runtime: Handle) -> Result<Self, ConfigError> {
        Self::with_timeout(origin, token, runtime, TIMEOUT)
    }

    pub fn with_timeout(
        origin: &str,
        token: &str,
        runtime: Handle,
        timeout: Duration,
    ) -> Result<Self, ConfigError> {
        let page_url = page_url(origin)?;
        let authorization = authorization(token)?;
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .retry(reqwest_retry_never())
            .timeout(timeout)
            .build()
            .map_err(|_| ConfigError::Client)?;
        let octopus_client = Self {
            client,
            page_url,
            authorization,
            runtime,
            timeout,
        };

        Ok(octopus_client)
    }

    /// Call from a blocking worker, never an async task.
    pub fn fetch_page(&self, url: &str) -> Result<PageReply, FetchError> {
        self.execute(url, "GET", &BTreeMap::new(), None)
    }

    /// Octopus validates that the serialized GraphQL body contains only queries.
    pub fn fetch_graphql(
        &self,
        url: &str,
        headers: &BTreeMap<String, String>,
        body: &str,
    ) -> Result<PageReply, FetchError> {
        self.execute(url, "POST", headers, Some(body))
    }

    fn execute(
        &self,
        url: &str,
        method: &str,
        headers: &BTreeMap<String, String>,
        body: Option<&str>,
    ) -> Result<PageReply, FetchError> {
        let target = Url::parse(url).map_err(|_| FetchError::InvalidTarget)?;
        if target.scheme() != "https"
            || target.host_str().is_none()
            || !target.username().is_empty()
            || target.password().is_some()
        {
            return Err(FetchError::InvalidTarget);
        }
        let request = Request {
            url,
            method,
            headers,
            body,
        };
        let body = to_vec(&request).map_err(|_| FetchError::Transport)?;
        self.runtime.block_on(async {
            tokio_time_timeout(self.timeout, self.fetch(body))
                .await
                .map_err(|_| FetchError::Timeout)?
        })
    }

    async fn fetch(&self, body: Vec<u8>) -> Result<PageReply, FetchError> {
        let mut response = self
            .client
            .post(self.page_url.clone())
            .header(AUTHORIZATION, self.authorization.clone())
            .header(CONTENT_TYPE, "application/json")
            .body(body)
            .send()
            .await
            .map_err(|error| transport_error(&error, FetchError::Transport))?;
        let status = response.status();
        let request_id = single(response.headers(), &REQUEST_ID)
            .and_then(|value| Uuid::parse_str(value).ok())
            .ok_or(ProtocolError::RequestId)?;
        let invalid = || FetchError::Protocol(ProtocolError::Envelope { request_id });
        let retry_after = single(response.headers(), &RETRY_AFTER).and_then(RetryAfter::parse);
        let too_large = FetchError::BodyTooLarge { request_id };
        if response
            .content_length()
            .is_some_and(|size| size > MAX_ENVELOPE_BYTES as u64)
        {
            return Err(too_large);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| transport_error(&error, FetchError::Body { request_id }))?
        {
            if chunk.len() > MAX_ENVELOPE_BYTES - bytes.len() {
                return Err(too_large);
            }
            bytes.extend_from_slice(&chunk);
        }
        let envelope: Envelope = from_slice(&bytes).map_err(|_| invalid())?;
        if Uuid::parse_str(&envelope.request_id).ok() != Some(request_id) {
            return Err(invalid());
        }
        let target = match (envelope.target, envelope.error) {
            (Some(target), None) if status == StatusCode::OK => target,
            (None, Some(error)) if status.as_u16() == error.code.status() => {
                return Err(FetchError::Service {
                    code: error.code,
                    status: status.as_u16(),
                    request_id,
                    retry_after,
                });
            }
            _ => return Err(invalid()),
        };
        if target.body_encoding != "base64" {
            return Err(invalid());
        }
        if target.body.len() > MAX_BODY_BYTES.div_ceil(3) * 4 {
            return Err(too_large);
        }
        let body = STANDARD.decode(target.body).map_err(|_| invalid())?;
        if body.len() > MAX_BODY_BYTES {
            return Err(too_large);
        }
        let status = StatusCode::from_u16(target.status).map_err(|_| invalid())?;
        let mut headers = HeaderMap::new();
        for [name, value] in target.headers {
            let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| invalid())?;
            let value = HeaderValue::from_str(&value).map_err(|_| invalid())?;
            headers.append(name, value);
        }
        let retry_after = single(&headers, &RETRY_AFTER).and_then(RetryAfter::parse);
        Ok(PageReply {
            status,
            headers,
            body,
            request_id,
            retry_after,
        })
    }
}

/// reqwest's own deadline reports a timeout; anything else is `otherwise`.
fn transport_error(error: &ReqwestError, otherwise: FetchError) -> FetchError {
    if error.is_timeout() {
        return FetchError::Timeout;
    }

    otherwise
}

/// The value of a header that must appear exactly once.
fn single<'a>(headers: &'a HeaderMap, name: &HeaderName) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?;
    if values.next().is_some() {
        return None;
    }

    value.to_str().ok()
}

fn page_url(origin: &str) -> Result<Url, ConfigError> {
    let mut url = Url::parse(origin).map_err(|_| ConfigError::InvalidOrigin)?;
    let authority = origin
        .split_once("://")
        .map(|(_, rest)| rest.strip_suffix('/').unwrap_or(rest));
    if authority.is_none_or(|value| value.contains(['/', '\\', '@']))
        || origin.trim() != origin
        || origin.bytes().any(|byte| byte.is_ascii_control())
        || !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(ConfigError::InvalidOrigin);
    }
    url.set_path("/v1/fetch");

    Ok(url)
}

fn authorization(token: &str) -> Result<HeaderValue, ConfigError> {
    if token.trim().is_empty() || token.trim() != token {
        return Err(ConfigError::InvalidToken);
    }
    let mut authorization =
        HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| ConfigError::InvalidToken)?;
    authorization.set_sensitive(true);

    Ok(authorization)
}
