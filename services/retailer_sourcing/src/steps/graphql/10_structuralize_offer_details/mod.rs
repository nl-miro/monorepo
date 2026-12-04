//! Run the owning retailer's structuralizer against the pinned extracted object.

use crate::platform::bus::{Command, Event, Handle};
use crate::platform::object_storage::Error as ObjectStorageError;
use crate::platform::object_storage::{
    EXTRACTED_OFFERS_BUCKET, ObjectStorage, OfferStorageMetadata, STRUCTURALIZED_OFFERS_BUCKET,
};
use crate::steps::prelude::SourceType;
use chrono::{DateTime, Utc};
use retailer_data_extractor::{ExtractorError, structuralize_v2_for};
use serde::{Deserialize, Serialize};
use shared::prelude::RetailerCode;
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct StructuralizeGraphQlOfferDetails {
    pub offer_id: Uuid,
    #[serde(rename = "retailer_code")]
    pub rc: RetailerCode,
    pub source: SourceType,
    pub storage: OfferStorageMetadata,
    pub acquired_at: DateTime<Utc>,
}

impl Command for StructuralizeGraphQlOfferDetails {
    const NAME: &'static str = "StructuralizeGraphQlOfferDetails";
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct GraphQlOfferDetailsStructuralized {
    pub offer_id: Uuid,
    #[serde(rename = "retailer_code")]
    pub rc: RetailerCode,
    pub source: SourceType,
    pub storage: OfferStorageMetadata,
    pub acquired_at: DateTime<Utc>,
}

impl Event for GraphQlOfferDetailsStructuralized {
    const NAME: &'static str = "GraphQlOfferDetailsStructuralized";
}

pub(in crate::steps) struct Handler {
    pub storage: ObjectStorage,
}

/// Structuralizing one extracted offer failed.
#[derive(Debug, thiserror::Error)]
pub(in crate::steps) enum StructuralizeOfferDetailsError {
    #[error("extracted offer could not be read")]
    ReadExtracted(#[source] ObjectStorageError),
    #[error(transparent)]
    Extractor(#[from] ExtractorError),
    #[error("structuralized offer could not be stored")]
    Store(#[source] ObjectStorageError),
}

impl Handle for Handler {
    type Command = StructuralizeGraphQlOfferDetails;
    type Event = GraphQlOfferDetailsStructuralized;
    type Error = StructuralizeOfferDetailsError;

    fn handle(
        &self,
        cmd: StructuralizeGraphQlOfferDetails,
    ) -> Result<Vec<Self::Event>, StructuralizeOfferDetailsError> {
        let input = self
            .storage
            .get_offer(EXTRACTED_OFFERS_BUCKET, &cmd.storage)
            .map_err(StructuralizeOfferDetailsError::ReadExtracted)?;

        let document = structuralize_v2_for(cmd.rc, &input)?;

        let storage = self
            .storage
            .create_derived_offer(STRUCTURALIZED_OFFERS_BUCKET, &cmd.storage, &document)
            .map_err(StructuralizeOfferDetailsError::Store)?;

        let evt = GraphQlOfferDetailsStructuralized {
            offer_id: cmd.offer_id,
            rc: cmd.rc,
            source: cmd.source,
            acquired_at: cmd.acquired_at,
            storage,
        };

        let items = vec![evt];

        Ok(items)
    }
}
