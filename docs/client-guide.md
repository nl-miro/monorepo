# Building a retailer sourcing client for Octopus

Octopus fetches approved HTTP(S) URLs through configured proxies. Retailer
sourcing sends a target URL and receives the target's status and body, plus
Octopus diagnostics. Octopus owns proxy selection, browser headers, cookies,
sessions, pacing, and internal retries. The client owns document parsing,
storage, and scheduling any later retry.

This guide describes the implemented page interface including caller-selected sessions. It does
not describe the proposed GraphQL interface. There is no SDK dependency: any
HTTP client that preserves response status, headers, and body bytes can use it.

## Connection and configuration

Configure the client with an Octopus base URL and its client bearer token.
Keep the token in the consuming service's secret configuration. It is separate
from Octopus's internal Zephyr token and proxy credentials; neither belongs in
the sourcing client.

For local development, follow the README in your Mahala checkout. Open its
`bruno` workspace for Octopus/Zephyr collections and environment variants; the
monorepo workspace contains only this repository's collections.
From a host with that stack running, the base URL is `http://127.0.0.1:3010`.
Containers on Mahala's network can use `http://octopus:3000`; loopback inside a
different container does not address Octopus. Deployment addresses and tokens
come from the operator, not from hard-coded client defaults.

| Endpoint                | Authentication      | Purpose                                                                                              |
| ----------------------- | ------------------- | ---------------------------------------------------------------------------------------------------- |
| `GET /health/live`      | None                | `200`, body `ok`; process is alive, without probing targets or proxies                               |
| `GET /health/ready`     | None                | `200`/`ready` or `503`/`unavailable`; checks service configuration, database and admission readiness |
| `GET /api/docs`         | None                | Swagger UI                                                                                           |
| `GET /api/openapi.json` | None                | Generated OpenAPI description                                                                        |
| `GET /v1/page?url=…`    | Client bearer token | Fetch one approved target URL                                                                        |

Readiness does not promise that a particular target has available capacity.
Check it for deployment diagnostics, not before every page request. The result
tables below supplement the generated OpenAPI description's binary response.

Operators must configure the target's canonical host and exact allowed origins
(scheme, host, port). Approval of `https://example.com:443` does not approve
HTTP, another port, or `www.example.com`. There is no client allowlist-management
endpoint. Ask the operator to configure needed retailer origins and routes.

## Request contract

```http
GET /v1/page?url=https%3A%2F%2Fexample.com%2Fproducts%3Fpage%3D2%26sort%3Dprice HTTP/1.1
Authorization: Bearer <client token>
```

- Send exactly one query parameter named `url`. Missing, duplicate, or extra
  parameters are invalid. Pass the original target URL to your HTTP library's
  query encoder once; do not concatenate it into the outer query or encode it
  twice. Target `&`, `+`, `?`, and percent escapes must survive the outer encoding.
- Send exactly one `Authorization` header using the literal prefix `Bearer `.
  Missing, duplicate, or incorrect credentials produce HTTP 401,
  `bad_request`, attempt 0, and `WWW-Authenticate: Bearer`.
- Optionally send `X-Octopus-Session: new` for the first request, then the
  returned UUID on follow-ups. Omit the header for unpinned requests.
- Only GET is supported. An authenticated request using another method on
  `/v1/page` is rejected with HTTP 400/`bad_request`, not a target request.
- The target URL must be an absolute HTTP(S) URL of at most 8,192 bytes, with
  no userinfo, control characters, backslashes, or port 0. Non-public IP literals
  are rejected. Hosts are canonicalized, trailing dots removed, and fragments
  stripped. The target's query is preserved for fetching.
- Callers cannot select a proxy, tier, browser profile, session, or timeout
  through query parameters. Incoming cookies, user agents, authorization for
  the target, and other caller-supplied headers are not forwarded to the target.

There is no POST body interface, GraphQL endpoint, arbitrary-header interface,
or JavaScript rendering. Octopus currently does not invoke Zephyr; direct
challenges are returned to the caller. Existing sourcing GraphQL POST traffic
cannot be migrated to this endpoint.

## Try it locally

Run these commands after starting Mahala and loading its client token into
`OCTOPUS_CLIENT_TOKEN` from your secret configuration. The
environment variable names here are example shell variables, not Octopus
server settings. Do not enable shell tracing while handling the token.

```sh
OCTOPUS_BASE_URL=http://127.0.0.1:3010
: "${OCTOPUS_CLIENT_TOKEN:?Load the client token from your secret configuration}"

curl --silent --show-error --include --max-time 10 \
  "$OCTOPUS_BASE_URL/health/ready"

curl --silent --show-error --include --max-time 120 --get \
  -H "Authorization: Bearer $OCTOPUS_CLIENT_TOKEN" \
  --data-urlencode 'url=http://origin.mahala.test/ok' \
  "$OCTOPUS_BASE_URL/v1/page"
```

The second request normally returns HTTP 200, `X-Octopus-Result: ok`,
`X-Octopus-Attempts: 1`, a UUID request ID, and the fixture HTML body.
These commands deliberately omit `--location`, `--retry`, and `--fail`: inspect
the original status, diagnostic headers, and body, including error responses.
Capacity refusals can occur even for fixture requests; honor their `Retry-After`.

```sh
# Missing credentials: 401 / bad_request / attempts 0.
curl --silent --show-error --include --max-time 120 --get \
  --data-urlencode 'url=http://origin.mahala.test/ok' \
  "$OCTOPUS_BASE_URL/v1/page"

# Unapproved target: 400 / bad_request / attempts 0 when admission is available.
curl --silent --show-error --include --max-time 120 --get \
  -H "Authorization: Bearer $OCTOPUS_CLIENT_TOKEN" \
  --data-urlencode 'url=http://other.mahala.test/ok' \
  "$OCTOPUS_BASE_URL/v1/page"

# Target 404: preserved body and status, result not_found.
curl --silent --show-error --include --max-time 120 --get \
  -H "Authorization: Bearer $OCTOPUS_CLIENT_TOKEN" \
  --data-urlencode 'url=http://origin.mahala.test/missing' \
  "$OCTOPUS_BASE_URL/v1/page"

# Target 503: preserved body and status, result server_error (not no_capacity).
curl --silent --show-error --include --max-time 120 --get \
  -H "Authorization: Bearer $OCTOPUS_CLIENT_TOKEN" \
  --data-urlencode 'url=http://origin.mahala.test/status/503' \
  "$OCTOPUS_BASE_URL/v1/page"
```

Other useful existing fixture paths are `/gzip` (decoded HTML),
`/redirect?hops=2` (followed internally), `/redirect-offsite` (returned 302),
and `/cf/challenge` (returned 403/`challenge`). All are under
`http://origin.mahala.test`. These are controlled fixtures, not proof of live
retailer or provider acceptance.

## Reading the response

The body is raw bytes, not a JSON wrapper, base64 value, or guaranteed UTF-8
string. A target response preserves its HTTP status and decoded body, including
404, 429, and 5xx responses. An Octopus-generated error has a short body equal
to its result string, such as `no_capacity`; interpret the header, not the body,
as the classification contract.

Canonical page replies include these headers (header names are case-insensitive):

| Header                 | Meaning                                                    |
| ---------------------- | ---------------------------------------------------------- |
| `X-Octopus-Request-Id` | Server-generated UUID grouping this request's attempt logs |
| `X-Octopus-Result`     | Classification from the tables below                       |
| `X-Octopus-Attempts`   | Integer 0–3; upstream route attempts, excluding redirects  |
| `X-Octopus-Session`   | Optional session UUID; malformed or duplicate values are protocol errors |
| `Retry-After`          | Optional retry timing; see the retry section               |

Attempt 0 means no upstream attempt was made. Attempts can exceed 1 even if the
returned body came from an earlier attempt: when subsequent attempts fail,
Octopus returns the last complete target response and its classification.
For example, an initial 429 followed by a connection failure can still return
429/`rate_limited` with attempts 2. Capacity exhaustion or deadline expiry after
a usable target response does not replace that response with a generated error.

Safe target headers, including `Content-Type` and `Location` when present, are
preserved. Octopus removes `Set-Cookie`, hop-by-hop and Connection-nominated
headers, proxy headers, and upstream `X-Octopus-*` headers. It also removes stale
`Content-Length` and `Content-Encoding` after decoding; the serving framework
may supply a new length. Header filtering can remove even `Content-Type` if the
target nominates it in `Connection`, so do not require it to be present.

HTTP content encodings are decoded with a 16 MiB (16,777,216 byte) body limit,
including intermediate redirect bodies. This does not promise that an artifact
such as a `.xml.gz` file, served without HTTP `Content-Encoding`, becomes plain
XML. Preserve bytes until document decoding; if the application decompresses
such artifacts, apply a separate decompressed-size bound. HTML/XML charset
handling and retailer-specific parsing remain sourcing responsibilities.

### Target results

These results accompany the preserved target status and body.

| Result         | Meaning                                                                                      | Suggested sourcing action                                                       |
| -------------- | -------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| `ok`           | Response passed Octopus classification                                                       | Parse the expected document format; classification is not schema validation     |
| `not_found`    | Target 404 or 410                                                                            | Record an unavailable resource; avoid an immediate retry loop                   |
| `redirect`     | Unfollowed target 3xx                                                                        | Return a redirect outcome for explicit application handling                     |
| `client_error` | Target 401, unrecognized 403, or other target 4xx except 404/410/429                         | Inspect target access/request requirements; this is not Octopus token rejection |
| `challenge`    | Recognized challenge, potentially with HTTP 200                                              | Do not store as a successful retailer document; report or defer                 |
| `blocked`      | Recognized block, captcha, empty/whitespace HTTP 200, or missing configured required content | Do not parse as a successful document; report or defer                          |
| `rate_limited` | Target 429                                                                                   | Schedule later using Octopus's `Retry-After`                                    |
| `server_error` | Target 5xx                                                                                   | Record target failure and use bounded delayed job retry policy                  |

Classification checks 3xx, 401, 429, 5xx, and 404/410 before content patterns.
For example, a challenge-looking body with status 503 is `server_error`.
Neither a successful HTTP status nor a Cloudflare header alone proves successful
page delivery. A 200/`challenge` or 200/`blocked` must not enter the success path.

### Octopus-generated results

| HTTP status | Result               | Meaning and suggested action                                                                           |
| ----------- | -------------------- | ------------------------------------------------------------------------------------------------------ |
| 400         | `bad_request`        | Invalid method, query, URL or unapproved origin; fix the request/configuration                         |
| 401         | `bad_request`        | Octopus authentication failure; fix the client token/header, do not retry unchanged                    |
| 409         | `session_unavailable` | Pinned session is unavailable; abort acquisition and use normal queue retries |
| 502         | `connection_error`   | Transport/proxy/TLS/response-reading failure without a usable target response; bounded delayed retry   |
| 502         | `timeout`            | Direct attempt timed out without a usable target response; bounded delayed retry                       |
| 502         | `response_too_large` | Body exceeded the decoded limit without an earlier usable response; surface a size failure             |
| 503         | `no_capacity`        | No available admission slot, eligible session/route, or service unavailable; defer using `Retry-After` |
| 503         | `domain_paused`      | Domain is temporarily paused; defer using `Retry-After`                                                |
| 503         | `shutting_down`      | Admission has stopped; retry later according to job policy                                             |
| 504         | `deadline_exceeded`  | Overall request budget expired without a usable target response; bounded delayed retry                 |

For example, HTTP 401/`bad_request` with attempts 0 is an Octopus credential
problem; HTTP 401/`client_error` is a target response. HTTP 503/`no_capacity`
differs from HTTP 503/`server_error` in the same way. Read status and result
together before applying generic HTTP error handling. These two tables contain
the complete current wire vocabulary; `graphql_error` is not implemented.

## Redirects, sessions, and retries

Disable automatic redirects on the client connection to Octopus. Octopus itself
follows at most five 301/302/303/307/308 redirects per attempt, only to the same
canonical host and an approved exact origin, and not to configured session
invalidation paths. The original request and redirects share the attempt's
deadline. Cross-host, unsafe, disallowed, and over-limit redirects are returned
with `redirect` and a safe `Location` header when available.

Do not let the HTTP library follow that `Location` directly: it could bypass
Octopus, resolve a relative path against Octopus, or expose the client token.
This API does not expose the final target URL or redirect history. A relative
`Location` after internally followed redirects therefore cannot always be
resolved against the originally submitted URL. Surface it for explicit handling;
do not guess a base. Any explicitly approved follow-up fetch is a new request
through Octopus, subject to its allowlist and an application redirect bound.

Cookies stay inside Octopus. Unpinned requests need not use the same session.
Token acquisition sends `X-Octopus-Session: new` for the initial HTML and reuses
its returned UUID for sequential same-origin asset requests. State belongs to
one command execution. Missing initial session metadata keeps the flow unpinned;
off-origin assets are skipped in either mode. Malformed or duplicate session
metadata is a protocol error. A `409 session_unavailable` aborts acquisition;
normal queue retries start a fresh flow, without an immediate restart loop.

Octopus makes at most three route attempts, with a 20-second limit per direct
attempt and a 90-second overall budget. It can stop earlier for lack of eligible
capacity or a terminal result. It retries eligible blocks, rate limits, and
transport failures on other eligible exits; unrecognized 403s stop after the
second such response. Challenges currently return immediately without Zephyr.
Target 5xx responses are returned rather than automatically retried internally.

Recommended client settings and policy:

- The generic `OctopusClient` defaults to **120 seconds** including the body.
  Sourcing token acquisition overrides this to **360 seconds per fetch**.
  Configure gateways for the whole command, which can include multiple fetches;
  the server processing budget is independent of these client timeouts.
- Disable transparent HTTP retries. Let sourcing's job scheduler own bounded
  delayed retries, so one scheduled attempt does not create hidden retry loops.
- For generated `no_capacity`/`domain_paused` and a final target 429, Octopus
  supplies `Retry-After` as rounded-up positive integer seconds. A final 429's
  value replaces the target's value with calculated next availability; it is
  not a reservation or guarantee of success.
- Other target responses can retain their own `Retry-After`, including an HTTP
  date. Accept both seconds and HTTP dates. Do not retry earlier than a valid
  indicated time; add jitter only after that lower bound. If the delay exceeds
  the job's lifetime, defer or expire the job instead of shortening the delay.
- If timing is absent or malformed, use the scheduler's bounded backoff policy.
  Keep its attempt/deadline limits explicit; Octopus supplies no client retry
  count or scheduling endpoint.
- A client timeout/disconnection does not cancel accepted Octopus work. A retry
  is a new request and can overlap the earlier one. There is no idempotency key,
  cancellation endpoint, or request-result lookup endpoint.

## Client pseudocode

Keep transport results separate from document parsing and scheduling. The names
below describe a suggested client interface, not a new Octopus wire schema.

```text
fetch_page(target_url, session = None, timeout = 120 seconds):
    headers = { "Authorization": "Bearer " + secret_token }
    if session is not None:
        headers["X-Octopus-Session"] = session  # "new" or a UUID
    response = http.get(
        base_url + "/v1/page",
        query = { "url": target_url },   # library encodes this once
        headers = headers,
        follow_redirects = false,
        automatic_retries = false,
        total_timeout = timeout
    )
    # Connection/read failures are client transport errors, not invented
    # Octopus results. Preserve headers if received before a read failure.
    metadata = parse_case_insensitive_headers(response.headers)
    require UUID metadata.request_id
    require metadata.session is absent or exactly one valid UUID
    require integer metadata.attempts in 0..3
    require metadata.result in documented_result_vocabulary
    # Missing/unknown/invalid metadata -> protocol error, never page success.
    body = read_bytes_with_limit(response, 16 MiB)
    return PageReply(
        status = response.status,
        headers = response.headers,
        body = body,
        session = metadata.session,
        request_id = metadata.request_id,
        result = metadata.result,
        attempts = metadata.attempts,
        retry_after = parse_seconds_or_http_date(response.headers)
    )

handle_reply(reply):
    record_diagnostics(reply)             # no token or raw body logging
    if reply.result == "ok" and reply.status is 2xx:
        return validate_and_parse_document(reply.body, reply.headers)
    if reply.result == "session_unavailable":
        return AbortAcquisition(reply)  # normal queue retry starts fresh
    if reply.result == "not_found":
        return ResourceUnavailable
    if reply.result == "redirect":
        return RedirectNeedsHandling(reply.headers["Location"] if present)
    if reply.result in { "bad_request", "client_error", "response_too_large" }:
        return FetchRejected(reply)       # retains diagnostic metadata
    if reply.result in { "challenge", "blocked" }:
        return BlockedDocument(reply)     # report/defer under job policy
    if reply.result in {
        "rate_limited", "server_error", "connection_error", "timeout",
        "no_capacity", "domain_paused", "shutting_down", "deadline_exceeded"
    }:
        return RetryCandidate(reply)      # scheduler enforces time/count bounds
    return ProtocolError                  # unexpected status/result combination
```

## Applying this in retailer sourcing

Sourcing's Octopus adapter captures status, headers, and bounded bytes before
classifying the reply. Only `ok` returns document text. Initial HTML failures
and flow-wide failures abort acquisition; individual asset failures are skipped.
Configured tokens bypass HTTP. Optional-token stores still attempt acquisition;
only exhausted optional discovery returns no token. See the
[sourcing setup](../services/retailer_sourcing/README.md). The pseudocode above
illustrates transport outcomes; the acquisition policy is defined in
[ADR 96](adr/0096-token-discovery-first-valid-source.md).

Preserve the originating sourcing command/correlation ID and local fetch ID
alongside `X-Octopus-Request-Id`, result, attempt count, status, elapsed time,
and retry timing. The Octopus ID is generated by the server; sending a local
ID does not replace it. Operators can use it to find the corresponding attempt
logs. Log only sanitized target URLs without query strings/userinfo, and never
log bearer tokens, raw document bodies, or secret headers.

Octopus owns upstream pacing. Existing sourcing sleeps and queue retries are
separate application behavior; assess them explicitly when implementing the
adapter. No sourcing behavior or client implementation is changed by this guide.

## Client acceptance checklist

Use a mock Octopus endpoint for response combinations and timing cases; use
Mahala for controlled end-to-end page fetching. Do not require live retailers
or credentials in client CI.

- Round-trip a target query containing `&`, `+`, percent escapes, and Unicode
  through exactly one outer `url` parameter; preserve the target query.
- Capture a successful byte body and all diagnostic fields. Decode `/gzip`
  once; handle compressed document artifacts separately with a size bound.
- Distinguish Octopus 401/`bad_request`/0 from target 401/`client_error`, and
  Octopus 503/`no_capacity` from target 503/`server_error`.
- Preserve target 404/410, 429, and 5xx bodies and classify them without treating
  HTTP 200/`challenge` or 200/`blocked` as a successfully downloaded document.
- Return a 3xx without a second HTTP call or token forwarding, including a
  relative `Location` whose final target base is unavailable.
- Honor seconds/date `Retry-After`, missing/malformed timing, and retry budget
  exhaustion without immediate or unbounded retry loops.
- Handle a retained 429 body with attempts 2 after a later failed attempt;
  attempt count must not be interpreted as the index of the returned body.
- Handle 502/`response_too_large`, a local read-size overflow, a client timeout,
  and a connection/read failure without manufacturing Octopus metadata.
- Reject missing/unknown result headers, invalid request IDs or attempt counts,
  and unexpected success status/result combinations as protocol errors.
- Verify new-session selection, UUID reuse, missing initial session metadata,
  malformed/duplicate headers, same-origin filtering, and session loss.
- Verify generic and sourcing timeouts are 120 and 360 seconds respectively
  and that timeout settings exceed the configured server budget and that transport retries
  and redirect following are disabled; use a simulated clock for timing tests.

Implementation references: [Octopus client](../lib/octopus_client/src/lib.rs),
[client tests](../lib/octopus_client/src/tests.rs),
[sourcing adapter](../services/retailer_sourcing/src/platform/octopus.rs), and
[session policy](adr/0095-token-acquisition-session-propagation.md).
