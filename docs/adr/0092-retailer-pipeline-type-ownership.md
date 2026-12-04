# 92. Retailer pipeline types belong to retailer_sauce

Status: Accepted

## Context

Sitemap and offer-detail contracts describe retailer integrations. Keeping them
in `shared` makes that lower-level crate depend on HTML extraction and separates
integration contracts from their owner. `retailer_sauce` already depends on
`shared` for retailer codes and link kinds.

## Decision

Move `SitemapConfig`, `NormalizedData`, `StructuralizedData`, and
`OfferDetailsConfig` unchanged into a private pipeline module in `retailer_sauce`.
Export them at the crate root and in its prelude. Preserve the existing
`retailer_sauce::extraction::StructuralizedData` alias.

Remove their definitions and exports from `shared`; move its `html-extractor`
dependency to `retailer_sauce`. `RetailerCode` and `LinkKind` stay in `shared`.
Update all active retailer crates, the extraction facade, and sourcing callers
together. This supersedes the pipeline-type ownership portion of ADR 46;
its other decisions remain in effect.

## Consequences

Consumers must update Rust import paths. There is one definition of each type,
no reverse dependency from `shared`, and no compatibility exports there.
Sitemap settings, callback signatures, optional document semantics, and pipeline
behavior remain unchanged. This does not add support for unfinished retailers.
