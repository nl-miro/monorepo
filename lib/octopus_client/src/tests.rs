use super::*;
use axum::{Router, body::Bytes, http::StatusCode as HttpStatus, routing::post, serve};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use tokio::{net::TcpListener, task::spawn_blocking};

const ID: &str = "0192f1d2-7a4b-7c3d-8e9f-0a1b2c3d4e5f";
type Calls = Arc<Mutex<Vec<(HeaderMap, Value)>>>;
fn target(status: u16, body: &[u8]) -> Value {
    json!({"request_id":ID,"target":{"status":status,"headers":[["set-cookie","a=1"],["set-cookie","b=2"],["retry-after","30"]],"body":STANDARD.encode(body),"body_encoding":"base64"}})
}
async fn server(
    status: u16,
    reply: Value,
    delay: Duration,
) -> (OctopusClient, Calls, tokio::task::JoinHandle<()>) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let recorded = calls.clone();
    let app = Router::new().route(
        "/v1/fetch",
        post(move |headers: HeaderMap, body: Bytes| {
            let recorded = recorded.clone();
            let reply = reply.clone();
            async move {
                recorded
                    .lock()
                    .unwrap()
                    .push((headers, from_slice::<Value>(&body).unwrap()));
                tokio::time::sleep(delay).await;
                (
                    HttpStatus::from_u16(status).unwrap(),
                    [("x-octopus-request-id", ID), ("retry-after", "1")],
                    reply.to_string(),
                )
            }
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = OctopusClient::new(
        &format!("http://{}", listener.local_addr().unwrap()),
        "outer-secret",
        Handle::current(),
    )
    .unwrap();
    let task = tokio::spawn(async move { serve(listener, app).await.unwrap() });
    (client, calls, task)
}
async fn fetch(status: u16, reply: Value) -> Result<PageReply, FetchError> {
    let (client, calls, task) = server(status, reply, Duration::ZERO).await;
    let result = spawn_blocking(move || client.fetch_page("https://store.example/p?a=%26"))
        .await
        .unwrap();
    assert_eq!(calls.lock().unwrap().len(), 1);
    task.abort();
    result
}
#[tokio::test(flavor = "multi_thread")]
async fn get_and_graphql_preserve_payload_and_separate_authentication() {
    let (client, calls, task) = server(200, target(200, b"{}"), Duration::ZERO).await;
    spawn_blocking(move || {
        client.fetch_page("https://store.example/?a=%26").unwrap();
        let headers = BTreeMap::from([(
            "x-shopify-storefront-access-token".into(),
            "target-secret".into(),
        )]);
        client
            .fetch_graphql(
                "https://store.example/graphql",
                &headers,
                r#"{"query":"query A { shop { name } }","operationName":"A","variables":{}}"#,
            )
            .unwrap();
    })
    .await
    .unwrap();
    let calls = calls.lock().unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].1["url"], "https://store.example/?a=%26");
    assert_eq!(calls[0].1["method"], "GET");
    assert!(calls[0].1.get("body").is_none());
    assert_eq!(calls[1].0["authorization"], "Bearer outer-secret");
    assert!(
        calls[1]
            .0
            .get("x-shopify-storefront-access-token")
            .is_none()
    );
    assert!(calls[1].0.get("x-octopus-session").is_none());
    assert_eq!(
        calls[1].1["headers"]["x-shopify-storefront-access-token"],
        "target-secret"
    );
    assert_eq!(calls[1].1["method"], "POST");
    assert!(calls[1].1["body"].is_string());
    task.abort();
}
#[tokio::test(flavor = "multi_thread")]
async fn target_status_bytes_and_duplicate_headers_are_preserved() {
    for status in [200, 204, 302, 404, 429, 500] {
        for bytes in [b"".as_slice(), b"hello", &[255, 0, 128]] {
            let reply = fetch(200, target(status, bytes)).await.unwrap();
            assert_eq!(reply.status.as_u16(), status);
            assert_eq!(reply.is_success(), (200..300).contains(&status));
            assert_eq!(reply.body, bytes);
            assert_eq!(reply.headers.get_all("set-cookie").iter().count(), 2);
            assert_eq!(reply.retry_after, Some(RetryAfter::Seconds(30)));
        }
    }
}
#[tokio::test(flavor = "multi_thread")]
async fn service_errors_are_typed_and_do_not_echo_remote_messages() {
    for code in [
        ServiceCode::InvalidRequest,
        ServiceCode::Unauthorized,
        ServiceCode::RequestTooLarge,
        ServiceCode::DomainNotConfigured,
        ServiceCode::DomainBusy,
        ServiceCode::ChallengeFailed,
        ServiceCode::IdentitiesExhausted,
        ServiceCode::ServiceUnavailable,
        ServiceCode::ZephyrUnavailable,
        ServiceCode::NoExitsAvailable,
        ServiceCode::FetchFailed,
        ServiceCode::ProxyFailed,
        ServiceCode::TargetTimeout,
    ] {
        let envelope =
            json!({"request_id":ID,"error":{"code":code.to_string(),"message":"remote-secret"}});
        let error = fetch(code.status(), envelope.clone()).await.unwrap_err();
        assert!(
            matches!(error,FetchError::Service {code: actual,retry_after:Some(RetryAfter::Seconds(1)),..} if actual == code)
        );
        assert!(!format!("{error:?} {error}").contains("remote-secret"));
        assert!(matches!(
            fetch(200, envelope).await,
            Err(FetchError::Protocol(_))
        ));
    }
}
#[tokio::test(flavor = "multi_thread")]
async fn invalid_envelopes_fail_closed() {
    let valid = target(200, b"x");
    let mut cases = vec![
        json!({}),
        json!({"request_id":ID}),
        json!({"request_id":ID,"error":{"code":"new_code","message":"x"}}),
    ];
    for (pointer, value) in [
        ("/request_id", json!("bad")),
        ("/target/status", json!(99)),
        ("/target/body_encoding", json!("utf8")),
        ("/target/body", json!("!!")),
        ("/target/headers", json!([["bad header", "x"]])),
        ("/target/headers", json!([["x"]])),
    ] {
        let mut reply = valid.clone();
        *reply.pointer_mut(pointer).unwrap() = value;
        cases.push(reply);
    }
    let mut both = valid;
    both["error"] = json!({"code":"domain_busy","message":"x"});
    cases.push(both);
    for reply in cases {
        assert!(matches!(
            fetch(200, reply).await,
            Err(FetchError::Protocol(_))
        ));
    }
}
#[tokio::test(flavor = "multi_thread")]
async fn bounded_bodies_and_timeout() {
    assert_eq!(
        fetch(200, target(200, &vec![0; MAX_BODY_BYTES]))
            .await
            .unwrap()
            .body
            .len(),
        MAX_BODY_BYTES
    );
    assert!(matches!(
        fetch(200, target(200, &vec![0; MAX_BODY_BYTES + 1])).await,
        Err(FetchError::BodyTooLarge { .. })
    ));
    assert!(matches!(
        fetch(200, json!({"padding":"x".repeat(MAX_ENVELOPE_BYTES)})).await,
        Err(FetchError::BodyTooLarge { .. })
    ));
    let (mut client, _, task) = server(200, target(200, b""), Duration::from_secs(1)).await;
    client.timeout = Duration::from_millis(10);
    assert_eq!(
        spawn_blocking(move || client.fetch_page("https://example.com"))
            .await
            .unwrap()
            .unwrap_err(),
        FetchError::Timeout
    );
    task.abort();
}
#[test]
fn validates_configuration_and_retry_after() {
    assert!(page_url("http://localhost:3000").is_ok());
    for origin in [
        "https://user:secret@example.com",
        "https://example.com/path",
        " https://example.com",
        "https://example.com?x=1",
    ] {
        assert!(page_url(origin).is_err());
    }
    assert!(authorization("secret\n").is_err());
    assert_eq!(RetryAfter::parse("30"), Some(RetryAfter::Seconds(30)));
    assert!(matches!(
        RetryAfter::parse("Wed, 21 Oct 2015 07:28:00 GMT"),
        Some(RetryAfter::Date(_))
    ));
    assert_eq!(RetryAfter::parse("later"), None);
    let headers = HeaderMap::from_iter([(REQUEST_ID, HeaderValue::from_static(ID))]);
    assert_eq!(single(&headers, &REQUEST_ID), Some(ID));
}

#[tokio::test(flavor = "multi_thread")]
async fn invalid_targets_never_send_and_transport_errors_hide_secrets() {
    let (client, calls, task) = server(200, target(200, b""), Duration::ZERO).await;
    spawn_blocking(move || {
        for url in [
            "http://store.example",
            "https://user:secret@store.example",
            "not a URL",
        ] {
            assert_eq!(
                client.fetch_page(url).unwrap_err(),
                FetchError::InvalidTarget
            );
        }
        assert!(!format!("{client:?}").contains("outer-secret"));
    })
    .await
    .unwrap();
    assert!(calls.lock().unwrap().is_empty());
    task.abort();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let client = OctopusClient::new(&origin, "secret", Handle::current()).unwrap();
    let error = spawn_blocking(move || client.fetch_page("https://store.example/?secret=hidden"))
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(error, FetchError::Transport);
}
#[test]
fn request_id_headers_must_be_unique_and_valid() {
    let mut headers = HeaderMap::new();
    assert!(single(&headers, &REQUEST_ID).is_none());
    headers.append(REQUEST_ID, HeaderValue::from_static(ID));
    headers.append(REQUEST_ID, HeaderValue::from_static(ID));
    assert!(single(&headers, &REQUEST_ID).is_none());
}
