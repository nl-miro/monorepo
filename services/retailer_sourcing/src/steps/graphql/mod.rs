//! Shopify GraphQL workflow steps.

#[path = "02_acquire_storefront_token/mod.rs"]
pub(super) mod _02_acquire_storefront_token;
#[path = "04_product_catalog_ids/mod.rs"]
pub(super) mod _04_product_catalog_ids;
#[path = "06_offer_details/mod.rs"]
pub(super) mod _06_offer_details;
#[path = "08_extract_offer_details/mod.rs"]
pub(super) mod _08_extract_offer_details;
#[path = "10_structuralize_offer_details/mod.rs"]
pub(super) mod _10_structuralize_offer_details;
#[path = "12_prepare_offer_imports/mod.rs"]
pub(super) mod _12_prepare_offer_imports;

#[cfg(test)]
mod live_shopify_tests;
#[cfg(test)]
pub(super) mod tests;
