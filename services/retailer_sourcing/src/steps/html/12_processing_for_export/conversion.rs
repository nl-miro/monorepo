mod shopify;

use chrono::{DateTime, Utc};
use retailer_sauce::ExternalIdentifier;
use retailer_sauce::prelude::Availability;
use retailer_sauce::prelude::ExternalIdentifiers;
use retailer_sauce::prelude::Gtin;
use retailer_sauce::prelude::ItemCondition;
use retailer_sauce::prelude::Localization;
use retailer_sauce::prelude::ProductIdentifiers;
use retailer_sauce::prelude::Sku;
use retailer_sauce::prelude::StructuralizedContent;
use retailer_sauce::shopify::ids::{ShopifyProductId, ShopifyProductVariantId};
use serde_json::Value as SerdeJsonValue;
use serde_json::from_str;
use serde_json::from_value;
use serde_json::json as serde_json_json;
use serde_json::to_value;
use shared::images::filter;
use shared::retailer::RetailerCode;
pub(crate) use shopify::shopify_imports;
use tracing::info;
use url::Url;

use std::collections::HashSet;

use super::entity::{ExclusionReason, ExportEntry, ExportExclusion, ExportSource, OfferExport};
use money::Money;
use retailer_sauce::contracts::services::offers::import_offers::OfferImport;
use retailer_sauce::prelude::Observation;
use serde::Deserialize;
use uuid::Uuid;

#[derive(Deserialize)]
struct StructuralizedDocument {
    variations: Vec<Variation>,
}

#[derive(Deserialize)]
struct Variation {
    #[serde(
        default,
        deserialize_with = "retailer_sauce::prelude::object_observation"
    )]
    was_price: Observation<Money>,
    #[serde(default)]
    availability: Observation<Availability>,
    #[serde(default)]
    item_condition: Observation<ItemCondition>,
    #[serde(
        default,
        deserialize_with = "retailer_sauce::prelude::structuralized::observation"
    )]
    content: Option<StructuralizedContent>,

    #[serde(default)]
    identifiers: VariationIdentifiers,
    #[serde(default)]
    localization: Localization,
    title: String,
    url: String,
    price: Option<Money>,
    #[serde(default = "empty_images")]
    images: SerdeJsonValue,
}

#[derive(Default, Deserialize)]
struct VariationIdentifiers {
    gtin: Option<Gtin>,
    sku: Option<Sku>,
    #[serde(flatten)]
    external: ExternalIdentifiers,
}
impl VariationIdentifiers {
    fn into_identifiers(self) -> ProductIdentifiers {
        let product_identifiers = ProductIdentifiers {
            gtin: self.gtin,
            sku: self.sku,
            external_identifiers: self.external,
        };

        product_identifiers
    }
}

fn empty_images() -> SerdeJsonValue {
    serde_json_json!([])
}

#[derive(Debug, thiserror::Error)]
pub enum ConversionError {
    #[error("offer export conversion failed")]
    Decode(#[from] serde_json::Error),
    #[error("offer export conversion failed: variation {index} repeats a retailer/URL identity")]
    DuplicateUrl { index: usize },
    #[error(
        "offer export conversion failed: variation {index} timeline.acquired_at differs from its stored acquisition time"
    )]
    TimelineMismatch { index: usize },
    #[error("offer export conversion failed: missing Shopify image {id}")]
    MissingImage { id: u64 },
    #[error("offer export conversion failed: invalid Shopify market {market}")]
    InvalidMarket { market: String },
    #[error(
        "offer export conversion failed: variation {index} requires a nonblank title without NUL"
    )]
    BlankTitle { index: usize },
    #[error(
        "offer export conversion failed: variation {index} requires an absolute HTTP(S) URL of at most 2048 bytes without padding or controls"
    )]
    InvalidUrl { index: usize },
    #[error("offer export conversion failed: variation {index} requires a nonnegative price")]
    NegativePrice { index: usize },
    #[error("offer export conversion failed: variation {index} has an invalid comparison price")]
    InvalidComparisonPrice { index: usize },
    /// A shared validation guard rejected the value; guards still report text.
    #[error("offer export conversion failed: {reason}")]
    Invalid { reason: String },
}

pub(super) fn convert(source: ExportSource, body: &str) -> Result<OfferExport, ConversionError> {
    let input: StructuralizedDocument = from_str(body)?;
    let mut entries = Vec::new();
    let mut exclusions = Vec::new();
    let mut urls = HashSet::new();
    for (variation_index, variation) in input.variations.into_iter().enumerate() {
        if !urls.insert(variation.url.clone()) {
            {
                let duplicate_url = ConversionError::DuplicateUrl {
                    index: variation_index,
                };

                return Err(duplicate_url);
            };
        }
        let url = variation.url.clone();

        match variation.import(source.rc, source.storage.acquired_at, variation_index)? {
            Some(payload) => {
                validate_context(&source, &payload)?;
                entries.push(ExportEntry {
                    id: Uuid::now_v7(),
                    variation_index,
                    payload,
                });
            }
            None => exclusions.push(ExportExclusion {
                variation_index,
                url,
                reason: ExclusionReason::MissingPrice,
            }),
        }
    }
    let offer_export = OfferExport {
        id: Uuid::now_v7(),
        source,
        entries,
        exclusions,
    };

    Ok(offer_export)
}

impl Variation {
    fn import(
        self,
        rc: RetailerCode,
        acquired_at: DateTime<Utc>,
        variation_index: usize,
    ) -> Result<Option<OfferImport>, ConversionError> {
        self.guard(variation_index)?;
        let localization = self.localization.for_write().map_err(|reason| {
            let invalid = ConversionError::Invalid {
                reason: reason.to_string(),
            };

            invalid
        })?;
        let (images, skipped) = filter(from_value(self.images)?);
        info!(skipped_images = skipped, "filtered offer images");
        let identifiers = self.identifiers.into_identifiers();
        identifiers.guard().map_err(|reason| {
            let invalid = ConversionError::Invalid {
                reason: reason.to_string(),
            };

            invalid
        })?;
        let Some(price) = self.price else {
            return Ok(None);
        };
        let mut external_identifiers = Vec::new();
        let external = &identifiers.external_identifiers;
        if let Some(id) = &external.shopify_product_gid {
            let id = ShopifyProductId::from_gid(&id.value).map_err(|error| {
                ConversionError::Invalid {
                    reason: error.to_string(),
                }
            })?;
            external_identifiers.push(ExternalIdentifier::ShopifyProductId(id));
        }
        if let Some(handle) = &external.shopify_handle {
            external_identifiers.push(ExternalIdentifier::ShopifyHandle(handle.clone()));
        }
        if let Some(id) = &external.shopify_product_variation_gid {
            let id = ShopifyProductVariantId::from_gid(&id.value).map_err(|error| {
                ConversionError::Invalid {
                    reason: error.to_string(),
                }
            })?;
            external_identifiers.push(ExternalIdentifier::ShopifyProductVariantId(id));
        }
        if let Some(sku) = &identifiers.sku {
            external_identifiers.push(ExternalIdentifier::Sku(sku.value.clone()));
        }
        if let Some(gtin) = &identifiers.gtin {
            external_identifiers.push(ExternalIdentifier::Gtin(gtin.value.clone()));
        }
        let payload = OfferImport {
            was_price: self.was_price.into_value(),
            availability: self.availability.into_value(),
            item_condition: self.item_condition.into_value(),
            content: self.content,
            gtin: identifiers.gtin,
            sku: identifiers.sku,
            external_identifiers,
            localization: Some(localization),
            acquired_at,
            images,
            rc,
            title: self.title,
            price: Some(price),
            url: self.url,
        };
        let some = Some(payload);

        Ok(some)
    }
}

impl Variation {
    fn guard(&self, index: usize) -> Result<(), ConversionError> {
        if self.title.trim().is_empty() || self.title.contains('\0') {
            {
                let blank_title = ConversionError::BlankTitle { index };

                return Err(blank_title);
            };
        }
        if self.url.len() > 2048
            || self.url.trim() != self.url
            || self.url.chars().any(char::is_control)
            || !Url::parse(&self.url).is_ok_and(|url| {
                let output = matches!(url.scheme(), "http" | "https") && url.has_host();

                output
            })
        {
            {
                let invalid_url = ConversionError::InvalidUrl { index };

                return Err(invalid_url);
            };
        }
        if self.price.as_ref().is_some_and(|price| {
            let output = price.amount() < 0;

            output
        }) {
            {
                let negative_price = ConversionError::NegativePrice { index };

                return Err(negative_price);
            };
        }
        if let Some(was) = self.was_price.value()
            && let Some(price) = &self.price
            && (was.currency() != price.currency() || was.amount() <= price.amount())
        {
            {
                let invalid_comparison_price = ConversionError::InvalidComparisonPrice { index };

                return Err(invalid_comparison_price);
            };
        }
        if let Some(value) = self.availability.value() {
            value.guard().map_err(|reason| {
                let invalid = ConversionError::Invalid {
                    reason: reason.to_string(),
                };

                invalid
            })?;
        }
        if let Some(value) = self.item_condition.value() {
            value.guard().map_err(|reason| {
                let invalid = ConversionError::Invalid {
                    reason: reason.to_string(),
                };

                invalid
            })?;
        }
        if let Some(value) = &self.content {
            value.guard().map_err(|reason| {
                let invalid = ConversionError::Invalid {
                    reason: reason.to_string(),
                };

                invalid
            })?;
        }

        Ok(())
    }
}

fn validate_context(source: &ExportSource, payload: &OfferImport) -> Result<(), ConversionError> {
    let localization = to_value(&payload.localization)?;
    let actual_country = localization
        .pointer("/target_market/code")
        .and_then(SerdeJsonValue::as_str);
    let actual_language = localization
        .get("language")
        .and_then(SerdeJsonValue::as_str)
        .map(|language| {
            language
                .split(['-', '_'])
                .next()
                .unwrap_or(language)
                .to_ascii_uppercase()
        });
    let price = payload
        .price
        .as_ref()
        .ok_or_else(|| ConversionError::Invalid {
            reason: "HTML export requires a price".into(),
        })?;
    let currency = price.currency().as_str();
    let expected_country = source
        .context
        .as_ref()
        .map(|c| c.country().as_str())
        .or_else(|| {
            source.requested_context.as_ref().and_then(|c| {
                c.country
                    .map(|country| country.as_str())
                    .or(c.observed_country.map(|country| country.as_str()))
            })
        });
    let expected_language = source
        .context
        .as_ref()
        .map(|c| c.language().as_str())
        .or_else(|| {
            source
                .requested_context
                .as_ref()
                .map(|c| c.language.as_str())
        });
    let expected_currency = source
        .context
        .as_ref()
        .map(|c| c.currency().as_str())
        .or_else(|| {
            source
                .requested_context
                .as_ref()
                .and_then(|c| c.currency.map(|currency| currency.as_str()))
        });
    for (actual, expected) in [
        (actual_country, expected_country),
        (actual_language.as_deref(), expected_language),
        (Some(currency), expected_currency),
    ] {
        if let Some(expected) = expected
            && (actual.is_some_and(|actual| !actual.eq_ignore_ascii_case(expected))
                || (source.context.is_some() && actual.is_none()))
        {
            let error = ConversionError::Invalid {
                reason: "export localization contradicts HTML context".into(),
            };

            return Err(error);
        }
    }

    Ok(())
}

#[cfg(test)]
fn canonical_fixture(json: &str) -> SerdeJsonValue {
    let mut fixture: SerdeJsonValue = from_str(json).unwrap();
    // Keep the shared fixture bytes intact; newly serialized typed exports canonicalize.
    assert_eq!(fixture["retailer_code"], "AnkerAu");
    fixture["retailer_code"] = serde_json_json!("ankerau");

    fixture
}

#[cfg(test)]
pub(super) mod tests {
    use money::Currency;
    use retailer_sauce::prelude::{Country, Language};
    use serde_json::from_slice;
    use serde_json::from_str as serde_json_from_str;
    use serde_json::to_value;
    use serde_json::to_vec;

    use super::*;
    use crate::platform::object_storage::OfferStorageMetadata;
    use serde_json::{Value, json};
    use shared::retailer::RetailerCode;

    pub(crate) const ANKER: &str =
        include_str!("../../../../tests/fixtures/offer_export/ankerau.json");
    pub(crate) const UGREEN: &str =
        include_str!("../../../../tests/fixtures/offer_export/ugreenca.json");
    pub(crate) const MINISFORUM: &str =
        include_str!("../../../../tests/fixtures/offer_export/minisforumus.json");
    const IMPORT_PAYLOAD: &str =
        include_str!("../../../../tests/fixtures/offer_export/import_payload.json");

    pub(crate) fn source() -> ExportSource {
        let export_source = ExportSource {
            requested_context: None,
            context: None,
            offer_id: Uuid::now_v7(),
            consolidated_sitemap_id: Uuid::now_v7(),
            rc: RetailerCode::AnkerAu,
            url: "https://shop.example/Charger".into(),
            storage: OfferStorageMetadata {
                acquired_at: "2026-10-26T12:00:00.123456Z".parse().unwrap(),
                object_storage_id: Uuid::now_v7(),
                external_id: Uuid::now_v7(),
                content_size: ANKER.len() as u64,
            },
        };

        export_source
    }

    /// A structuralized document whose one variation exports as the shared fixture.
    fn document() -> Value {
        let payload: Value = serde_json_from_str(IMPORT_PAYLOAD).unwrap();
        let mut variation = payload.clone();
        variation["identifiers"] = json!({"gtin":payload["gtin"],"sku":payload["sku"],"shopify_product_gid":payload["external_identifiers"]["shopify_product_gid"],"shopify_product_variation_gid":payload["external_identifiers"]["shopify_product_variation_gid"],"shopify_handle":payload["external_identifiers"]["shopify_handle"]});
        let document = json!({"variations":[variation]});

        document
    }

    #[test]
    fn shared_model_vectors_and_html_price_are_validated() {
        let snapshot = convert(source(), &document().to_string()).unwrap();
        let payload = to_value(&snapshot.entries[0].payload).unwrap();
        for field in ["images", "external_identifiers"] {
            let mut missing = payload.clone();
            missing.as_object_mut().unwrap().remove(field);
            assert!(from_value::<OfferImport>(missing).is_err());
            for invalid in [Value::Null, json!({}), json!([42])] {
                let mut malformed = payload.clone();
                malformed[field] = invalid;
                assert!(from_value::<OfferImport>(malformed).is_err());
            }
        }
        let mut invalid = snapshot.clone();
        invalid.entries[0].payload.price = None;
        assert!(!invalid.valid_schema());
        let mut empty = snapshot;
        empty.entries[0].payload.external_identifiers.clear();
        empty.entries[0].payload.images.clear();
        assert!(empty.valid_schema());
        for field in ["shopify_product_gid", "shopify_product_variation_gid"] {
            let mut input = document();
            input["variations"][0]["identifiers"][field] = json!("invalid-gid");
            assert!(convert(source(), &input.to_string()).is_err());
        }
    }

    #[test]
    fn export_checks_context_and_retains_it_in_the_snapshot() {
        use retailer_sauce::prelude::MarketContext;
        let mut source = source();
        let fixture = document();
        let variation = &fixture["variations"][0];
        let country = Country::from_code(
            variation["localization"]["target_market"]["code"]
                .as_str()
                .unwrap(),
        )
        .expect("fixture country");
        let language = variation["localization"]["language"]
            .as_str()
            .unwrap()
            .split('-')
            .next()
            .unwrap()
            .to_ascii_uppercase();
        let language = Language::from_code(&language).expect("fixture language");
        let currency = variation["price"]["currency"]
            .as_str()
            .unwrap()
            .parse()
            .expect("fixture currency");
        source.context = Some(MarketContext::new(country, language, currency));
        let export = convert(source.clone(), &fixture.to_string()).unwrap();
        assert_eq!(export.source.context, source.context);
        let context = source.context.as_ref().unwrap();
        let conflicting_currency = if context.currency() == Currency::USD {
            Currency::EUR
        } else {
            Currency::USD
        };
        source.context = Some(MarketContext::new(
            context.country(),
            context.language(),
            conflicting_currency,
        ));
        assert!(convert(source, &fixture.to_string()).is_err());
    }

    #[test]
    fn matches_the_shared_import_fixture_and_round_trips() {
        let snapshot = convert(source(), &document().to_string()).unwrap();
        assert!(snapshot.valid_schema());
        assert_eq!(
            to_value(&snapshot.entries[0].payload).unwrap(),
            canonical_fixture(include_str!(
                "../../../../tests/fixtures/offer_export/shared_import_payload.json"
            ))
        );
        let bytes = to_vec(&snapshot).unwrap();
        let restored: OfferExport = from_slice(&bytes).unwrap();
        assert_eq!(to_vec(&restored).unwrap(), bytes);
    }

    #[test]
    fn every_entry_carries_the_source_acquisition_time() {
        let source = source();
        let snapshot = convert(source.clone(), ANKER).unwrap();
        assert!(snapshot.valid_schema());
        for entry in &snapshot.entries {
            assert_eq!(entry.payload.acquired_at, source.storage.acquired_at);
        }
        let mut invalid = snapshot.clone();
        invalid.entries[0].payload.acquired_at = "2026-10-26T12:00:00.123457Z".parse().unwrap();
        assert!(!invalid.valid_schema());
        let mut json = to_value(&snapshot.entries[0].payload).unwrap();
        json.as_object_mut().unwrap().remove("acquired_at");
        assert!(from_value::<OfferImport>(json).is_err());
    }

    #[test]
    fn preserves_priced_variations() {
        let output = convert(source(), ANKER).unwrap();
        assert_eq!(output.entries.len(), 2);
        assert_eq!(
            output.entries[1].payload.price.as_ref().unwrap().amount(),
            0
        );
        assert_eq!(output.entries[1].variation_index, 1);
        assert_ne!(output.entries[0].id, output.entries[1].id);
        assert!(
            output
                .entries
                .iter()
                .all(|entry| entry.id.get_version_num() == 7)
        );
        assert!(output.exclusions.is_empty());
    }

    #[test]
    fn records_missing_price_and_keeps_unavailable_priced_variations() {
        let mut source = source();
        source.rc = RetailerCode::UgreenCa;
        let output = convert(source, UGREEN).unwrap();
        assert_eq!(output.entries.len(), 1);
        assert_eq!(output.entries[0].payload.rc, RetailerCode::UgreenCa);
        assert_eq!(
            output.exclusions,
            vec![ExportExclusion {
                variation_index: 1,
                url: "https://ca.example/products/hub?variant=2".into(),
                reason: ExclusionReason::MissingPrice,
            }]
        );
        let mut source = output.source;
        source.rc = RetailerCode::MinisForumUs;
        let output = convert(source, MINISFORUM).unwrap();
        assert_eq!(
            output.entries[0].payload.price.as_ref().unwrap().amount(),
            59900
        );
        assert_eq!(output.entries[0].payload.rc, RetailerCode::MinisForumUs);
    }

    #[test]
    fn supports_empty_exports_and_missing_price_fields() {
        let output = convert(source(), r#"{"variations":[]}"#).unwrap();
        assert!(output.entries.is_empty());
        assert!(output.exclusions.is_empty());
        let mut input: Value = serde_json_from_str(MINISFORUM).unwrap();
        input["variations"][0]
            .as_object_mut()
            .unwrap()
            .remove("price");
        let output = convert(source(), &input.to_string()).unwrap();
        assert!(output.entries.is_empty());
        assert_eq!(output.exclusions.len(), 1);
    }

    #[test]
    fn preserves_exact_integer_money_including_zero_decimal_currencies() {
        for currency in ["AUD", "JPY", "KRW", "VND"] {
            for amount in [0, 1, i64::MAX] {
                let mut input: Value = serde_json_from_str(MINISFORUM).unwrap();
                input["variations"][0]["price"] = json!({"amount":amount,"currency":currency});
                let output = convert(source(), &input.to_string()).unwrap();
                assert_eq!(
                    to_value(&output.entries[0].payload.price).unwrap(),
                    json!({"amount":amount,"currency":currency})
                );
            }
        }
    }

    #[test]
    fn rejects_invalid_input_before_any_preparation() {
        for input in ["{}", "null", "[]", r#"{"variations":null}"#, "not JSON"] {
            assert!(convert(source(), input).is_err(), "{input}");
        }
        for (field, value) in [
            ("title", json!("  ")),
            ("title", json!("nul\u{0}")),
            ("title", json!(7)),
            ("url", json!("/relative")),
            ("url", json!("ftp://shop.example/product")),
            ("url", json!(" https://shop.example/product")),
            ("url", json!("https://shop.example/\nproduct")),
            (
                "url",
                json!(format!("https://shop.example/{}", "a".repeat(2048))),
            ),
            ("price", json!({"amount":-1,"currency":"AUD"})),
            ("price", json!({"amount":1.5,"currency":"AUD"})),
            ("price", json!({"amount":"1","currency":"AUD"})),
            ("price", json!({"amount":1,"currency":"BAD"})),
        ] {
            let mut input: Value = serde_json_from_str(MINISFORUM).unwrap();
            input["variations"][0][field] = value;
            assert!(convert(source(), &input.to_string()).is_err(), "{input}");
        }
        let mut input: Value = serde_json_from_str(ANKER).unwrap();
        input["variations"][1]["url"] = input["variations"][0]["url"].clone();
        assert!(
            convert(source(), &input.to_string())
                .unwrap_err()
                .to_string()
                .contains("repeats")
        );
    }

    #[test]
    fn images_are_ordered_and_filtered() {
        let mut input: Value = serde_json_from_str(ANKER).unwrap();
        let a = "https://shop.example/A?q=1&x=2#front";
        let b = "http://shop.example/B";
        input["variations"][0]["images"] =
            json!([a, a, "/relative", b, "https://user@shop.example/a"]);
        let current = convert(source(), &input.to_string()).unwrap();
        assert_eq!(&current.entries[0].payload.images, &[a, b]);
        assert_eq!(current.entries[1].payload.images, Vec::<String>::new());
        assert!(current.valid_schema());
        for images in [json!([]), json!(["/invalid", "javascript:alert(1)"])] {
            input["variations"][0]["images"] = images;
            assert_eq!(
                convert(source(), &input.to_string()).unwrap().entries[0]
                    .payload
                    .images,
                Vec::<String>::new()
            );
        }
        for images in [
            json!(null),
            json!("https://shop.example/A"),
            json!([1]),
            json!({}),
        ] {
            input["variations"][0]["images"] = images;
            assert!(convert(source(), &input.to_string()).is_err());
        }
        input["variations"][0]
            .as_object_mut()
            .unwrap()
            .remove("images");
        assert_eq!(
            convert(source(), &input.to_string()).unwrap().entries[0]
                .payload
                .images,
            Vec::<String>::new()
        );
    }

    #[test]
    fn keeps_exact_identifiers_and_rejects_malformed_ones() {
        let body = document();
        for value in [
            json!(null),
            json!({"gtin":""}),
            json!({"sku":123}),
            json!({"shopify_handle":"\0"}),
        ] {
            let mut invalid = body.clone();
            invalid["variations"][0]["identifiers"] = value;
            assert!(convert(source(), &invalid.to_string()).is_err());
        }
        for fixture in [ANKER, UGREEN, MINISFORUM] {
            let snapshot = convert(source(), fixture).unwrap();
            assert!(snapshot.valid_schema());
            assert!(
                snapshot
                    .entries
                    .iter()
                    .all(|entry| !entry.payload.external_identifiers.is_empty())
            );
        }
        let mut invalid = convert(source(), ANKER).unwrap();
        invalid.entries[0].payload.external_identifiers =
            vec![ExternalIdentifier::Sku(String::new())];
        assert!(!invalid.valid_schema());
    }

    #[test]
    fn localization_policy_is_not_reapplied_to_exports() {
        for localization in [
            json!({"target_market":null,"language":"it-IT"}),
            json!({"target_market":{"kind":"country","code":"IT"},"language":"it"}),
            json!({"target_market":null,"language":"en-EU"}),
        ] {
            let mut body: Value = serde_json_from_str(ANKER).unwrap();
            for variation in body["variations"].as_array_mut().unwrap() {
                variation["localization"] = localization.clone();
            }
            let export = convert(source(), &body.to_string()).unwrap();
            assert!(!export.entries.is_empty());
            for entry in &export.entries {
                assert_eq!(to_value(&entry.payload.localization).unwrap(), localization);
            }
            let bytes = to_vec(&export).unwrap();
            let replay: OfferExport = from_slice(&bytes).unwrap();
            assert_eq!(to_vec(&replay).unwrap(), bytes);
        }
    }

    #[test]
    fn regional_markets_are_written_as_codes() {
        let mut body: Value = serde_json_from_str(ANKER).unwrap();
        for variation in body["variations"].as_array_mut().unwrap() {
            variation["localization"] =
                json!({"target_market":{"kind":"region","label":"European Union"},"language":"en"});
        }
        let snapshot = convert(source(), &body.to_string()).unwrap();
        assert!(snapshot.valid_schema());
        for entry in &snapshot.entries {
            let value = to_value(&entry.payload.localization).unwrap();
            assert_eq!(value["target_market"], json!({"kind":"region","code":"eu"}));
        }
        let mut invalid = snapshot;
        for entry in &mut invalid.entries {
            let localization = entry.payload.localization.as_mut().unwrap();
            localization.target_market = localization
                .target_market
                .as_ref()
                .map(|market| market.legacy());
        }
        assert!(!invalid.valid_schema());
    }

    #[test]
    fn distinguishes_omitted_facts_from_explicit_unknown() {
        let missing = convert(source(), ANKER).unwrap();
        assert!(missing.valid_schema());
        let payload = &missing.entries[0].payload;
        assert!(payload.was_price.is_none());
        assert!(payload.availability.is_none());
        assert!(payload.item_condition.is_none());
        assert!(payload.content.is_none());
        let mut body = document();
        for key in ["was_price", "availability", "item_condition"] {
            body["variations"][0][key] = Value::Null;
        }
        body["variations"][0]["content"] = json!({"description":null});
        let snapshot = convert(source(), &body.to_string()).unwrap();
        assert!(snapshot.valid_schema());
        let payload = &snapshot.entries[0].payload;
        assert_eq!(payload.was_price, None);
        assert_eq!(payload.availability, None);
        assert_eq!(payload.item_condition, None);
        assert_eq!(payload.content.as_ref().unwrap().description, None);
    }

    #[test]
    fn malformed_facts_fail_before_snapshot_preparation() {
        for (field, invalid) in [
            ("was_price", json!({"amount":1999,"currency":"AUD"})),
            ("was_price", json!({"amount":2999,"currency":"USD"})),
            ("availability", json!({"other":"  "})),
            ("item_condition", json!("guessed_new")),
            ("was_price", json!([2999, "AUD"])),
            ("content", json!([null])),
            ("content", json!(null)),
            ("content", json!({})),
            ("content", json!({"description":42})),
            ("content", json!({"description":"bad\u{0}"})),
        ] {
            let mut body = document();
            body["variations"][0][field] = invalid;
            assert!(convert(source(), &body.to_string()).is_err(), "{body}");
        }
    }
}
