//! Record the structuralized artifact's import messages for the offers inbox.

use super::_10_structuralize_offer_details::GraphQlOfferDetailsStructuralized;
use crate::platform::bus::{Event, EventContext, Listen};
use crate::platform::db::DbPool;
use crate::platform::logging::DECISIONS_TARGET;
use crate::platform::object_storage::Error as ObjectStorageError;
use crate::platform::object_storage::{ObjectStorage, STRUCTURALIZED_OFFERS_BUCKET};
use crate::platform::outbox::{OutgoingMessage, RecordError, record};
use crate::steps::prelude::{ConversionError, shopify_imports};
use diesel::r2d2::PoolError;
use serde_json::to_string;
use tracing::info_span;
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
        let span = info_span!(target: DECISIONS_TARGET, "prepare_offer_imports",
            event_id = %context.event_id, offer_id = %event.offer_id,
            object_storage_id = %source.object_storage_id);
        let _entered = span.enter();

        let imports = shopify_imports(&body, event.rc, source.acquired_at)?;
        let mut messages = Vec::with_capacity(imports.len());
        for (variant_id, import) in imports {
            messages.push(OutgoingMessage {
                id: Uuid::new_v5(&source.object_storage_id, &variant_id.to_be_bytes()),
                payload: to_string(&import)?,
                routing_key: "offers",
                event_type: GraphQlOfferDetailsStructuralized::NAME,
            });
        }
        let mut conn = self.pool.get()?;

        Ok(record(&mut conn, &messages, context)?)
    }
}
