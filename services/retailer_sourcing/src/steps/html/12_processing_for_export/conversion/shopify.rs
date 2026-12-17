//! Project the nested v2 Shopify artifact onto the existing offers import contract.

use super::{ConversionError, Variation, VariationIdentifiers};
use chrono::{DateTime, Utc};
use retailer_sauce::contracts::services::offers::import_offers::OfferImport;
use retailer_sauce::prelude::{
    Availability, ExternalIdentifiers, Gtin, Localization, Observation, ShopifyHandle,
    ShopifyProductGid, ShopifyProductVariationGid, Sku, StructuralizedContent, TargetMarket,
    source_locale,
};
use retailer_sauce::shopify::extracted::prelude::Pricing;
use serde::Deserialize;
use serde_json::{from_str, json};
use shared::retailer::RetailerCode;
use std::collections::{HashMap, HashSet};

#[derive(Deserialize)]
struct Document {
    images: HashMap<u64, Image>,
    variations: Vec<ShopifyVariation>,
}

impl Document {
    fn validate_acquisition_times(
        &self,
        acquired_at: DateTime<Utc>,
    ) -> Result<(), ConversionError> {
        for (index, variation) in self.variations.iter().enumerate() {
            if variation.timeline.acquired_at != acquired_at {
                let error = ConversionError::TimelineMismatch { index };

                return Err(error);
            }
        }

        Ok(())
    }
}

#[derive(Deserialize)]
struct Image {
    url: String,
}

#[derive(Deserialize)]
struct ShopifyVariation {
    timeline: Timeline,
    market: String,
    content: Content,
    identifiers: Identifiers,
    flags: Flags,
    pricing: Pricing,
}

#[derive(Deserialize)]
struct Timeline {
    acquired_at: DateTime<Utc>,
}

#[derive(Deserialize)]
struct Flags {
    available_for_sale: bool,
}

#[derive(Deserialize)]
struct Content {
    url: Option<String>,
    title: String,
    description: String,
    language: String,
    images: Vec<u64>,
    featured_image: Option<u64>,
}

#[derive(Deserialize)]
struct Identifiers {
    id: u64,
    product_id: u64,
    handle: ShopifyHandle,
    sku: Option<Sku>,
    barcode: Option<Gtin>,
}

/// Offers identifies a listing by retailer and URL and requires a known price.
///
/// `acquired_at` comes from the storage metadata, which is authoritative: any variation that
/// disagrees fails the whole batch, even one that would be skipped.
pub(crate) fn shopify_imports(
    body: &str,
    rc: RetailerCode,
    acquired_at: DateTime<Utc>,
) -> Result<Vec<(u64, OfferImport)>, ConversionError> {
    let document: Document = from_str(body)?;
    document.validate_acquisition_times(acquired_at)?;

    let mut imports = Vec::new();
    let mut urls = HashSet::new();
    for (index, item) in document.variations.into_iter().enumerate() {
        let Some(url) = item.content.url else {
            continue;
        };

        let (price, was_price) = match item.pricing {
            Pricing::Unknown => continue,
            Pricing::Standard(price) => (Some(price), None),
            Pricing::Discounted(price, was) => (Some(price), Some(was)),
        };

        if !urls.insert(url.clone()) {
            {
                let duplicate_url = ConversionError::DuplicateUrl { index };

                return Err(duplicate_url);
            };
        }

        let mut images = Vec::new();

        if let Some(id) = item.content.featured_image {
            let featured_image = resolve_image_url(&document.images, id)?;
            images.push(featured_image);
        }

        for id in item.content.images {
            let image = resolve_image_url(&document.images, id)?;
            images.push(image);
        }

        let ids = item.identifiers;
        let country = resolve_country(&item.market)?;
        let language = resolve_language(&item.content.language)?;

        let variation = Variation {
            title: item.content.title,
            url,
            images: json!(images),
            identifiers: VariationIdentifiers {
                gtin: ids.barcode.filter(|v| !v.value.is_empty()),
                sku: ids.sku.filter(|v| !v.value.is_empty()),
                external: ExternalIdentifiers {
                    shopify_product_gid: Some(ShopifyProductGid {
                        value: format!("gid://shopify/Product/{}", ids.product_id),
                    }),
                    shopify_product_variation_gid: Some(ShopifyProductVariationGid {
                        value: format!("gid://shopify/ProductVariant/{}", ids.id),
                    }),
                    shopify_handle: Some(ids.handle),
                },
            },
            price: price,
            was_price: Observation::Observed(was_price),
            availability: Observation::Observed(Some(if item.flags.available_for_sale {
                Availability::Available
            } else {
                Availability::Unavailable
            })),
            item_condition: Observation::Missing,
            content: Some(StructuralizedContent {
                description: Some(item.content.description),
            }),
            localization: Localization {
                target_market: Some(country),
                language: Some(language),
            },
        };

        if let Some(payload) = variation.import(rc, acquired_at, index)? {
            imports.push((ids.id, payload));
        }
    }

    Ok(imports)
}

fn resolve_image_url(images: &HashMap<u64, Image>, id: u64) -> Result<&str, ConversionError> {
    let Some(image) = images.get(&id) else {
        let error = ConversionError::MissingImage { id };

        return Err(error);
    };

    Ok(&image.url)
}

fn resolve_country(market: &str) -> Result<TargetMarket, ConversionError> {
    let Ok(code) = market.parse() else {
        let error = ConversionError::InvalidMarket {
            market: market.to_owned(),
        };

        return Err(error);
    };

    let country = TargetMarket::Country { code };

    Ok(country)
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
    use serde_json::{Value, to_value};

    #[test]
    fn prepares_discounted_import_and_skips_variants_without_price_or_url() {
        let price = json!({"amount": 1200, "currency":"CAD"});
        let comparison = json!({"amount": 1500, "currency":"CAD"});
        let url = "https://ca.example/products/hub?variant=3";
        let acquired_at = "2026-11-12T00:00:00.123456Z";
        let variant = json!({
            "timeline":{"acquired_at":acquired_at}, "market":"CA", "flags":{"available_for_sale":false},
            "pricing":{"Discounted":[price,comparison]},
            "identifiers":{"id":3,"product_id":2,"handle":"hub","sku":"A3","barcode":"0012"},
            "content":{"url":url,"images":[1],"featured_image":1,"language":"FR","description":"Texte","title":"Hub"}
        });
        let mut unknown = variant.clone();
        unknown["pricing"] = json!("Unknown");
        let mut unlisted = variant.clone();
        unlisted["content"]["url"] = Value::Null;
        let doc = json!({"images":{"1":{"url":"https://ca.example/a.jpg"}}, "variations":[unknown, unlisted, variant]});
        let time = acquired_at.parse().unwrap();
        let entries = shopify_imports(&doc.to_string(), RetailerCode::AnkerCa, time).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].0, 3);
        let payload = to_value(&entries[0].1).unwrap();
        assert_eq!(payload["price"], price);
        assert_eq!(payload["was_price"], comparison);
        assert_eq!(payload["availability"], "unavailable");
        assert_eq!(payload["url"], url);
        assert_eq!(payload["localization"]["language"], "fr");
        assert_eq!(
            payload["external_identifiers"][2],
            json!({"ShopifyProductVariantId":3})
        );
        assert_eq!(payload["images"], json!(["https://ca.example/a.jpg"]));
        assert_eq!(payload["acquired_at"], acquired_at);
    }

    #[test]
    fn a_skipped_variation_with_another_acquisition_time_fails_the_batch() {
        let acquired_at = "2026-11-12T00:00:00.123456Z";
        let variant = json!({
            "timeline":{"acquired_at":acquired_at}, "market":"CA", "flags":{"available_for_sale":true},
            "pricing":{"Standard":{"amount": 1200, "currency":"CAD"}},
            "identifiers":{"id":3,"product_id":2,"handle":"hub","sku":null,"barcode":null},
            "content":{"url":"https://ca.example/products/hub","images":[],"featured_image":null,"language":"EN","description":"Text","title":"Hub"}
        });
        let mut skipped = variant.clone();
        skipped["pricing"] = json!("Unknown");
        skipped["timeline"]["acquired_at"] = json!("2026-11-12T00:00:00.123457Z");
        let doc = json!({"images":{}, "variations":[variant, skipped]});
        let error = shopify_imports(
            &doc.to_string(),
            RetailerCode::AnkerCa,
            acquired_at.parse().unwrap(),
        )
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("variation 1 timeline.acquired_at"),
            "{error}"
        );
    }
}
