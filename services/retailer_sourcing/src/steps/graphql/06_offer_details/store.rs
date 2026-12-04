//! Postgres rows for fetched GraphQL offer details, with their artifacts in object storage.

use chrono::{DateTime, Utc};
use diesel::insert_into;
use diesel::prelude::*;
use diesel::r2d2::PoolError;
use diesel::result::Error as DieselResultError;
use diesel::upsert::excluded;
use retailer_sauce::initial_fill::RequestedContext;
use retailer_sauce::prelude::MarketContext;
use retailer_sauce::retailers::config::offer_details::SettingsVersion;
use shared::retailer::RetailerCode;
use uuid::Uuid;

use super::BUCKET;
use super::schema::offer_details_graphql_raw;
use super::schema::offer_details_graphql_raw::{
    acquired_at, context, expected_version, offer_id, product_id, requested_context, retailer_code,
    storage, table,
};
use crate::platform::db::{DbPool, Json, describe};
use crate::platform::object_storage::OfferStorageMetadata;
use crate::platform::object_storage::{Error as ObjectStorageError, ObjectStorage};

/// Fetched offer details, independent of their database row.
#[derive(Debug, Clone)]
pub struct RawGraphQlOffer {
    pub offer_id: Uuid,
    pub rc: RetailerCode,
    pub product_id: String,
    pub requested_context: Option<RequestedContext>,
    pub context: Option<MarketContext>,
    pub acquired_at: DateTime<Utc>,
    pub expected_version: Option<SettingsVersion>,
    pub body: String,
}

/// The storage the offer details step needs.
pub trait Store: Send + Sync + 'static {
    /// Stores the artifact, replacing any artifact stored for the offer before.
    fn store(&self, raw: &RawGraphQlOffer) -> Result<OfferStorageMetadata, StoreError>;
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error(transparent)]
    ObjectStorage(#[from] ObjectStorageError),
    #[error("connection pool error")]
    Connection(#[from] PoolError),
    #[error("database error: {}", describe(.0))]
    Database(#[from] DieselResultError),
}

#[derive(Insertable)]
#[diesel(table_name = offer_details_graphql_raw)]
struct RawGraphQlOfferPgRecord<'a> {
    id: Uuid,
    offer_id: Uuid,
    product_id: &'a str,
    retailer_code: String,
    acquired_at: DateTime<Utc>,
    storage: Json<OfferStorageMetadata>,
    requested_context: Option<Json<RequestedContext>>,
    context: Option<Json<MarketContext>>,
    expected_version: Option<i64>,
}

impl<'a> RawGraphQlOfferPgRecord<'a> {
    fn new(raw: &'a RawGraphQlOffer, stored: OfferStorageMetadata) -> Self {
        let record = Self {
            id: Uuid::now_v7(),
            offer_id: raw.offer_id,
            product_id: &raw.product_id,
            retailer_code: raw.rc.as_str(),
            acquired_at: raw.acquired_at,
            storage: Json(stored),
            requested_context: raw.requested_context.clone().map(Json),
            context: raw.context.clone().map(Json),
            expected_version: raw.expected_version.map(i64::from),
        };

        record
    }
}

/// Postgres storage for this step.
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
    fn store(&self, raw: &RawGraphQlOffer) -> Result<OfferStorageMetadata, StoreError> {
        let stored = self
            .objects
            .create_offer(BUCKET, &raw.body, raw.acquired_at)?;
        let record = RawGraphQlOfferPgRecord::new(raw, stored);
        // A retried command uploads a new object and points the offer's row at it.
        insert_into(table)
            .values(&record)
            .on_conflict(offer_id)
            .do_update()
            .set((
                product_id.eq(excluded(product_id)),
                retailer_code.eq(excluded(retailer_code)),
                acquired_at.eq(excluded(acquired_at)),
                storage.eq(excluded(storage)),
                requested_context.eq(excluded(requested_context)),
                context.eq(excluded(context)),
                expected_version.eq(excluded(expected_version)),
            ))
            .execute(&mut self.pool.get()?)?;

        Ok(stored)
    }
}
