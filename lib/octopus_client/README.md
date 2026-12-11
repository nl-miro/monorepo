# octopus_client

Blocking transport for Octopus v2 `POST /v1/fetch`. Call from a blocking
worker with a Tokio runtime handle. `fetch_page(url)` requests a target GET;
`fetch_graphql(url, headers, body)` sends a serialized read-only GraphQL query
as the request envelope's body string. Octopus validates query-only operations.

The Octopus origin accepts HTTP(S), without credentials, path, query or fragment.
Targets require HTTPS without credentials. Bearer authentication belongs to the
outer request; target headers are encoded inside JSON. No redirects, retries,
proxy selection or session selection are performed by this client.

HTTP 200 contains a target response, including target errors and redirects.
`PageReply` exposes target status, duplicate-preserving headers, decoded bytes,
request ID and target Retry-After. `is_success()` checks target 2xx.
Service failures return `FetchError::Service` with a typed code, Octopus status,
request ID and outer Retry-After. Remote error messages are not surfaced.

Both request IDs must be matching UUIDs. Invalid envelopes, codes, headers,
statuses and encodings fail closed. Bodies are always standard padded base64;
the JSON envelope is limited to 24 MiB and decoded body to 16 MiB. Bytes are
already decompressed by Octopus and are not decompressed again.

The default caller deadline remains 120 seconds; `with_timeout` overrides it.
Octopus has no server-side deadline. Sourcing uses 360 seconds.
`make ci` runs local mock-server tests without a live Octopus or credentials.
