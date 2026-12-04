//! Private PostgreSQL metadata and domain mappings.
use serde_json::from_str;

use super::super::entity::{NormalizedOffer, StructuralizedOffer};
use super::super::schema::offer_details_structuralized;
use super::StoreError;
use crate::platform::db::Json;
use crate::platform::object_storage::OfferStorageMetadata;
use diesel::prelude::*;
use uuid::Uuid;

#[derive(Queryable)]
pub(super) struct NormalizedOfferPgRecord {
    pub offer_id: Uuid,
    pub storage: Json<OfferStorageMetadata>,
}

impl NormalizedOfferPgRecord {
    pub fn into_entity(self, body: String) -> Result<NormalizedOffer, StoreError> {
        let normalized_offer = NormalizedOffer {
            acquired_at: self.storage.0.acquired_at,
            offer_id: self.offer_id,
            object_storage_id: self.storage.0.object_storage_id,
            document: from_str(&body)?,
        };

        Ok(normalized_offer)
    }
}

#[derive(Insertable)]
#[diesel(table_name = offer_details_structuralized)]
pub(super) struct StructuralizedOfferPgRecord {
    pub id: Uuid,
    pub offer_id: Uuid,
    pub storage: Json<OfferStorageMetadata>,
}

impl StructuralizedOfferPgRecord {
    pub fn new(entity: &StructuralizedOffer, storage: OfferStorageMetadata) -> Self {
        let structuralized_offer_pg_record = Self {
            id: Uuid::now_v7(),
            offer_id: entity.offer_id,
            storage: Json(storage),
        };

        structuralized_offer_pg_record
    }
}
