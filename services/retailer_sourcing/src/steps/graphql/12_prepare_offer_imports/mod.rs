//! Record the structuralized artifact's import messages for the offers inbox.

use crate::platform::logging::DECISIONS_TARGET;
use tracing::{info, info_span};

use super::_10_structuralize_offer_details::GraphQlOfferDetailsStructuralized;
use crate::platform::bus::{Event, EventContext, Listen};
use crate::platform::db::DbPool;
use crate::platform::object_storage::Error as ObjectStorageError;
use crate::platform::object_storage::{ObjectStorage, STRUCTURALIZED_OFFERS_BUCKET};
use crate::platform::outbox::{OutgoingMessage, RecordError, record};
use crate::steps::prelude::{ConversionError, ImportableOffers, OfferImport, shopify_imports};
use diesel::r2d2::PoolError;
use retailer_sauce::ExternalIdentifier;
use retailer_sauce::extraction::Offer;
use retailer_sauce::prelude::{
    Availability, Gtin, Localization, Sku, StructuralizedContent, TargetMarket, source_locale,
};
use retailer_sauce::shopify::extracted::prelude::Pricing;
use retailer_sauce::shopify::structuralized::ShopifyDocument;
use serde_json::to_string;
use uuid::Uuid;

pub(in crate::steps) struct Listener {
    pub(in crate::steps) pool: DbPool,
    pub(in crate::steps) storage: ObjectStorage,
}

/// Recording one structuralized artifact's import messages failed.
#[derive(Debug, thiserror::Error)]
pub(in crate::steps) enum PrepareOfferImportsError {
    #[error("structuralized offer could not be read")]
    ReadStructuralized(#[from] ObjectStorageError),
    #[error(transparent)]
    Conversion(#[from] ConversionError),
    #[error("import message could not be serialized")]
    Encode(#[from] serde_json::Error),
    #[error("connection pool error")]
    Pool(#[from] PoolError),
    #[error(transparent)]
    Record(#[from] RecordError),
}

impl Listen for Listener {
    type Event = GraphQlOfferDetailsStructuralized;
    type Error = PrepareOfferImportsError;
    const NAME: &'static str = "PrepareOfferDetailsImports";

    fn listen(
        &self,
        event: Self::Event,
        context: &EventContext,
    ) -> Result<(), PrepareOfferImportsError> {
        let source = &event.storage;

        let body = self
            .storage
            .get_offer(STRUCTURALIZED_OFFERS_BUCKET, source)?;

        let doc: ShopifyDocument = serde_json::from_str(body.as_str())?;

        let span = info_span!(target: DECISIONS_TARGET, "prepare_offer_imports",
            event_id = %context.event_id, offer_id = %event.offer_id,
            object_storage_id = %source.object_storage_id);
        let _entered = span.enter();

        let imports: ImportableOffers = doc
            .try_into()
            .map_err(|reason| ConversionError::Invalid { reason })?;

        // todo!("NOT COMPLETED YET")

        let mut messages = Vec::with_capacity(imports.len());

        for (offer_id, import) in imports.offers() {
            messages.push(OutgoingMessage {
                id: Uuid::new_v5(&source.object_storage_id, &offer_id.to_be_bytes()),
                payload: to_string(&import)?,
                routing_key: "offers",
                event_type: GraphQlOfferDetailsStructuralized::NAME,
            });
        }

        let mut conn = self.pool.get()?;

        Ok(record(&mut conn, &messages, context)?)
    }
}

impl TryFrom<ShopifyDocument> for ImportableOffers {
    type Error = String;

    fn try_from(document: ShopifyDocument) -> Result<Self, Self::Error> {
        let rc = document.rc();
        let product = document.product();

        let market = document.market();
        let locale = source_locale(&product.content().language().replace('_', "-"))
            .map_err(|error| error.to_string())?;
        let localization = Localization {
            target_market: Some(TargetMarket::Country { code: market }),
            language: Some(locale.canonical),
        };
        let content = StructuralizedContent {
            description: Some(product.content().description().to_owned()),
        };

        let mut images = Vec::new();
        let featured = product.content().featured_image();
        for id in featured.into_iter().chain(
            product
                .content()
                .images()
                .iter()
                .copied()
                .filter(|id| Some(*id) != featured),
        ) {
            let key = id.id().to_string();
            let image = document
                .images()
                .get(&key)
                .ok_or_else(|| format!("missing image {key}"))?;
            images.push(image.url().to_owned());
        }

        let mut imports = Vec::with_capacity(document.offers().len());
        for (offer_index, offer) in document.offers().iter().enumerate() {
            let Some(url) = offer.content().url() else {
                let variant_id =
                    offer
                        .identifiers()
                        .iter()
                        .find_map(|identifier| match identifier {
                            ExternalIdentifier::ShopifyProductVariantId(id) => Some(id.id()),
                            _ => None,
                        });
                info!(target: DECISIONS_TARGET, decision = "skip_offer_import",
                    reason = "missing_url", retailer_code = ?rc, offer_index, variant_id,
                    "offer import skipped because its URL is absent");
                continue;
            };

            let mut variant_id = None;
            let external_identifiers: Vec<ExternalIdentifier> = product
                .identifiers()
                .iter()
                .chain(offer.identifiers())
                .cloned()
                .collect();
            let mut gtin = None;
            let mut sku = None;
            for identifier in &external_identifiers {
                match identifier {
                    ExternalIdentifier::ShopifyProductVariantId(id) => {
                        variant_id = Some(id.id());
                    }
                    ExternalIdentifier::ShopifyProductId(_)
                    | ExternalIdentifier::ShopifyHandle(_) => {}
                    ExternalIdentifier::Gtin(value) => gtin = Gtin::try_from(value.clone()).ok(),
                    ExternalIdentifier::Sku(value) => sku = Sku::try_from(value.clone()).ok(),
                }
            }

            let (price, was_price) = match offer.pricing().clone() {
                Pricing::Unknown => (None, None),
                Pricing::Standard(price) => (Some(price), None),
                Pricing::Discounted(price, was) => (Some(price), Some(was)),
            };
            let availability = if offer.flags().available_for_sale() {
                Availability::Available
            } else {
                Availability::Unavailable
            };

            let import_item = OfferImport {
                external_identifiers,
                rc,
                title: product.content().title().to_owned(),
                url: url.to_owned(),
                gtin,
                sku,
                price,
                was_price,
                content: Some(content.clone()),
                images: images.clone(),
                availability: Some(availability),
                item_condition: None,
                localization: Some(localization.clone()),
                acquired_at: product.timeline().acquired_at(),
            };
            let variant_id =
                variant_id.ok_or_else(|| format!("missing Shopify variant ID for {url}"))?;
            imports.push((variant_id, import_item));
        }

        let res = ImportableOffers::new(imports);

        Ok(res)
    }
}

#[cfg(test)]
mod tuple_tests {
    use super::{ExternalIdentifier, ImportableOffers, ShopifyDocument};
    use retailer_sauce::shopify::extracted::prelude::ExtractedOfferDetails;
    use retailer_sauce::shopify::raw::ShopifyGraphQlRawOfferDetails;
    use serde_json::{Value, from_str, from_value, json, to_value};
    use shared::prelude::RetailerCode;
    use uuid::Uuid;

    fn document() -> ShopifyDocument {
        let product: Value = from_str(include_str!(
            "../../../../tests/fixtures/anker/ankerau_product.json"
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

    #[test]
    fn preserves_variant_identity_without_changing_payload_shape() {
        let document = document();
        let expected: Vec<_> = document
            .offers()
            .iter()
            .filter_map(|offer| {
                let url = offer.content().url()?;
                let id = offer
                    .identifiers()
                    .iter()
                    .find_map(|identifier| match identifier {
                        ExternalIdentifier::ShopifyProductVariantId(id) => Some(id.id()),
                        _ => None,
                    })
                    .unwrap();
                Some((id, url.to_owned()))
            })
            .collect();
        assert!(!expected.is_empty());
        let imports = ImportableOffers::try_from(document).unwrap();
        assert_eq!(imports.len(), expected.len());
        for ((id, payload), (expected_id, url)) in imports.offers().zip(expected) {
            assert_eq!((id, &payload.url), (expected_id, &url));
            let namespace = Uuid::from_u128(42);
            assert_eq!(
                Uuid::new_v5(&namespace, &id.to_be_bytes()),
                Uuid::new_v5(&namespace, &expected_id.to_be_bytes())
            );
            let encoded = to_value(payload).unwrap();
            assert!(encoded.is_object());
            assert!(encoded["external_identifiers"].is_array());
            assert!(
                payload
                    .external_identifiers
                    .iter()
                    .any(|identifier| matches!(
                        identifier,
                        ExternalIdentifier::ShopifyProductVariantId(variant) if variant.id() == id
                    ))
            );
            let mut old_shape = encoded.clone();
            old_shape["external_identifiers"] =
                json!({"shopify_product_gid": "gid://shopify/Product/123"});
            assert!(from_value::<super::OfferImport>(old_shape).is_err());
            assert!(encoded.get("id").is_none());
            assert!(encoded.get("variant_id").is_none());
        }
    }

    #[test]
    fn missing_urls_skip_imports() {
        let mut encoded = to_value(document()).unwrap();
        for offer in encoded["offers"].as_array_mut().unwrap() {
            offer["content"]["url"] = Value::Null;
        }
        let document = from_value::<ShopifyDocument>(encoded).unwrap();
        let imports = ImportableOffers::try_from(document).unwrap();
        assert_eq!(imports.len(), 0);
    }

    #[test]
    fn rejects_missing_variant_id() {
        let mut encoded = to_value(document()).unwrap();
        for offer in encoded["offers"].as_array_mut().unwrap() {
            offer["identifiers"] = json!([]);
        }
        let document = from_value::<ShopifyDocument>(encoded).unwrap();
        let error = ImportableOffers::try_from(document).err().unwrap();
        assert!(error.contains("missing Shopify variant ID"));
    }
}
