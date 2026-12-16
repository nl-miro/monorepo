//! Workflow steps.

pub mod prelude;

mod graphql;
mod html;
mod importable_offers;
mod offer_import;
mod request_initial_fill;
mod sitemap;

#[cfg(test)]
mod postgres_tests;

use self::graphql::_02_acquire_storefront_token::Handler as AcquireStorefrontTokenHandler;
use self::graphql::_04_product_catalog_ids::Handler as OfferCatalogIdsHandler;
use self::graphql::_06_offer_details::Handler as OfferDetailsHandler;
use self::graphql::_06_offer_details::PgStore as OfferDetailsPgStore;
use self::graphql::_08_extract_offer_details::Handler as ExtractGraphQlOfferDetailsHandler;
use self::graphql::_10_structuralize_offer_details::Handler as StructuralizeGraphQlOfferDetailsHandler;
use self::graphql::_12_prepare_offer_imports::Listener as PrepareOfferImportsListener;
use crate::platform::{Platform, bus::Bus};
use chrono::{DateTime, SubsecRound, Utc};

/// The acquisition instant recorded for an offer fetched at `instant`.
pub(crate) fn acquired_at(instant: DateTime<Utc>) -> DateTime<Utc> {
    instant.trunc_subsecs(6)
}

pub(crate) fn register_shopify_steps(bus: &mut Bus, platform: &Platform) {
    bus.handle(AcquireStorefrontTokenHandler {
        fetcher: platform.token_http.clone(),
    });
    bus.handle(OfferCatalogIdsHandler {
        fetcher: platform.graphql_http.clone(),
    });
    bus.handle(OfferDetailsHandler {
        clock: Utc::now,
        fetcher: platform.graphql_http.clone(),
        store: OfferDetailsPgStore::new(platform.db.clone(), platform.object_storage.clone()),
    });
    bus.handle(ExtractGraphQlOfferDetailsHandler {
        storage: platform.object_storage.clone(),
    });
    bus.handle(StructuralizeGraphQlOfferDetailsHandler {
        storage: platform.object_storage.clone(),
    });
    bus.listen(PrepareOfferImportsListener {
        pool: platform.db.clone(),
        storage: platform.object_storage.clone(),
    });
}
