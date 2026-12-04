#![allow(dead_code)]

//! Extract the retailer-owned model from a stored initial-fill artifact.

use crate::platform::bus::{Command, Event, Handle};
use crate::platform::object_storage::Error as ObjectStorageError;
use crate::platform::object_storage::{
    EXTRACTED_OFFERS_BUCKET, ObjectStorage, OfferStorageMetadata, RAW_OFFERS_BUCKET,
};
use crate::steps::prelude::SourceType;
use chrono::{DateTime, Utc};
use retailer_data_extractor::{ExtractorError, extract_v2_for};
use serde::{Deserialize, Serialize};
use shared::prelude::RetailerCode;
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct ExtractGraphQlOfferDetails {
    pub offer_id: Uuid,
    #[serde(rename = "retailer_code")]
    pub rc: RetailerCode,
    pub source: SourceType,
    pub storage: OfferStorageMetadata,
    pub acquired_at: DateTime<Utc>,
}

impl Command for ExtractGraphQlOfferDetails {
    const NAME: &'static str = "ExtractGraphQlOfferDetails";
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct GraphQlOfferDetailsExtracted {
    pub offer_id: Uuid,
    #[serde(rename = "retailer_code")]
    pub rc: RetailerCode,
    pub source: SourceType,
    pub storage: OfferStorageMetadata,
    pub acquired_at: DateTime<Utc>,
}

impl Event for GraphQlOfferDetailsExtracted {
    const NAME: &'static str = "GraphQlOfferDetailsExtracted";
}

pub(in crate::steps) struct Handler {
    pub(in crate::steps) storage: ObjectStorage,
}

/// Extracting one stored initial-fill artifact failed.
#[derive(Debug, thiserror::Error)]
pub(in crate::steps) enum ExtractOfferDetailsError {
    #[error("raw offer could not be read")]
    ReadRaw(#[source] ObjectStorageError),
    #[error(transparent)]
    Extractor(#[from] ExtractorError),
    #[error("extracted offer could not be stored")]
    Store(#[source] ObjectStorageError),
}

impl Handle for Handler {
    type Command = ExtractGraphQlOfferDetails;
    type Event = GraphQlOfferDetailsExtracted;
    type Error = ExtractOfferDetailsError;

    fn handle(
        &self,
        cmd: ExtractGraphQlOfferDetails,
    ) -> Result<Vec<Self::Event>, ExtractOfferDetailsError> {
        let raw = self.get_raw_offer(&cmd.storage)?;
        let extracted = extract_v2_for(cmd.rc, &raw)?;
        let storage = self
            .storage
            .create_derived_offer(EXTRACTED_OFFERS_BUCKET, &cmd.storage, &extracted)
            .map_err(ExtractOfferDetailsError::Store)?;
        let items = vec![GraphQlOfferDetailsExtracted {
            offer_id: cmd.offer_id,
            rc: cmd.rc,
            source: cmd.source,
            acquired_at: cmd.acquired_at,
            storage,
        }];

        Ok(items)
    }
}
impl Handler {
    // Added get_raw_offer method
    fn get_raw_offer(
        &self,
        storage: &OfferStorageMetadata,
    ) -> Result<String, ExtractOfferDetailsError> {
        let output = self
            .storage
            .get_offer(RAW_OFFERS_BUCKET, storage)
            .map_err(ExtractOfferDetailsError::ReadRaw);

        output
    }
}

#[derive(Deserialize)]
struct RawAcquisition {
    acquired_at: Option<DateTime<Utc>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::test_objects::Server;
    use crate::steps::graphql::_06_offer_details::stamp_acquired_at;
    use serde_json::from_str;
    use serde_json::{Value, json};

    fn acquired_at() -> DateTime<Utc> {
        let output = "2026-11-12T09:10:11.123456Z".parse().unwrap();

        output
    }

    fn artifact() -> String {
        let product: Value = from_str(include_str!(
            "../../../../tests/fixtures/anker/ankerau_product.json"
        ))
        .unwrap();
        let context = json!({"country":"AU","language":"EN","currency":"AUD"});
        let output = json!({"schema_version":2, "context":context, "product":product, "pages":[]})
            .to_string();

        output
    }

    fn extract(
        raw: &str,
        expected: DateTime<Utc>,
    ) -> Result<Vec<GraphQlOfferDetailsExtracted>, ExtractOfferDetailsError> {
        let server = Server::new();
        let storage = server.client();
        let stored = storage
            .create_offer(RAW_OFFERS_BUCKET, raw, expected)
            .unwrap();

        Handler { storage }.handle(ExtractGraphQlOfferDetails {
            offer_id: Uuid::now_v7(),
            rc: RetailerCode::AnkerAu,
            source: SourceType::GraphQl {
                product_id: "gid://shopify/Product/1".into(),
            },
            storage: stored,
            acquired_at: expected,
        })
    }

    #[test]
    fn extracts_the_stamped_raw_body_unchanged() {
        let raw = stamp_acquired_at(&artifact(), acquired_at()).unwrap();
        let event = extract(&raw, acquired_at()).unwrap().remove(0);
        assert_eq!(event.acquired_at, acquired_at());
        assert_eq!(event.storage.acquired_at, acquired_at());
    }
}
