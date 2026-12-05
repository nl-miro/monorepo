# 94. Storefront token acquisition through Octopus

Status: Accepted.

## Context

`AcquireStorefrontToken` discovers a public Shopify Storefront token. It
fetches the storefront page, then script assets from the storefront host,
Anker asset origins and `cdn.shopify.com`. Those GETs rotated through a
hardcoded `TOKEN_ACQUISITION_PROXIES` list in `src/platform/http.rs`, with the
proxy credentials stored in source. Each pool in sourcing repeated its own
proxy selection, headers and failure handling.

Octopus is a separate service that fetches approved HTTP(S) URLs through
configured proxies. It owns proxy selection, browser headers, cookies,
sessions, pacing and internal retries behind `GET /v1/page?url=…`. It returns
the target's status and body bytes, plus a request ID, a result
classification and an attempt count.

## Decision

- Add `lib/octopus_client`, a transport-only blocking client for `/v1/page`.
  It sends one request per call with a bearer token and a 120-second deadline,
  above Octopus's 90-second budget. It never follows redirects or retries.
  It bounds bodies at 16 MiB. It treats missing or invalid metadata, or a
  result that does not match the status, as a protocol error. It exposes the
  status, headers, bytes, request ID, result, attempts and `Retry-After`. The
  application decides what counts as success and when to retry.
- Storefront token acquisition fetches through Octopus only. The
  token-acquisition proxy list and its client constructor are removed. Only an
  `ok` reply with a 2xx status is a page. Every other result fails the command
  with its Octopus diagnostics, and normal queue retries apply.
- `OCTOPUS_URL` (an origin) and `OCTOPUS_TOKEN` are required when
  `DATABASE_URL` is set. They are validated at startup like object storage
  configuration. There is no fallback to direct proxies.
- The GraphQL catalog, offer-details and sitemap pools keep their proxy
  rotation ([ADR 45](0045-hardcoded-offer-proxies.md)). Octopus serves GET only,
  so it cannot carry Storefront GraphQL POSTs.

## Consequences

- Octopus operators must approve every storefront origin and every script
  origin that discovery reads. An unapproved origin fails acquisition with
  `bad_request`.
- Token acquisition no longer applies sourcing's own User-Agent or proxy
  rotation. Its diagnostics name the Octopus request ID for cross-service log
  lookup instead of a proxy route.
- `Retry-After` is reported in failures but not yet used for scheduling,
  because queue retries have no per-error delay.
