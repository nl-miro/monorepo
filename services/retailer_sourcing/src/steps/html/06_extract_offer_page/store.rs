mod record;

use crate::platform::db::{Json, describe};
use crate::platform::object_storage::OfferStorageMetadata;
use crate::steps::html::_04_download_offer_page::schema::offer_details_raw;
use diesel::dsl::now;
use diesel::insert_into;
use diesel::result::Error;
use object_storage::Error as ObjectStorageError;
use offer_details_extracted::extracted_at;
use offer_details_extracted::offer_id as offer_details_extracted_offer_id;
use offer_details_extracted::storage as offer_details_extracted_storage;
use offer_details_extracted::table as offer_details_extracted_table;
use retailer_sauce::initial_fill::RequestedContext;
use retailer_sauce::prelude::MarketContext;
use serde_json::Error as SerdeJsonError;
use serde_json::to_string;

use self::record::ExtractedOfferPgRecord;
use super::entity::{ExtractedOffer, RawOffer};
use super::handler::Store;
use super::schema::offer_details_extracted;
use crate::platform::db::DbPool;
use crate::platform::object_storage::{
    self, EXTRACTED_OFFERS_BUCKET, ObjectStorage, RAW_OFFERS_BUCKET,
};
use diesel::prelude::*;
use diesel::r2d2::PoolError;
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("connection pool error")]
    Connection(#[from] PoolError),
    #[error("database error: {}", describe(.0))]
    Database(#[from] Error),
    #[error(transparent)]
    ObjectStorage(#[from] ObjectStorageError),
    #[error("serialization error")]
    Serialization(#[from] SerdeJsonError),
}

pub struct PgStore {
    pool: DbPool,
    objects: ObjectStorage,
}
impl PgStore {
    pub fn new(pool: DbPool, objects: ObjectStorage) -> Self {
        let pg_store = Self { pool, objects };

        pg_store
    }
}

impl Store for PgStore {
    fn raw_offer(
        &self,
        offer_id: Uuid,
        storage: OfferStorageMetadata,
    ) -> Result<Option<RawOffer>, StoreError> {
        let contexts = offer_details_raw::table
            .filter(offer_details_raw::offer_id.eq(offer_id))
            .filter(offer_details_raw::storage.eq(Json(storage)))
            .select((
                offer_details_raw::requested_context,
                offer_details_raw::context,
            ))
            .first::<(Option<Json<RequestedContext>>, Option<Json<MarketContext>>)>(
                &mut self.pool.get()?,
            )
            .optional()?;
        let (requested_context, context) = contexts.unwrap_or((None, None));
        let body = self.objects.get_offer(RAW_OFFERS_BUCKET, &storage)?;
        {
            let some = Some(RawOffer {
                requested_context: requested_context.map(|value| value.0),
                context: context.map(|value| value.0),
                acquired_at: storage.acquired_at,
                object_storage_id: storage.object_storage_id,
                offer_id,
                body,
            });

            return Ok(some);
        };
        //}
        // let mut connection = self.pool.get()?;
        // let record = table
        //     .filter(offer_details_raw_offer_id.eq(offer_id))
        //     .select((offer_details_raw_offer_id, offer_details_raw_storage))
        //     .first::<RawOfferPgRecord>(&mut connection)
        //     .optional()?;
        // drop(connection);
        // record
        //     .map(|record| {
        //         let body = self
        //             .objects
        //             .get_offer(RAW_OFFERS_BUCKET, &record.storage.0)?;
        //         record.into_entity(body)
        //     })
        //     .transpose()
    }

    fn store_extracted_offer(
        &self,
        entity: &ExtractedOffer,
    ) -> Result<OfferStorageMetadata, StoreError> {
        let body = to_string(&entity.document)?;
        let storage =
            self.objects
                .create_offer(EXTRACTED_OFFERS_BUCKET, &body, entity.acquired_at)?;
        let record = ExtractedOfferPgRecord::new(entity, storage);
        insert_into(offer_details_extracted_table)
            .values(&record)
            .on_conflict(offer_details_extracted_offer_id)
            .do_update()
            .set((
                extracted_at.eq(now),
                offer_details_extracted_storage.eq(&record.storage),
            ))
            .execute(&mut self.pool.get()?)?;

        Ok(storage)
    }
}
