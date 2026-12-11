# 95. Token-acquisition session propagation

Status: Accepted. Partially supersedes ADR 94.

## Decision

Only storefront-token acquisition requests `X-Octopus-Session: new` for HTML,
then reuses its returned UUID on sequential same-origin asset GETs. Each command
execution owns its session state. Missing HTML session headers retain unpinned
compatibility. Assets on different origins are skipped before transport.

The transport validates optional session metadata and recognizes
`session_unavailable`. Existing failures and queue retries are retained; no
immediate restarts, short capacity retries, or new fallback configuration are
introduced. Sitemap, offer-page and GraphQL traffic are unaffected.

A backward-compatible `Http::allows_token_asset` hook in retailer_sauce lets
sourcing filter assets without copying the discovery parser. Other library
callers retain the existing default policy. The library patch must be published
and consumed before this sourcing change can ship. Octopus Part A deploys first.

## Consequences

CDN-only tokens may no longer be discovered. Configured credentials and tokenless
flows still bypass HTTP. Existing token parsing and asset traversal remain intact.
