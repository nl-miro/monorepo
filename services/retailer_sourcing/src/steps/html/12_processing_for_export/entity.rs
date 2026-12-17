use retailer_sauce::ExternalIdentifier;
use retailer_sauce::initial_fill::RequestedContext;
use retailer_sauce::prelude::MarketContext;
use retailer_sauce::prelude::ProductIdentifiers;
use retailer_sauce::prelude::TargetMarket;
use shared::images::filter;

use serde::{Deserialize, Serialize};
use shared::retailer::RetailerCode;
use uuid::Uuid;

use crate::platform::object_storage::{ObjectStorageMetadata, OfferStorageMetadata};
use retailer_sauce::contracts::services::offers::import_offers::OfferImport;

/// The complete immutable input, independent of the latest pipeline metadata row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportSource {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_context: Option<RequestedContext>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<MarketContext>,

    pub offer_id: Uuid,
    pub consolidated_sitemap_id: Uuid,
    #[serde(rename = "retailer_code")]
    pub rc: RetailerCode,
    pub url: String,
    pub storage: OfferStorageMetadata,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportEntry {
    /// Delivery identity, not the receiving service's offer identity.
    pub id: Uuid,
    pub variation_index: usize,
    pub payload: OfferImport,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExclusionReason {
    MissingPrice,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportExclusion {
    pub variation_index: usize,
    pub url: String,
    pub reason: ExclusionReason,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfferExport {
    pub id: Uuid,
    pub source: ExportSource,
    pub entries: Vec<ExportEntry>,
    pub exclusions: Vec<ExportExclusion>,
}

impl OfferExport {
    pub fn valid_schema(&self) -> bool {
        let output = self.entries.iter().all(|entry| {
            let payload = &entry.payload;
            let Some(price) = &payload.price else {
                return false;
            };
            let market = payload
                .localization
                .as_ref()
                .and_then(|value| value.target_market.as_ref());
            if matches!(market, Some(TargetMarket::LegacyRegion { .. }))
                || payload.was_price.as_ref().is_some_and(|was| {
                    let output =
                        was.currency() != price.currency() || was.amount() <= price.amount();

                    output
                })
                || payload.availability.as_ref().is_some_and(|v| {
                    let output = v.guard().is_err();

                    output
                })
                || payload.item_condition.as_ref().is_some_and(|v| {
                    let output = v.guard().is_err();

                    output
                })
                || payload.content.as_ref().is_some_and(|v| {
                    let output = v.guard().is_err();

                    output
                })
            {
                return false;
            }

            let identifiers = ProductIdentifiers {
                gtin: payload.gtin.clone(),
                sku: payload.sku.clone(),
                external_identifiers: Default::default(),
            };
            if identifiers.guard().is_err()
                || payload.external_identifiers.iter().any(|id| {
                    let value = match id {
                        ExternalIdentifier::ShopifyHandle(handle) => &handle.value,
                        ExternalIdentifier::Sku(value) | ExternalIdentifier::Gtin(value) => value,
                        _ => return false,
                    };
                    value.is_empty() || value.contains('\0')
                })
            {
                return false;
            }
            let Some(localization) = &payload.localization else {
                return false;
            };
            if localization.guard().is_err() {
                return false;
            }
            if payload.acquired_at != self.source.storage.acquired_at {
                return false;
            }
            let output = {
                let images = &payload.images;
                let (filtered, skipped) = filter(images.clone());

                skipped == 0 && &filtered == images
            };

            output
        });

        output
    }
}

/// Pending bytes survive crashes; completed snapshots are loaded from object storage.
#[derive(Debug, Clone)]
pub(super) struct PreparedExport {
    pub snapshot: OfferExport,
    pub body: String,
    pub storage: Option<ObjectStorageMetadata>,
}

#[cfg(test)]
mod tests {
    use serde_json::Value;
    use serde_json::from_str;
    use serde_json::from_value;
    use serde_json::json as serde_json_json;

    use super::*;
    #[test]
    fn payload_images_distinguish_omission_from_malformed_null() {
        let mut value: Value = from_str(include_str!(
            "../../../../tests/fixtures/offer_export/shared_import_payload.json"
        ))
        .unwrap();
        value.as_object_mut().unwrap().remove("images");
        assert!(from_value::<OfferImport>(value.clone()).is_err());
        value["images"] = serde_json_json!([]);
        assert_eq!(
            from_value::<OfferImport>(value.clone()).unwrap().images,
            Vec::<String>::new()
        );
        value["images"] = Value::Null;
        assert!(from_value::<OfferImport>(value).is_err());
    }
}
