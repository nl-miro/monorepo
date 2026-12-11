//! Page fetching through Octopus, which owns proxies, pacing and retries.

use octopus_client::FetchError as OctopusFetchError;
use octopus_client::OctopusClient;
use octopus_client::PageReply;
use octopus_client::ServiceCode;
use retailer_sauce::initial_fill::{HttpError, TokenDiscoveryEvent};
use shared::retailer::RetailerCode;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::env::var;
use std::io::Error as StdIoError;
use std::io::ErrorKind;
use std::time::{Duration, Instant};
use tokio::runtime::Handle;
use tracing::error as tracing_error;
use tracing::info;
use url::Url;
use uuid::Uuid;

use super::http::FetchError;
use super::http::safe_url;

/// Fetches pages through Octopus and accepts only successful documents.
#[derive(Debug, Clone)]
pub struct OctopusHttp {
    client: OctopusClient,
}

impl OctopusHttp {
    /// Requires `OCTOPUS_URL` and `OCTOPUS_TOKEN`.
    pub fn from_env(runtime: Handle) -> Result<Self, StdIoError> {
        let required = |name: &str| {
            var(name).map_err(|_| {
                let error = StdIoError::new(ErrorKind::InvalidInput, format!("{name} is required"));

                error
            })
        };
        let origin = required("OCTOPUS_URL")?;
        let token = required("OCTOPUS_TOKEN")?;

        Self::new(&origin, &token, runtime)
    }

    pub fn new(origin: &str, token: &str, runtime: Handle) -> Result<Self, StdIoError> {
        let client = OctopusClient::with_timeout(origin, token, runtime, Duration::from_secs(360))
            .map_err(|error| {
                let error = StdIoError::new(ErrorKind::InvalidInput, format!("Octopus: {error}"));

                error
            })?;
        let octopus_http = Self { client };

        Ok(octopus_http)
    }

    pub fn get_page(&self, url: &str) -> Result<String, FetchError> {
        self.get_document(url, None, &Cell::new(false), &Cell::new(None))
    }

    pub fn post_graphql(
        &self,
        url: &str,
        body: &str,
        token: Option<&str>,
    ) -> Result<String, FetchError> {
        let mut headers = BTreeMap::new();
        headers.insert("content-type".into(), "application/json".into());
        if let Some(token) = token {
            headers.insert("x-shopify-storefront-access-token".into(), token.into());
        }

        self.get_document(
            url,
            Some((&headers, body)),
            &Cell::new(false),
            &Cell::new(None),
        )
    }

    pub fn flow(&self, url: &str) -> OctopusFlow<'_> {
        let flow = OctopusFlow {
            http: self,
            origin: Url::parse(url).ok(),
            fatal: Cell::new(false),
            request_id: Cell::new(None),
            retailer: None,
        };

        flow
    }

    fn get_document(
        &self,
        url: &str,
        post: Option<(&BTreeMap<String, String>, &str)>,
        fatal: &Cell<bool>,
        request_id: &Cell<Option<Uuid>>,
    ) -> Result<String, FetchError> {
        fatal.set(false);
        request_id.set(None);
        let endpoint = safe_url(url);
        let started = Instant::now();
        let fetched = match post {
            Some((headers, body)) => self.client.fetch_graphql(url, headers, body),
            None => self.client.fetch_page(url),
        };
        let reply = fetched.map_err(|error| {
            fatal.set(matches!(
                error,
                OctopusFetchError::Protocol(_)
                    | OctopusFetchError::InvalidTarget
                    | OctopusFetchError::Service {
                        code: ServiceCode::InvalidRequest
                            | ServiceCode::Unauthorized
                            | ServiceCode::RequestTooLarge
                            | ServiceCode::DomainNotConfigured
                            | ServiceCode::DomainBusy
                            | ServiceCode::ChallengeFailed
                            | ServiceCode::IdentitiesExhausted
                            | ServiceCode::ServiceUnavailable
                            | ServiceCode::ZephyrUnavailable
                            | ServiceCode::NoExitsAvailable,
                        ..
                    }
            ));
            let message = format!("Octopus request failed endpoint={endpoint}: {error}");
            tracing_error!(endpoint, error = %error, "Octopus request failed");

            FetchError { message }
        })?;
        request_id.set(Some(reply.request_id));
        let elapsed_ms = started.elapsed().as_millis();
        if !reply.is_success() {
            fatal.set(reply.status.as_u16() == 429);
            let message = failure_message(&endpoint, &reply, elapsed_ms);
            tracing_error!(
                endpoint,
                octopus_request_id = %reply.request_id,
                target_status = reply.status.as_u16(),
                elapsed_ms,
                "Octopus page fetch failed"
            );

            return Err(FetchError { message });
        }
        info!(
            endpoint,
            octopus_request_id = %reply.request_id,
            target_status = reply.status.as_u16(),
            elapsed_ms,
            "Octopus page fetched"
        );
        let body = String::from_utf8_lossy(&reply.body).into_owned();

        Ok(body)
    }
}

/// State owned by one acquisition, never shared between commands.
pub struct OctopusFlow<'a> {
    http: &'a OctopusHttp,
    origin: Option<Url>,
    fatal: Cell<bool>,
    request_id: Cell<Option<Uuid>>,
    retailer: Option<RetailerCode>,
}

impl OctopusFlow<'_> {
    pub fn with_retailer(mut self, retailer: RetailerCode) -> Self {
        self.retailer = Some(retailer);

        self
    }

    pub fn asset_priority(&self, url: &str) -> u8 {
        let Some(retailer) = self.retailer else {
            return 1;
        };
        let Ok(url) = Url::parse(url) else {
            return 1;
        };
        let code = retailer.as_str();
        let path = url.path();
        let file = path.rsplit('/').next().unwrap_or("");
        let anker_app = code.starts_with("anker")
            && path.starts_with("/_next/static/chunks/pages/_app-")
            && file.ends_with(".js");
        let nas_countdown = matches!(code.as_str(), "ugreennasau" | "ugreennasuk")
            && file.contains("countdown")
            && file.ends_with(".js");

        if anker_app || nas_countdown { 0 } else { 1 }
    }

    pub fn discovery_event(&self, event: TokenDiscoveryEvent<'_>) {
        let retailer = self.retailer.map(|code| code.as_str());
        let storefront_host = self.origin.as_ref().and_then(Url::host_str);
        match event {
            TokenDiscoveryEvent::Found {
                source,
                kind,
                inline_index,
            } => {
                info!(event = "storefront_token_found", retailer, storefront_host, source_kind = kind,
                    source_url = safe_url(source), inline_index,
                    octopus_request_id = ?self.request_id.get(),
                    "Storefront token found");
            }
            TokenDiscoveryEvent::Skipped { source, reason } => {
                info!(
                    event = "storefront_token_source_skipped",
                    retailer,
                    storefront_host,
                    source_url = safe_url(source),
                    reason,
                    "Skipping token source"
                );
            }
            TokenDiscoveryEvent::Exhausted {
                fetched,
                skipped,
                required,
            } => {
                info!(
                    event = "storefront_token_search_exhausted",
                    retailer,
                    storefront_host,
                    fetched,
                    skipped,
                    required,
                    "Token discovery exhausted"
                );
            }
        }
    }

    pub fn get_token_page(&self, url: &str) -> Result<String, HttpError> {
        self.get_page(url).map_err(|error| {
            if self.fatal.get() {
                HttpError::TokenFlowAborted(Box::new(error))
            } else {
                HttpError::Request(Box::new(error))
            }
        })
    }

    pub fn allows_asset(&self, url: &str) -> bool {
        let allowed = self
            .origin
            .as_ref()
            .zip(Url::parse(url).ok().as_ref())
            .is_some_and(|(page, asset)| page.origin() == asset.origin());
        if !allowed {
            info!(endpoint = safe_url(url), "Skipping off-origin token asset");
        }
        allowed
    }

    pub fn get_page(&self, url: &str) -> Result<String, FetchError> {
        self.http
            .get_document(url, None, &self.fatal, &self.request_id)
    }
}

fn failure_message(endpoint: &str, reply: &PageReply, elapsed_ms: u128) -> String {
    let retry_after = reply
        .retry_after
        .map_or_else(|| "none".to_owned(), |value| value.to_string());
    let message = format!(
        "Octopus page fetch failed endpoint={endpoint} octopus_request_id={} target_status={} elapsed_ms={elapsed_ms} retry_after={retry_after}",
        reply.request_id,
        reply.status.as_u16(),
    );

    message
}

/// Separate adapter avoids overlap with the specialized token-fetcher implementation.
#[derive(Clone)]
pub struct GraphqlHttp(pub OctopusHttp);

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use axum::{Router, extract::Json, routing::post, serve};
    use retailer_sauce::prelude::{GraphqlRequest, Http};
    use serde_json::{Value, json};
    use std::sync::{Arc, Mutex};
    use tokio::{net::TcpListener, runtime::Runtime};

    const ID: &str = "0192f1d2-7a4b-7c3d-8e9f-0a1b2c3d4e5f";
    fn fixture(
        runtime: &Runtime,
        status: u16,
        error: Option<&str>,
        target_status: u16,
    ) -> (OctopusHttp, Arc<Mutex<Vec<Value>>>) {
        let response = match error {
            Some(code) => json!({"request_id":ID,"error":{"code":code,"message":"private"}}),
            None => {
                json!({"request_id":ID,"target":{"status":target_status,"headers":[],"body":"e30=","body_encoding":"base64"}})
            }
        };
        let calls = Arc::new(Mutex::new(Vec::new()));
        let recorded = calls.clone();
        let app = Router::new().route(
            "/v1/fetch",
            post(move |Json(request): Json<Value>| {
                let response = response.clone();
                let calls = recorded.clone();
                async move {
                    calls.lock().unwrap().push(request);
                    (
                        StatusCode::from_u16(status).unwrap(),
                        [("x-octopus-request-id", ID)],
                        Json(response),
                    )
                }
            }),
        );
        let listener = runtime.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        runtime.spawn(async move { serve(listener, app).await.unwrap() });
        let http = OctopusHttp::new(&origin, "outer-secret", runtime.handle().clone()).unwrap();
        (http, calls)
    }
    #[test]
    fn discovery_distinguishes_asset_failures_from_flow_failures() {
        let runtime = Runtime::new().unwrap();
        for (status, code, target, fatal) in [
            (200, None, 404, false),
            (200, None, 302, false),
            (200, None, 500, false),
            (200, None, 429, true),
            (502, Some("fetch_failed"), 0, false),
            (502, Some("proxy_failed"), 0, false),
            (504, Some("target_timeout"), 0, false),
            (429, Some("domain_busy"), 0, true),
            (429, Some("challenge_failed"), 0, true),
            (503, Some("no_exits_available"), 0, true),
            (503, Some("zephyr_unavailable"), 0, true),
            (401, Some("unauthorized"), 0, true),
            (422, Some("domain_not_configured"), 0, true),
            (503, Some("service_unavailable"), 0, true),
            (429, Some("identities_exhausted"), 0, true),
            (400, Some("invalid_request"), 0, true),
            (413, Some("request_too_large"), 0, true),
        ] {
            let (http, _) = fixture(&runtime, status, code, target);
            let error = http
                .flow("https://store.example")
                .get_token_page("https://store.example/app.js?secret=hidden")
                .unwrap_err();
            assert_eq!(
                matches!(error, HttpError::TokenFlowAborted(_)),
                fatal,
                "{code:?} {target}"
            );
            assert!(!error.to_string().contains("hidden"));
            assert!(!error.to_string().contains("private"));
        }
    }
    #[test]
    fn graphql_adapter_sends_queries_with_optional_target_token() {
        let runtime = Runtime::new().unwrap();
        let (http, calls) = fixture(&runtime, 200, None, 200);
        let graphql = GraphqlHttp(http);
        let request = GraphqlRequest {
            operation_name: "Shop".into(),
            query: "query Shop { shop { name } }".into(),
            variables: json!({}),
        };
        assert_eq!(
            graphql
                .post("https://store.example/graphql", &request, None)
                .unwrap(),
            json!({})
        );
        graphql
            .0
            .post_graphql("https://store.example/graphql", "{}", Some("target-secret"))
            .unwrap();
        let calls = calls.lock().unwrap();
        assert_eq!(calls[0]["method"], "POST");
        assert!(
            calls[0]["headers"]
                .get("x-shopify-storefront-access-token")
                .is_none()
        );
        assert_eq!(
            calls[1]["headers"]["x-shopify-storefront-access-token"],
            "target-secret"
        );
        assert_eq!(calls[0]["headers"]["content-type"], "application/json");
    }
    #[test]
    fn token_flow_preserves_origin_filtering_and_priorities() {
        let runtime = Runtime::new().unwrap();
        let (http, calls) = fixture(&runtime, 200, None, 200);
        let flow = http
            .flow("https://store.example")
            .with_retailer(RetailerCode::AnkerAu);
        assert_eq!(flow.get_token_page("https://store.example").unwrap(), "{}");
        assert_eq!(
            flow.get_token_page("https://store.example/app.js").unwrap(),
            "{}"
        );
        assert!(flow.allows_asset("https://store.example/app.js"));
        assert!(!flow.allows_asset("https://cdn.example/app.js"));
        assert_eq!(
            flow.asset_priority("https://store.example/_next/static/chunks/pages/_app-hash.js"),
            0
        );
        assert_eq!(calls.lock().unwrap().len(), 2);
    }
}
