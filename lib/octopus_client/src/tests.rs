use axum::Router;
use axum::http::HeaderMap as AxumHeaderMap;
use axum::http::HeaderName as AxumHeaderName;
use axum::http::HeaderValue as AxumHeaderValue;
use axum::http::StatusCode as AxumStatusCode;
use axum::http::Uri;
use axum::routing::any;
use axum::serve as axum_serve;
use chrono::TimeZone;
use std::net::TcpListener as StdNetTcpListener;
use std::sync::Arc;
use std::sync::Mutex;
use tokio::net::TcpListener;
use tokio::runtime::Runtime;
use tokio::spawn;
use tokio::task::JoinHandle;
use tokio::task::spawn_blocking;
use tokio::time::sleep;
use url::form_urlencoded::parse as form_urlencoded_parse;

use super::*;

const TOKEN: &str = "test-client-token";
const ID: &str = "0192f1d2-7a4b-7c3d-8e9f-0a1b2c3d4e5f";

struct TestServer {
    url: String,
    task: JoinHandle<()>,
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[derive(Debug, Clone)]
struct Call {
    query: Option<String>,
    authorization: Vec<String>,
}

type Calls = Arc<Mutex<Vec<Call>>>;

struct Reply {
    status: u16,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
    delay: Duration,
}

fn octopus_reply(status: u16, result: &str, attempts: &str, body: &[u8]) -> Reply {
    Reply {
        status,
        headers: vec![
            ("x-octopus-request-id", ID.into()),
            ("x-octopus-result", result.into()),
            ("x-octopus-attempts", attempts.into()),
        ],
        body: body.to_vec(),
        delay: Duration::ZERO,
    }
}

impl Reply {
    fn header(mut self, name: &'static str, value: &str) -> Self {
        self.headers.push((name, value.into()));
        self
    }

    fn without(mut self, name: &str) -> Self {
        self.headers.retain(|(header, _)| *header != name);
        self
    }
}

async fn octopus(reply: Reply) -> (TestServer, Calls) {
    let calls = Calls::default();
    let recorded = calls.clone();
    let reply = Arc::new(reply);
    let app = Router::new().route(
        "/v1/page",
        any(move |uri: Uri, request_headers: AxumHeaderMap| {
            let calls = recorded.clone();
            let reply = reply.clone();
            async move {
                let authorization = request_headers
                    .get_all("authorization")
                    .iter()
                    .map(|value| value.to_str().unwrap().to_owned())
                    .collect();
                let call = Call {
                    query: uri.query().map(str::to_owned),
                    authorization,
                };
                calls.lock().unwrap().push(call);
                sleep(reply.delay).await;
                let mut headers = AxumHeaderMap::new();
                for (name, value) in &reply.headers {
                    headers.append(
                        AxumHeaderName::from_static(name),
                        AxumHeaderValue::from_str(value).unwrap(),
                    );
                }
                let status = AxumStatusCode::from_u16(reply.status).unwrap();

                (status, headers, reply.body.clone())
            }
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let task = spawn(async move {
        axum_serve(listener, app).await.unwrap();
    });

    (TestServer { url, task }, calls)
}

fn client(server: &TestServer) -> OctopusClient {
    OctopusClient::new(&server.url, TOKEN, Handle::current()).unwrap()
}

async fn fetch(client: OctopusClient, target: &str) -> Result<PageReply, FetchError> {
    let target = target.to_owned();

    spawn_blocking(move || client.fetch_page(&target))
        .await
        .unwrap()
}

async fn fetch_reply(reply: Reply) -> (Result<PageReply, FetchError>, Vec<Call>) {
    let (server, calls) = octopus(reply).await;
    let result = fetch(client(&server), "https://example.com/products").await;
    let calls = calls.lock().unwrap().clone();

    (result, calls)
}

#[test]
fn configuration_accepts_only_origins_and_tokens() {
    let runtime = Runtime::new().unwrap();
    let handle = || runtime.handle().clone();
    for origin in [
        "http://127.0.0.1:3010",
        "https://octopus.example/",
        "http://[::1]:3000",
    ] {
        let url = page_url(origin).unwrap();
        assert_eq!(url.path(), "/v1/page");
        assert!(OctopusClient::new(origin, TOKEN, handle()).is_ok());
    }
    for origin in [
        "",
        "not a URL",
        "ftp://octopus.example",
        "http://user:secret@octopus.example",
        "http://octopus.example/v1",
        "http://octopus.example/?token=secret",
        "http://octopus.example/#secret",
        " http://octopus.example",
        "http://octopus.example\n",
    ] {
        let error = OctopusClient::new(origin, TOKEN, handle()).unwrap_err();
        assert_eq!(error, ConfigError::InvalidOrigin, "{origin:?}");
    }
    for token in ["", " ", " token", "token ", "to\nken"] {
        let error = OctopusClient::new("http://octopus.example", token, handle()).unwrap_err();
        assert_eq!(error, ConfigError::InvalidToken, "{token:?}");
    }
}

#[test]
fn timeout_and_body_limit_follow_the_octopus_contract() {
    assert!(TIMEOUT > Duration::from_secs(90));
    assert_eq!(MAX_BODY_BYTES, 16_777_216);
}

#[test]
fn client_debug_output_hides_the_token() {
    let runtime = Runtime::new().unwrap();
    let client = OctopusClient::new("http://octopus.example", TOKEN, runtime.handle().clone());
    let debug = format!("{:?}", client.unwrap());
    assert!(!debug.contains(TOKEN), "{debug}");
}

#[tokio::test(flavor = "multi_thread")]
async fn target_query_round_trips_in_one_url_parameter_with_a_bearer_token() {
    let body = [b'<', b'p', b'>', 0xff, b'<'];
    let page = octopus_reply(200, "ok", "1", &body).header("content-type", "text/html");
    let (server, calls) = octopus(page).await;
    let target = "https://example.com/products?page=2&sort=price+asc&q=a%2Fb%20c&name=čaša#top";

    let reply = fetch(client(&server), target).await.unwrap();

    let calls = calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 1);
    let query = calls[0].query.clone().unwrap();
    let pairs: Vec<_> = form_urlencoded_parse(query.as_bytes())
        .into_owned()
        .collect();
    assert_eq!(pairs, vec![("url".to_owned(), target.to_owned())]);
    assert_eq!(calls[0].authorization, vec![format!("Bearer {TOKEN}")]);
    assert!(reply.is_success());
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.body, body);
    assert_eq!(reply.request_id, Uuid::parse_str(ID).unwrap());
    assert_eq!(reply.result, PageResult::Ok);
    assert_eq!(reply.attempts, 1);
    assert_eq!(reply.retry_after, None);
    assert_eq!(reply.headers["content-type"], "text/html");
}

#[tokio::test(flavor = "multi_thread")]
async fn octopus_errors_are_distinguished_from_target_responses_with_the_same_status() {
    #[rustfmt::skip]
    let cases = [
        (401, "bad_request",  "0", PageResult::BadRequest),
        (401, "client_error", "1", PageResult::ClientError),
        (503, "no_capacity",  "0", PageResult::NoCapacity),
        (503, "server_error", "1", PageResult::ServerError),
    ];
    for (status, result, attempts, expected) in cases {
        let (reply, _) =
            fetch_reply(octopus_reply(status, result, attempts, result.as_bytes())).await;
        let reply = reply.unwrap();
        assert_eq!(reply.status.as_u16(), status);
        assert_eq!(reply.result, expected);
        assert_eq!(reply.attempts.to_string(), attempts);
        assert!(!reply.is_success());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn target_bodies_are_preserved_and_challenges_are_not_success() {
    #[rustfmt::skip]
    let cases = [
        (404, "not_found",    PageResult::NotFound),
        (410, "not_found",    PageResult::NotFound),
        (200, "challenge",    PageResult::Challenge),
        (403, "challenge",    PageResult::Challenge),
        (200, "blocked",      PageResult::Blocked),
        (500, "server_error", PageResult::ServerError),
    ];
    for (status, result, expected) in cases {
        let (reply, _) =
            fetch_reply(octopus_reply(status, result, "1", b"<html>target</html>")).await;
        let reply = reply.unwrap();
        assert_eq!(reply.result, expected);
        assert_eq!(reply.body, b"<html>target</html>");
        assert!(!reply.is_success());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn redirects_are_returned_without_a_second_request() {
    let redirect = octopus_reply(302, "redirect", "1", b"").header("location", "/next?page=3");

    let (reply, calls) = fetch_reply(redirect).await;

    let reply = reply.unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(reply.result, PageResult::Redirect);
    assert_eq!(reply.headers["location"], "/next?page=3");
}

#[test]
fn retry_after_accepts_seconds_and_http_dates_only() {
    let date = Utc.with_ymd_and_hms(1994, 11, 6, 8, 49, 37).unwrap();
    assert_eq!(RetryAfter::parse("7"), Some(RetryAfter::Seconds(7)));
    assert_eq!(RetryAfter::parse(" 120 "), Some(RetryAfter::Seconds(120)));
    assert_eq!(
        RetryAfter::parse("Sun, 06 Nov 1994 08:49:37 GMT"),
        Some(RetryAfter::Date(date))
    );
    for malformed in ["", "soon", "-1", "1.5", "99999999999999999999999"] {
        assert_eq!(RetryAfter::parse(malformed), None, "{malformed:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn retained_rate_limit_keeps_its_body_attempts_and_retry_after() {
    let limited = octopus_reply(429, "rate_limited", "2", b"slow down").header("retry-after", "30");

    let (reply, _) = fetch_reply(limited).await;

    let reply = reply.unwrap();
    assert_eq!(reply.result, PageResult::RateLimited);
    assert_eq!(reply.attempts, 2);
    assert_eq!(reply.body, b"slow down");
    assert_eq!(reply.retry_after, Some(RetryAfter::Seconds(30)));
}

#[tokio::test(flavor = "multi_thread")]
async fn malformed_and_date_retry_after_values_are_handled() {
    let paused =
        octopus_reply(503, "domain_paused", "0", b"domain_paused").header("retry-after", "later");
    let (reply, _) = fetch_reply(paused).await;
    assert_eq!(reply.unwrap().retry_after, None);

    let dated = octopus_reply(503, "server_error", "1", b"")
        .header("retry-after", "Sun, 06 Nov 1994 08:49:37 GMT");
    let (reply, _) = fetch_reply(dated).await;
    let date = Utc.with_ymd_and_hms(1994, 11, 6, 8, 49, 37).unwrap();
    assert_eq!(reply.unwrap().retry_after, Some(RetryAfter::Date(date)));
}

#[tokio::test(flavor = "multi_thread")]
async fn octopus_size_failures_are_replies_and_local_overflow_is_an_error() {
    let (reply, _) = fetch_reply(octopus_reply(
        502,
        "response_too_large",
        "1",
        b"response_too_large",
    ))
    .await;
    assert_eq!(reply.unwrap().result, PageResult::ResponseTooLarge);

    let oversized = vec![b'a'; MAX_BODY_BYTES + 1];
    let (result, _) = fetch_reply(octopus_reply(200, "ok", "1", &oversized)).await;
    let request_id = Uuid::parse_str(ID).unwrap();
    assert_eq!(result.unwrap_err(), FetchError::BodyTooLarge { request_id });
}

#[tokio::test(flavor = "multi_thread")]
async fn client_timeouts_and_connection_failures_carry_no_octopus_metadata() {
    let mut slow = octopus_reply(200, "ok", "1", b"late");
    slow.delay = Duration::from_secs(5);
    let (server, _) = octopus(slow).await;
    let client = OctopusClient::with_timeout(
        &server.url,
        TOKEN,
        Handle::current(),
        Duration::from_millis(100),
    )
    .unwrap();
    let error = fetch(client, "https://example.com/").await.unwrap_err();
    assert_eq!(error, FetchError::Timeout);

    let listener = StdNetTcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let client = OctopusClient::new(&url, TOKEN, Handle::current()).unwrap();
    let error = fetch(client, "https://example.com/").await.unwrap_err();
    assert_eq!(error, FetchError::Transport);
}

#[tokio::test(flavor = "multi_thread")]
async fn invalid_metadata_and_status_combinations_are_protocol_errors() {
    let cases = [
        (
            octopus_reply(200, "ok", "1", b"").without("x-octopus-result"),
            ProtocolError::Result,
        ),
        (
            octopus_reply(200, "graphql_error", "1", b""),
            ProtocolError::Result,
        ),
        (
            octopus_reply(200, "ok", "1", b"").header("x-octopus-result", "ok"),
            ProtocolError::Result,
        ),
        (
            octopus_reply(200, "ok", "1", b"").without("x-octopus-request-id"),
            ProtocolError::RequestId,
        ),
        (
            octopus_reply(200, "ok", "1", b"")
                .without("x-octopus-request-id")
                .header("x-octopus-request-id", "not-a-uuid"),
            ProtocolError::RequestId,
        ),
        (octopus_reply(200, "ok", "4", b""), ProtocolError::Attempts),
        (octopus_reply(200, "ok", "-1", b""), ProtocolError::Attempts),
        (
            octopus_reply(200, "ok", "1", b"").without("x-octopus-attempts"),
            ProtocolError::Attempts,
        ),
        (
            octopus_reply(500, "ok", "1", b""),
            ProtocolError::Status {
                status: 500,
                result: PageResult::Ok,
            },
        ),
        (
            octopus_reply(200, "no_capacity", "0", b""),
            ProtocolError::Status {
                status: 200,
                result: PageResult::NoCapacity,
            },
        ),
        (
            octopus_reply(503, "challenge", "1", b""),
            ProtocolError::Status {
                status: 503,
                result: PageResult::Challenge,
            },
        ),
    ];
    for (reply, expected) in cases {
        let (result, _) = fetch_reply(reply).await;
        assert_eq!(result.unwrap_err(), FetchError::Protocol(expected));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn invalid_targets_are_rejected_without_a_request() {
    let (server, calls) = octopus(octopus_reply(200, "ok", "1", b"")).await;
    for target in [
        "",
        "not a URL",
        "/relative",
        "ftp://example.com/file",
        "mailto:a@example.com",
    ] {
        let error = fetch(client(&server), target).await.unwrap_err();
        assert_eq!(error, FetchError::InvalidTarget, "{target:?}");
    }
    assert!(calls.lock().unwrap().is_empty());
}

#[test]
fn every_result_round_trips_through_its_wire_name() {
    for result in PageResult::ALL {
        assert_eq!(result.as_str().parse::<PageResult>(), Ok(result));
        assert_eq!(result.to_string(), result.as_str());
    }
}
