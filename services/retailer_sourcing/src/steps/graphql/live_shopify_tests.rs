//! Explicit live smoke test: acquire a public token, read the whole catalog, store one complete product.
use super::_02_acquire_storefront_token::AcquireStorefrontToken;
use super::_02_acquire_storefront_token::Handler as AcquireStorefrontTokenHandler;
use super::{_04_product_catalog_ids as catalog, _06_offer_details as details};
use crate::platform::object_storage::OfferStorageMetadata;
use crate::platform::octopus::GraphqlHttp;
use crate::platform::octopus::OctopusHttp;
use crate::platform::{bus::Handle, object_storage::ObjectStorage};
use catalog::FetchOfferCatalogIdentifiers;
use catalog::Handler as CatalogHandler;
use chrono::Utc;
use details::BUCKET;
use details::Handler as OfferDetailsHandler;
use details::{RawGraphQlOffer, RetrieveOfferDetailsUsingGraphQl, SourceType, Store, StoreError};
use retailer_data_extractor::load_retailer_config;
use serde_json::Value;
use serde_json::from_str;
use shared::retailer::RetailerCode;
use std::collections::HashSet;
use std::env::var;
use tokio::runtime::Runtime;
use uuid::Uuid;

#[test]
#[ignore = "requires live network, OBJECT_STORAGE_URL/TOKEN and OCTOPUS_URL/TOKEN; run make test-initial-fill-live"]
fn anker_au_token_catalog_and_one_complete_offer() {
    run(RetailerCode::AnkerAu);
}

#[test]
#[ignore = "requires live network, OBJECT_STORAGE_URL/TOKEN and OCTOPUS_URL/TOKEN; run make test-initial-fill-live"]
fn anker_ca_english_token_catalog_and_one_complete_offer() {
    run(RetailerCode::AnkerCa);
}

#[test]
#[ignore = "requires live network, OBJECT_STORAGE_URL/TOKEN and OCTOPUS_URL/TOKEN; run make test-initial-fill-live"]
fn remaining_anker_markets_catalog_and_one_complete_offer() {
    for rc in RetailerCode::ALL {
        if !matches!(rc, RetailerCode::AnkerAu | RetailerCode::AnkerCa)
            && load_retailer_config(rc).is_ok()
        {
            run(rc);
        }
    }
}

fn run(rc: RetailerCode) {
    assert_eq!(
        var("INITIAL_FILL_LIVE").as_deref(),
        Ok("1"),
        "set INITIAL_FILL_LIVE=1 explicitly"
    );
    let runtime = Runtime::new().unwrap();
    let objects = ObjectStorage::from_env(runtime.handle().clone()).unwrap();
    let config = load_retailer_config(rc).unwrap();
    let command = if config.requires_token() {
        let event = AcquireStorefrontTokenHandler {
            fetcher: OctopusHttp::from_env(runtime.handle().clone()).unwrap(),
        }
        .handle(AcquireStorefrontToken {
            rc,
            url: config.storefront_url().into(),
        })
        .unwrap()
        .remove(0);
        let fetch_offer_catalog_identifiers = FetchOfferCatalogIdentifiers {
            rc,
            context: Some(config.initial_fill_contexts().unwrap().remove(0)),
            storefront_token: event.storefront_token,
        };

        fetch_offer_catalog_identifiers
    } else {
        let fetch_offer_catalog_identifiers = FetchOfferCatalogIdentifiers {
            context: None,
            rc,
            storefront_token: None,
        };

        fetch_offer_catalog_identifiers
    };
    let http = GraphqlHttp(OctopusHttp::from_env(runtime.handle().clone()).unwrap());
    let handler = CatalogHandler {
        fetcher: http.clone(),
    };
    let mut events = handler.handle(command).unwrap();
    assert_eq!(events.len(), 1);
    let batch = events.remove(0);
    assert!(!batch.product_ids.is_empty());
    let unique: HashSet<_> = batch.product_ids.iter().collect();
    assert_eq!(unique.len(), batch.product_ids.len());
    let command = RetrieveOfferDetailsUsingGraphQl {
        offer_id: Uuid::now_v7(),
        rc,
        context: batch.context,
        storefront_token: batch.storefront_token,
        source: SourceType::GraphQl {
            product_id: batch.product_ids[0].clone(),
        },
        expected_version: None,
    };
    let event = OfferDetailsHandler {
        clock: Utc::now,
        fetcher: http,
        store: ObjectsOnly(objects.clone()),
    }
    .handle(command)
    .unwrap()
    .remove(0);
    let artifact = objects.get_offer(BUCKET, &event.storage).unwrap();
    let artifact: Value = from_str(&artifact).unwrap();
    assert_eq!(artifact["schema_version"], 1);
    assert!(!artifact["pages"].as_array().unwrap().is_empty());
}

/// Stores only the artifact; this smoke test runs without a database.
struct ObjectsOnly(ObjectStorage);

impl Store for ObjectsOnly {
    fn store(&self, raw: &RawGraphQlOffer) -> Result<OfferStorageMetadata, StoreError> {
        let stored = self.0.create_offer(BUCKET, &raw.body, raw.acquired_at)?;

        Ok(stored)
    }
}
