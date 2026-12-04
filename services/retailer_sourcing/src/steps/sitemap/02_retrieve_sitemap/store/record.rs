//! Local metadata for a body stored in object storage.
use crate::platform::db::Json;
use crate::platform::object_storage::ObjectStorageMetadata;
use chrono::{DateTime, Utc};
use diesel::Insertable;
use uuid::Uuid;

use super::super::entity::{RetrievedSitemapDocument, StoredSitemapDocument};
use super::super::schema::sitemaps_raw;
use super::StoreError;

#[derive(Insertable)]
#[diesel(table_name = sitemaps_raw)]
pub(super) struct RawSitemapDocumentPgRecord<'a> {
    pub id: Uuid,
    pub retrieval_id: Uuid,
    pub url: &'a str,
    pub last_modified: Option<DateTime<Utc>>,
    pub storage: Json<ObjectStorageMetadata>,
    pub fetched_at: DateTime<Utc>,
    pub expected_version: Option<i64>,
}

pub(super) fn validate(document: &RetrievedSitemapDocument) -> Result<(), StoreError> {
    let raw = &document.document;
    i32::try_from(raw.body_size).map_err(|_| {
        let store_error = StoreError::BodyTooLarge(raw.body_size);

        store_error
    })?;
    if raw.body_size != raw.body.len() {
        return Err(StoreError::InvalidBodySize);
    }

    Ok(())
}

impl<'a> From<&'a StoredSitemapDocument> for RawSitemapDocumentPgRecord<'a> {
    fn from(stored: &'a StoredSitemapDocument) -> Self {
        let entity = &stored.sitemap;
        let raw_sitemap_document_pg_record = Self {
            id: entity.id,
            retrieval_id: entity.retrieval_id,
            url: &entity.document.url,
            last_modified: entity.document.last_modified,
            storage: Json(ObjectStorageMetadata {
                content_size: entity.document.body.len() as u64,
                object_storage_id: stored.object_storage_id,
            }),
            fetched_at: entity.fetched_at,
            expected_version: entity.expected_version.map(i64::from),
        };

        raw_sitemap_document_pg_record
    }
}
