//! Typed extraction of persisted initial-fill artifacts.
use retailer_sauce::shopify::raw::ShopifyGraphQlRawOfferDetails;
use retailers_anker::extracted::ExtractedOfferDetails;
use retailers_anker::prelude::{
    load_retailer_config,
    structuralize_offer_details_v2_for as retailers_anker_structuralize_offer_details_v2_for,
};
use retailers_minisforum::prelude::load_retailer_config as retailers_minisforum_load_retailer_config;
use retailers_minisforum::prelude::structuralize_offer_details_graphql_v1_for as retailers_minisforum_structuralize_offer_details_v2_for;
use retailers_ugreen::prelude::load_retailer_config as retailers_ugreen_load_retailer_config;
use retailers_ugreen::prelude::structuralize_offer_details_graphql_v1_for as retailers_ugreen_structuralize_offer_details_v2_for;
use serde_json::from_str;
use serde_json::to_string as serde_json_to_string;

use shared::retailer::RetailerCode;

use crate::{Document, ExtractorError};

/// Parse the retailer-owned raw model and serialize its grouped extracted model.
/// Market context is retained; recorded pages remain in the raw artifact.
/// The brand whose inventory holds the retailer's storefront owns its model.
pub fn extract_v2_for(code: RetailerCode, json: &str) -> Result<String, ExtractorError> {
    let Some(cfg) = load_retailer_config(code)
        .or_else(|| retailers_minisforum_load_retailer_config(code))
        .or_else(|| retailers_ugreen_load_retailer_config(code))
    else {
        return Err(ExtractorError::NoV2Extractor(code));
    };

    if !cfg.supports_graphql() {
        return Err(ExtractorError::GraphQlUnsupported(code));
    }

    let raw = from_str::<ShopifyGraphQlRawOfferDetails>(json)
        .map_err(ExtractorError::decode(Document::RawArtifact))?;
    let extracted = ExtractedOfferDetails::try_from_raw(code, raw)?;
    serde_json_to_string(&extracted).map_err(ExtractorError::encode(Document::Extracted))
}

/// Structuralize a retailer's v2 extracted model into the shared Shopify
/// document, serialized as JSON. The brand whose inventory holds the
/// retailer's storefront owns the step.
pub fn structuralize_v2_for(code: RetailerCode, json: &str) -> Result<String, ExtractorError> {
    retailers_anker_structuralize_offer_details_v2_for(code, json)
        .or_else(|| retailers_minisforum_structuralize_offer_details_v2_for(code, json))
        .or_else(|| retailers_ugreen_structuralize_offer_details_v2_for(code, json))
        .map(|result| result.map_err(ExtractorError::from))
        .unwrap_or_else(|| Err(ExtractorError::NoV2Structuralizer(code)))
}

#[cfg(test)]
use retailer_sauce::shopify::ids::ShopifyProductId;
#[cfg(test)]
use serde_json::Value as SerdeJsonValue;

#[cfg(test)]
mod tests {
    use serde_json::from_str as serde_json_from_str;

    use super::*;
    use serde_json::{Value, json};

    // Product fixtures come from each published retailer crate v0.1.0,
    // src/<retailer>/offer_details/v2/fixtures/product.json.
    #[test]
    fn parses_each_family_and_preserves_market_context() {
        for (code, product) in [
            (
                RetailerCode::MinisForumAu,
                include_str!("../tests/fixtures/v2/minisforumau.json"),
            ),
            (
                RetailerCode::MinisForumKr,
                include_str!("../tests/fixtures/v2/minisforumau.json"),
            ),
            (
                RetailerCode::UgreenCa,
                include_str!("../tests/fixtures/v2/ugreenca.json"),
            ),
        ] {
            let product: Value = serde_json_from_str(product).unwrap();
            let source = json!({"schema_version":2,"context":{"country":"CA","language":"FR","currency":"CAD"}, "acquired_at":"2026-11-12T00:00:00Z", "product": product, "pages": []});
            let output: Value =
                serde_json_from_str(&extract_v2_for(code, &source.to_string()).unwrap()).unwrap();
            assert_extracted_contract(&output, &source);
            let mut source = source;
            source["schema_version"] = json!(2);
            source["context"] = json!({"country":"AU","language":"EN","currency":"AUD"});
            let output: Value =
                serde_json_from_str(&extract_v2_for(code, &source.to_string()).unwrap()).unwrap();
            assert_extracted_contract(&output, &source);
            source["product"]["unexpected_field"] = json!(true);
            assert!(extract_v2_for(code, &source.to_string()).is_err());
        }
    }

    #[test]
    fn all_brands_require_acquisition_time_and_context() {
        for (code, fixture) in [
            (
                RetailerCode::AnkerAu,
                include_str!("../tests/fixtures/v2/ankerau.json"),
            ),
            (
                RetailerCode::MinisForumAu,
                include_str!("../tests/fixtures/v2/minisforumau.json"),
            ),
            (
                RetailerCode::UgreenCa,
                include_str!("../tests/fixtures/v2/ugreenca.json"),
            ),
        ] {
            let product: Value = serde_json_from_str(fixture).unwrap();
            let source = json!({"schema_version":2,"acquired_at":"2026-11-12T09:10:11Z",
                "context":{"country":"CA","language":"EN","currency":"CAD"},"product":product,"pages":[]});
            assert!(extract_v2_for(code, &source.to_string()).is_ok());
            for null in [false, true] {
                let mut changed = source.clone();
                if null {
                    changed["context"] = Value::Null;
                } else {
                    changed.as_object_mut().unwrap().remove("context");
                }
                changed["schema_version"] = json!(1);
                assert!(
                    retailer_sauce::error::Chain(
                        &extract_v2_for(code, &changed.to_string()).unwrap_err()
                    )
                    .to_string()
                    .contains("context")
                );
            }
            for value in [json!(123), json!("yesterday")] {
                let mut changed = source.clone();
                changed["acquired_at"] = value;
                assert!(extract_v2_for(code, &changed.to_string()).is_err());
            }
        }
    }
}

#[cfg(test)]
mod anker_tests {
    use retailer_sauce::retailers::config::offer_details::SourcingStrategy;
    use retailers_anker::prelude::load_retailer_config;
    use serde_json::from_str as serde_json_from_str2;

    use super::*;
    use serde_json::{Value, json};
    #[test]
    fn all_anker_shopify_graphql_storefronts_use_the_shared_extracted_model() {
        let product: Value =
            serde_json_from_str2(include_str!("../tests_fixtures/ankerau_product.json")).unwrap();
        let source = json!({"schema_version":2,"context":{"country":"CA","language":"FR","currency":"CAD"},"acquired_at":"2026-11-12T00:00:00Z","product":product,"pages":[]});
        let mut count = 0;
        for code in RetailerCode::ALL {
            if load_retailer_config(code)
                .is_none_or(|config| !matches!(config.strategy(), SourcingStrategy::GraphQl { .. }))
            {
                continue;
            }
            count += 1;
            let output: Value =
                serde_json_from_str2(&extract_v2_for(code, &source.to_string()).unwrap()).unwrap();
            assert_extracted_contract(&output, &source);
        }
        // Australia, Canada and Italy use GraphQL; Korea uses Cafe24.
        assert_eq!(count, 17);
    }
}

#[cfg(test)]
pub(crate) fn assert_extracted_contract(output: &SerdeJsonValue, source: &SerdeJsonValue) {
    let product_id = ShopifyProductId::from_gid(source["product"]["id"].as_str().unwrap()).unwrap();
    let product_ids = output["product"]["identifiers"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|identifier| identifier.get("ShopifyProductId"))
        .map(|id| id.as_u64().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(product_ids, vec![product_id.id()]);
    assert_eq!(
        output["product"]["content"]["title"],
        source["product"]["title"]
    );
    assert_eq!(output["context"], source["context"]);
    assert_eq!(output["acquired_at"], source["acquired_at"]);
    assert!(output.get("pages").is_none());
    assert!(output.get("schema_version").is_none());
    assert!(output["product"].get("price_range").is_none());
    assert_eq!(
        output["product"]["variants"].as_array().unwrap().len(),
        source["product"]["variants"]["edges"]
            .as_array()
            .unwrap()
            .len()
    );
    let images = output["images"].as_object().unwrap();
    for (key, image) in images {
        assert_eq!(key, &image["id"].as_u64().unwrap().to_string());
    }
    for id in output["product"]["content"]["images"].as_array().unwrap() {
        assert!(images.contains_key(&id.as_u64().unwrap().to_string()));
    }
}
