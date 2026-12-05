//! Page fetching through Octopus, which owns proxies, pacing and retries.

use octopus_client::OctopusClient;
use octopus_client::PageReply;
use std::env::var;
use std::io::Error as StdIoError;
use std::io::ErrorKind;
use std::time::Instant;
use tokio::runtime::Handle;
use tracing::error as tracing_error;
use tracing::info;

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
        let client = OctopusClient::new(origin, token, runtime).map_err(|error| {
            let error = StdIoError::new(ErrorKind::InvalidInput, format!("Octopus: {error}"));

            error
        })?;
        let octopus_http = Self { client };

        Ok(octopus_http)
    }

    /// Returns the body of an `ok` reply as text. Every other reply is an
    /// error naming its Octopus request ID. Call only from a blocking worker.
    pub fn get_page(&self, url: &str) -> Result<String, FetchError> {
        let endpoint = safe_url(url);
        let started = Instant::now();
        let reply = self.client.fetch_page(url).map_err(|error| {
            let message = format!("Octopus request failed endpoint={endpoint}: {error}");
            tracing_error!(endpoint, error = %error, "Octopus request failed");

            FetchError { message }
        })?;
        let elapsed_ms = started.elapsed().as_millis();
        if !reply.is_success() {
            let message = failure_message(&endpoint, &reply, elapsed_ms);
            tracing_error!(
                endpoint,
                octopus_request_id = %reply.request_id,
                result = %reply.result,
                attempts = reply.attempts,
                http_status = reply.status.as_u16(),
                elapsed_ms,
                "Octopus page fetch failed"
            );

            return Err(FetchError { message });
        }
        info!(
            endpoint,
            octopus_request_id = %reply.request_id,
            result = %reply.result,
            attempts = reply.attempts,
            http_status = reply.status.as_u16(),
            elapsed_ms,
            "Octopus page fetched"
        );
        let body = String::from_utf8_lossy(&reply.body).into_owned();

        Ok(body)
    }
}

fn failure_message(endpoint: &str, reply: &PageReply, elapsed_ms: u128) -> String {
    let retry_after = reply
        .retry_after
        .map_or_else(|| "none".to_owned(), |value| value.to_string());
    let message = format!(
        "Octopus page fetch failed endpoint={endpoint} octopus_request_id={} result={} attempts={} http_status={} elapsed_ms={elapsed_ms} retry_after={retry_after}",
        reply.request_id,
        reply.result,
        reply.attempts,
        reply.status.as_u16(),
    );

    message
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::http::StatusCode;
    use axum::routing::get;
    use axum::serve as axum_serve;
    use tokio::net::TcpListener;
    use tokio::runtime::Runtime;

    use super::*;

    const TOKEN: &str = "octopus-secret-token";
    const ID: &str = "0192f1d2-7a4b-7c3d-8e9f-0a1b2c3d4e5f";

    fn octopus(runtime: &Runtime, status: StatusCode, result: &'static str) -> OctopusHttp {
        let app = Router::new().route(
            "/v1/page",
            get(move || async move {
                let headers = [
                    ("x-octopus-request-id", ID),
                    ("x-octopus-result", result),
                    ("x-octopus-attempts", "1"),
                    ("retry-after", "30"),
                ];

                (status, headers, "<html>storefront</html>")
            }),
        );
        let listener = runtime.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        runtime.spawn(async move { axum_serve(listener, app).await.unwrap() });

        OctopusHttp::new(&origin, TOKEN, runtime.handle().clone()).unwrap()
    }

    #[test]
    fn successful_pages_return_their_body() {
        let runtime = Runtime::new().unwrap();
        let http = octopus(&runtime, StatusCode::OK, "ok");

        let body = http.get_page("https://anker.example/").unwrap();

        assert_eq!(body, "<html>storefront</html>");
    }

    #[test]
    fn other_replies_fail_with_diagnostics_and_without_secrets() {
        let runtime = Runtime::new().unwrap();
        let http = octopus(&runtime, StatusCode::OK, "challenge");

        let error = http
            .get_page("https://anker.example/page?key=query-secret")
            .unwrap_err();

        for expected in [
            "endpoint=https://anker.example/page",
            "octopus_request_id=0192f1d2-7a4b-7c3d-8e9f-0a1b2c3d4e5f",
            "result=challenge",
            "attempts=1",
            "http_status=200",
            "retry_after=30s",
        ] {
            assert!(error.message.contains(expected), "{error}");
        }
        for secret in [TOKEN, "query-secret", "storefront"] {
            assert!(!error.message.contains(secret), "{error}");
        }
    }

    #[test]
    fn configuration_errors_do_not_echo_values() {
        let runtime = Runtime::new().unwrap();

        let error = OctopusHttp::new(
            "http://user:secret@octopus.example",
            TOKEN,
            runtime.handle().clone(),
        )
        .unwrap_err();

        assert_eq!(error.kind(), ErrorKind::InvalidInput);
        assert!(error.to_string().starts_with("Octopus: "), "{error}");
        assert!(!error.to_string().contains("secret"), "{error}");
    }
}
