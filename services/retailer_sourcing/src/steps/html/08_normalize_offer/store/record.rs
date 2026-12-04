//! Private PostgreSQL metadata and domain mappings.
use serde_json::from_str;

use super::super::entity::{ExtractedOffer, NormalizedOffer};
use super::super::schema::offer_details_normalized;
use super::StoreError;
use crate::platform::db::Json;
use crate::platform::object_storage::OfferStorageMetadata;
use diesel::prelude::*;
use uuid::Uuid;

#[derive(Queryable)]
pub(super) struct ExtractedOfferPgRecord {
    pub offer_id: Uuid,
    pub storage: Json<OfferStorageMetadata>,
}

impl ExtractedOfferPgRecord {
    pub fn into_entity(self, body: String) -> Result<ExtractedOffer, StoreError> {
        let extracted_offer = ExtractedOffer {
            acquired_at: self.storage.0.acquired_at,
            offer_id: self.offer_id,
            object_storage_id: self.storage.0.object_storage_id,
            document: from_str(&body)?,
        };

        Ok(extracted_offer)
    }
}

#[derive(Insertable)]
#[diesel(table_name = offer_details_normalized)]
pub(super) struct NormalizedOfferPgRecord {
    pub id: Uuid,
    pub offer_id: Uuid,
    pub storage: Json<OfferStorageMetadata>,
}

impl NormalizedOfferPgRecord {
    pub fn new(entity: &NormalizedOffer, storage: OfferStorageMetadata) -> Self {
        let normalized_offer_pg_record = Self {
            id: Uuid::now_v7(),
            offer_id: entity.offer_id,
            storage: Json(storage),
        };

        normalized_offer_pg_record
    }
}
