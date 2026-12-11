# 97. Octopus v2 fetch transport

Status: Accepted. Partially supersedes ADRs 94, 95 and 96.

## Decision

Use the current Octopus v2 `/v1/fetch` JSON contract for token-discovery GETs
and all active initial-fill GraphQL queries (markets, catalogs and details).
Target status is separate from service status. Decode base64 bodies before
consumption, preserve repeated headers, and validate envelopes and request IDs.
Service errors are typed and never expose remote message text. No legacy fallback.

Octopus owns domain identity and cookie reuse. Remove client session selection;
retain same-origin token assets and first-valid-token traversal. Capacity,
challenge, configuration and protocol failures abort discovery; individual asset
fetch failures remain skippable. Target 429 also aborts discovery.

Keep the 360-second sourcing timeout, six-second GraphQL pacing and existing
queue retries. Retry-After remains diagnostic; no new scheduling or retry loop.
A separate GraphQL adapter preserves the specialized token-fetcher trait behavior.
Sitemap/HTML transport and dormant Nordic POST support are unchanged.

## Rollout

Configure storefront and GraphQL hosts in Octopus, then deploy this client against
the base64-only v2 API. No schema migration or retailer-library release is needed.
