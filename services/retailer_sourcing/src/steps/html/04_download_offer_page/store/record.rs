//! PostgreSQL mappings for downloaded offer pages.
use super::super::entity::RawOffer;
use super::super::schema::offer_details_raw;
use super::StoreError;
use crate::platform::db::Json;
use crate::platform::object_storage::OfferStorageMetadata;
use chrono::DateTime;
use chrono::Utc;
use diesel::Insertable;
use retailer_sauce::initial_fill::RequestedContext;
use retailer_sauce::prelude::MarketContext;
use uuid::Uuid;

#[derive(Insertable)]
#[diesel(table_name = offer_details_raw)]
pub(super) struct RawOfferPgRecord<'a> {
    pub requested_context: Option<Json<RequestedContext>>,
    pub context: Option<Json<MarketContext>>,
    pub id: Uuid,
    pub offer_id: Uuid,
    pub url: &'a str,
    pub acquired_at: DateTime<Utc>,
    pub storage: Json<OfferStorageMetadata>,
    pub retailer_code: String,
    pub expected_version: Option<i64>,
}

impl<'a> RawOfferPgRecord<'a> {
    pub fn new(entity: &'a RawOffer, storage: OfferStorageMetadata) -> Self {
        let raw_offer_pg_record = Self {
            requested_context: entity.requested_context.clone().map(Json),
            context: entity.context.clone().map(Json),
            id: Uuid::now_v7(),
            offer_id: entity.offer_id,
            url: &entity.url,
            acquired_at: entity.acquired_at,
            retailer_code: entity.rc.as_str(),
            storage: Json(storage),
            expected_version: entity.expected_version.map(i64::from),
        };

        raw_offer_pg_record
    }
}

pub(super) fn validate(entity: &RawOffer) -> Result<(), StoreError> {
    stored_size(entity.body.len())?;

    Ok(())
}

fn stored_size(size: usize) -> Result<i32, StoreError> {
    let output = i32::try_from(size).map_err(|_| {
        let store_error = StoreError::BodyTooLarge(size);

        store_error
    });

    output
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checks_storage_size_bounds() {
        assert_eq!(stored_size(0).unwrap(), 0);
        assert_eq!(stored_size(i32::MAX as usize).unwrap(), i32::MAX);
        assert!(matches!(
            stored_size(i32::MAX as usize + 1),
            Err(StoreError::BodyTooLarge(_))
        ));
    }
}
