# 96. First valid token source and resilient asset discovery

Status: Accepted. Partially supersedes ADRs 82 and 95.

## Decision

Check configured tokens, then inline scripts in document order, then eligible
external scripts in stable priority order. Return the first valid market-specific
token and stop downloading. Preserve conflict validation within a single script;
do not compare tokens with sources after the winning script.

Skip malformed URLs, download failures, unfollowed redirects, target errors and
unparseable scripts. Never parse unsuccessful response bodies. Capacity exhaustion,
rate limits, challenge/block responses, session loss, domain pauses, shutdown and
protocol/configuration failures abort the flow through the existing queue retry path.
Required-token exhaustion fails; optional-token exhaustion returns no token, even
when some individual sources failed. Initial HTML fetch failures remain fatal.

Sourcing prioritizes Anker `_next/static/chunks/pages/_app-*.js` bundles and
Ugreen NAS AU/UK JavaScript basenames containing `countdown`. Other scripts retain
HTML order. Same-origin filtering and sequential pinned requests remain unchanged.
There is no persistent source cache, new retry loop, or additional asset crawling.

The shared library exposes default HTTP priority/diagnostic hooks and a typed
`TokenFlowAborted` error. Sourcing logs retailer, sanitized source URL, source kind,
inline position and available Octopus identifiers when discovery succeeds. It logs
skipped sources and exhaustion counts without tokens, queries or script bodies.

## Validation

Library tests cover ordering, inline and external early stops, skipped fetch/parse
failures, origin filtering, deduplication, fatal failures and optional exhaustion.
Sourcing tests cover Octopus result classification and retailer-specific ranking.
