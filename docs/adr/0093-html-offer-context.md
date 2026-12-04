# 93. Requested and observed context for HTML offers

Status: Accepted

## Decision

New sitemap/HTML fills snapshot distinct optional-country/language pairs from
retailer inventory into discovery commands. Discovery assigns UUID v5 offer
identities within the consolidated sitemap ID, using retailer, URL, country and
language as a JSON tuple. Each context gets its own artifacts. Historical
context-free discovery commands retain their existing behavior.

RequestedContext expresses intent; optional MarketContext records verified page
evidence. Request adapters belong to the retailer crates and are dispatched by
retailer_data_extractor. Initial support covers Anker AU/Italy/Korea, Minisforum
Korea and Ugreen NAS AU, each with one distinct market/language pair. Their
existing localized storefront URL selects the request. New multi-market
storefronts require adapters; unsupported contexts fail before HTTP.

Page language/region tags do not establish the selected commerce country.
The shared HTML resolver accepts page language metadata, explicit literal
Shopify country/locale/active-currency assignments, and product currency metadata
or JSON-LD. It rejects contradictory evidence or conflicts with request
expectations before storage. Incomplete evidence yields no MarketContext;
configuration, hostnames, shipping markets and language regions never supply
missing observed values. This conservative policy allows non-Shopify pages to
remain context-unknown until retailer-owned evidence support exists.

Nullable JSONB context columns accompany raw-offer metadata; raw bytes remain
unchanged. Both contexts travel through HTML events and commands into immutable
export sources. Raw-row reprocessing only recovers contexts when the stored
artifact reference exactly matches the pinned object. Export checks actual
localization and price currency against verified context, or available request
expectations. No context is retroactively inferred for old rows.

## Deployment and verification

Apply the nullable migration and deploy compatible consumers before producing
contextual commands. Do not backfill old rows or fan out historical commands.
Tests cover legacy absence, locale aliases, deterministic identities, request
selection, evidence conflicts, persistence and export validation. Retailer adapter
contract tests use synthetic HTML; they do not prove live storefront behavior.
