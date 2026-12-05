# octopus_client

Blocking HTTP client for Octopus's `GET /v1/page` interface. Octopus fetches
an approved target URL through its configured proxies and owns proxy
selection, browser headers, cookies, sessions, pacing and internal retries.
This crate owns only the transport. Each caller decides how to parse
documents and when to retry.

- The base URL is an HTTP(S) origin with a host and no credentials, path,
  query, fragment, surrounding whitespace or control characters. `/v1/page` is
  appended.
- Each call sends one `GET` with exactly one `url` query parameter, encoded
  once, and an `Authorization: Bearer <token>` header. The target must be an
  absolute HTTP(S) URL. Octopus applies its own allowlist and URL rules.
- One 120-second deadline covers the request and the body. This is above
  Octopus's 90-second budget. Redirects and automatic retries are disabled.
  A returned `Location` is never followed.
- Every reply must carry exactly one valid `X-Octopus-Request-Id` (UUID),
  `X-Octopus-Attempts` (0–3) and `X-Octopus-Result`, and the result must match
  the HTTP status. For example, `ok` requires 2xx and `no_capacity` requires 503.
  Anything else is a protocol error, never a page.
- Bodies are raw bytes, bounded at 16 MiB. `PageReply::is_success` is true only
  for `ok` with a 2xx status. Target 404/429/5xx bodies, a 200 `challenge` and a
  200 `blocked` are replies to classify, not documents.
- `Retry-After` is parsed as delay seconds or an HTTP date. A malformed value
  becomes `None`.
- Errors never contain the token, the target URL or body bytes. Errors raised
  after the reply headers arrive carry the Octopus request ID.

## Usage

```toml
octopus_client = { path = "../../lib/octopus_client" }
```

```rust,no_run
use octopus_client::OctopusClient;

let runtime = tokio::runtime::Runtime::new().unwrap();
let client =
    OctopusClient::new("http://127.0.0.1:3010", "client-token", runtime.handle().clone())
        .unwrap();
// Blocks on the runtime; call it from a blocking thread.
let reply = client.fetch_page("http://origin.mahala.test/ok").unwrap();
if reply.is_success() {
    println!("{} bytes, request {}", reply.body.len(), reply.request_id);
} else {
    println!("{} after {} attempts", reply.result, reply.attempts);
}
```

## Tests

`make test` runs the tests against an in-process mock of Octopus. They need no
network access, no running Octopus and no credentials.
