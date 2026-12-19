//! Project the nested v2 Shopify artifact onto the existing offers import contract.

use super::{ConversionError, OfferImport, Variation, VariationIdentifiers};
use chrono::{DateTime, Utc};
use retailer_sauce::prelude::{
    Availability, ExternalIdentifiers, Gtin, Localization, Observation, ShopifyProductGid,
    ShopifyProductVariationGid, Sku, StructuralizedContent, TargetMarket, source_locale,
};
use retailer_sauce::shopify::extracted::prelude::Pricing;

use serde_json::{from_str, json};
use shared::retailer::RetailerCode;
use std::collections::HashSet;

use crate::platform::logging::DECISIONS_TARGET;
use retailer_sauce::ExternalIdentifier;
use retailer_sauce::shopify::structuralized::ShopifyDocument;
use tracing::info;

/// Offers identifies a listing by retailer and URL and requires a known price.
///
/// Check the shared product timestamp against storage before skipping any offers.
pub(crate) fn shopify_imports(
    body: &str,
    rc: RetailerCode,
    acquired_at: DateTime<Utc>,
) -> Result<Vec<(u64, OfferImport)>, ConversionError> {
    let document: ShopifyDocument = from_str(body)?;
    let product = document.product();
    if product.timeline().acquired_at() != acquired_at {
        return Err(ConversionError::TimelineMismatch);
    }
    if document.rc() != rc {
        let error = ConversionError::Invalid {
            reason: "Shopify retailer differs from event".into(),
        };

        return Err(error);
    }
    let content = product.content();
    let mut imports = Vec::new();
    let mut urls = HashSet::new();
    for (index, item) in document.offers().iter().enumerate() {
        let variant = item
            .identifiers()
            .iter()
            .find_map(|identifier| match identifier {
                ExternalIdentifier::ShopifyProductVariantId(id) => Some(*id),
                _ => None,
            });
        let Some(url) = item.content().url() else {
            info!(target: DECISIONS_TARGET, decision = "skip_offer_import",
                reason = "missing_url", retailer_code = ?rc, offer_index = index,
                variant_id = variant.map(|id| id.id()), "offer import skipped because its URL is absent");
            continue;
        };
        let (price, was_price) = match item.pricing().clone() {
            Pricing::Unknown => continue,
            Pricing::Standard(price) => (price, None),
            Pricing::Discounted(price, was) => (price, Some(was)),
        };
        if !urls.insert(url) {
            let error = ConversionError::DuplicateUrl { index };

            return Err(error);
        }
        let variant = variant.ok_or_else(|| ConversionError::Invalid {
            reason: format!("missing Shopify variant ID for {url}"),
        })?;
        let mut images = Vec::new();
        for id in content
            .featured_image()
            .into_iter()
            .chain(content.images().iter().copied())
        {
            let image = document
                .images()
                .get(&id.id().to_string())
                .ok_or(ConversionError::MissingImage { id: id.id() })?;
            images.push(image.url());
        }
        let mut external = ExternalIdentifiers {
            shopify_product_variation_gid: Some(ShopifyProductVariationGid {
                value: variant.gid(),
            }),
            ..Default::default()
        };
        let mut sku = None;
        let mut gtin = None;
        for identifier in product.identifiers().iter().chain(item.identifiers()) {
            match identifier {
                ExternalIdentifier::ShopifyProductId(id) => {
                    external.shopify_product_gid = Some(ShopifyProductGid { value: id.gid() })
                }
                ExternalIdentifier::ShopifyHandle(handle) => {
                    external.shopify_handle = Some(handle.clone())
                }
                ExternalIdentifier::Sku(value) if !value.is_empty() => {
                    sku = Some(Sku::try_from(value.clone()).map_err(|error| {
                        ConversionError::Invalid {
                            reason: error.to_string(),
                        }
                    })?)
                }
                ExternalIdentifier::Gtin(value) if !value.is_empty() => {
                    gtin = Some(Gtin::try_from(value.clone()).map_err(|error| {
                        ConversionError::Invalid {
                            reason: error.to_string(),
                        }
                    })?)
                }
                _ => {}
            }
        }
        let language = resolve_language(content.language())?;
        let variation = Variation {
            title: content.title().to_owned(),
            url: url.to_owned(),
            images: json!(images),
            identifiers: VariationIdentifiers {
                gtin,
                sku,
                external,
            },
            price: Some(price),
            was_price: Observation::Observed(was_price),
            availability: Observation::Observed(Some(if item.flags().available_for_sale() {
                Availability::Available
            } else {
                Availability::Unavailable
            })),
            item_condition: Observation::Missing,
            content: Some(StructuralizedContent {
                description: Some(content.description().to_owned()),
            }),
            localization: Localization {
                target_market: Some(TargetMarket::Country {
                    code: document.market(),
                }),
                language: Some(language),
            },
        };

        if let Some(payload) = variation.import(rc, acquired_at, index)? {
            imports.push((variant.id(), payload));
        }
    }

    Ok(imports)
}

fn resolve_language(language: &str) -> Result<String, ConversionError> {
    let normalized = language.replace('_', "-");
    let locale = source_locale(&normalized).map_err(|reason| {
        let error = ConversionError::Invalid {
            reason: reason.to_string(),
        };

        error
    })?;

    Ok(locale.canonical)
}

#[cfg(test)]
mod tests {
    use super::*;
    use retailer_sauce::shopify::extracted::prelude::ExtractedOfferDetails;
    use retailer_sauce::shopify::raw::ShopifyGraphQlRawOfferDetails;
    use serde_json::{Value, from_str, from_value, json, to_value};
    use shared::prelude::RetailerCode;

    fn document() -> ShopifyDocument {
        let product: Value = from_str(include_str!(
            "../../../../../tests/fixtures/anker/ankerau_product.json"
        ))
        .unwrap();
        let raw: ShopifyGraphQlRawOfferDetails = from_value(json!({
            "schema_version": 2,
            "context": {"country": "AU", "language": "EN", "currency": "AUD"},
            "acquired_at": "2026-11-12T00:00:00Z",
            "product": product,
            "pages": []
        }))
        .unwrap();
        let extracted = ExtractedOfferDetails::try_from_raw(RetailerCode::AnkerAu, raw).unwrap();

        ShopifyDocument::try_from(&extracted).unwrap()
    }

    fn imports(doc: &ShopifyDocument) -> Result<Vec<(u64, OfferImport)>, ConversionError> {
        shopify_imports(
            &to_value(doc).unwrap().to_string(),
            doc.rc(),
            doc.product().timeline().acquired_at(),
        )
    }

    #[test]
    fn priced_offers_use_the_offers_command_contract() {
        let doc = document();
        let entries = imports(&doc).unwrap();
        assert!(!entries.is_empty());
        for (id, payload) in entries {
            let value = to_value(payload).unwrap();
            assert_eq!(
                value["external_identifiers"]["shopify_product_variation_gid"],
                format!("gid://shopify/ProductVariant/{id}")
            );
            assert!(value["price"].is_object());
            assert!(value.get("item_condition").is_none());
        }
    }

    #[test]
    fn skips_unpriced_and_unlisted_offers_but_checks_source_time() {
        for (key, value) in [("pricing", json!("Unknown")), ("content", Value::Null)] {
            let mut encoded = to_value(document()).unwrap();
            for offer in encoded["offers"].as_array_mut().unwrap() {
                if key == "content" {
                    offer["content"]["url"] = Value::Null;
                } else {
                    offer[key] = value.clone();
                }
            }
            let doc: ShopifyDocument = from_value(encoded.clone()).unwrap();
            assert!(imports(&doc).unwrap().is_empty());
            assert!(matches!(
                shopify_imports(&encoded.to_string(), doc.rc(), DateTime::UNIX_EPOCH),
                Err(ConversionError::TimelineMismatch)
            ));
        }
    }

    #[test]
    fn discounted_unavailable_offer_is_exported_once_and_duplicate_urls_fail() {
        let mut encoded = to_value(document()).unwrap();
        let mut offer = encoded["offers"][0].clone();
        let price = json!({"amount":1200,"currency":"AUD"});
        let comparison = json!({"amount":1500,"currency":"AUD"});
        offer["pricing"] = json!({"Discounted":[price,comparison]});
        offer["flags"]["available_for_sale"] = json!(false);
        encoded["offers"] = json!([offer]);
        let doc = from_value(encoded.clone()).unwrap();
        let entries = imports(&doc).unwrap();
        assert_eq!(entries.len(), 1);
        let payload = to_value(&entries[0].1).unwrap();
        assert_eq!(payload["price"], price);
        assert_eq!(payload["was_price"], comparison);
        assert_eq!(payload["availability"], "unavailable");

        encoded["offers"] = json!([offer, offer]);
        let doc = from_value(encoded).unwrap();
        assert!(matches!(
            imports(&doc),
            Err(ConversionError::DuplicateUrl { index: 1 })
        ));
    }

    #[test]
    fn rejects_missing_variant_id() {
        let mut encoded = to_value(document()).unwrap();
        for offer in encoded["offers"].as_array_mut().unwrap() {
            offer["identifiers"] = json!([]);
        }
        let doc = from_value(encoded).unwrap();
        assert!(
            imports(&doc)
                .unwrap_err()
                .to_string()
                .contains("missing Shopify variant ID")
        );
    }
}
