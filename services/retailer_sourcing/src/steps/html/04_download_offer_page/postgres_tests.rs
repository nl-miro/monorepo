use chrono::{DateTime, Utc};
use money::Currency;
use retailer_sauce::initial_fill::RequestedContext;
use retailer_sauce::prelude::MarketContext;
use retailer_sauce::prelude::{Country, Language};
use serde_json::{from_value, to_value};
use std::sync::Barrier;
use std::thread::scope as std_thread_scope;

use super::command::DownloadOfferPage;
use super::entity::RawOffer;
use super::handler::{FetchOfferPage, Handler, Store};
use super::store::PgStore;
use crate::platform::http::FetchError;
use crate::platform::object_storage::{ObjectStorage, OfferStorageMetadata, RAW_OFFERS_BUCKET};
use crate::platform::test_db::{Database, json_query};
use crate::platform::test_objects::Server;
use diesel::connection::SimpleConnection;
use shared::retailer::RetailerCode;
use uuid::Uuid;

const ROW: &str = "SELECT to_jsonb(o) AS value FROM offer_details_raw o";
fn entity() -> RawOffer {
    let raw_offer = RawOffer {
        requested_context: None,
        context: None,
        acquired_at: "2020-01-01T00:00:00.000001Z".parse().unwrap(),
        offer_id: Uuid::now_v7(),
        rc: RetailerCode::AnkerAu,
        url: "https://shop.test/a".into(),
        expected_version: Some(1),
        body: "ž 🔎".into(),
    };

    raw_offer
}

pub(super) fn verify_round_trip(db: &Database, objects: ObjectStorage) {
    let store = PgStore::new(db.pool.clone(), objects.clone());
    let mut conn = db.pool.get().unwrap();
    let mut entity = entity();
    entity.requested_context = Some(RequestedContext {
        country: Some(Country::Australia),
        language: Language::EN,
        currency: None,
        observed_country: None,
    });
    entity.context = Some(MarketContext::new(
        Country::Australia,
        Language::EN,
        Currency::AUD,
    ));
    let stored = store.store_raw_offer(&entity).unwrap();
    assert_eq!(stored.content_size, entity.body.len() as u64);
    let before = json_query(&mut conn, ROW);
    assert_eq!(
        before["requested_context"],
        to_value(&entity.requested_context).unwrap()
    );
    assert_eq!(before["context"], to_value(&entity.context).unwrap());
    assert_eq!(before["expected_version"], 1);
    assert_eq!(
        before["storage"]["object_storage_id"],
        stored.object_storage_id.to_string()
    );
    let storage: OfferStorageMetadata = from_value(before["storage"].clone()).unwrap();
    assert_eq!(
        objects.get_offer(RAW_OFFERS_BUCKET, &storage).unwrap(),
        entity.body
    );
    entity.body = "replacement 🔎".into();
    entity.requested_context = None;
    entity.context = None;
    entity.rc = RetailerCode::UgreenCa;
    entity.acquired_at = "2021-01-01T00:00:00.000002Z".parse().unwrap();
    store.store_raw_offer(&entity).unwrap();
    let after = json_query(&mut conn, ROW);
    assert!(after["context"].is_null());
    assert!(after["requested_context"].is_null());
    assert_eq!(after["id"], before["id"]);
    assert_eq!(after["offer_id"], entity.offer_id.to_string());
    assert_eq!(after["retailer_code"], "ugreenca");
    assert_eq!(after["url"], entity.url);
    assert_ne!(
        after["storage"]["external_id"],
        before["storage"]["external_id"]
    );
    assert_ne!(
        after["storage"]["object_storage_id"],
        before["storage"]["object_storage_id"]
    );
    let storage: OfferStorageMetadata = from_value(after["storage"].clone()).unwrap();
    assert_eq!(storage.content_size, entity.body.len() as u64);
    assert_eq!(storage.acquired_at, entity.acquired_at);
    assert_eq!(
        from_value::<DateTime<Utc>>(after["acquired_at"].clone()).unwrap(),
        entity.acquired_at
    );
    assert_eq!(
        objects.get_offer(RAW_OFFERS_BUCKET, &storage).unwrap(),
        entity.body
    );
}

#[test]
#[ignore = "requires DATABASE_URL_TEST; run make test-postgres"]
fn postgres_download_entity_preserves_upsert_identity_and_atomicity() {
    let db = Database::new();
    let server = Server::new();
    verify_round_trip(&db, server.client());
}

#[test]
#[ignore = "requires DATABASE_URL_TEST; run make test-postgres"]
fn postgres_failures_preserve_local_state() {
    let db = Database::new();
    let server = Server::new();
    let store = PgStore::new(db.pool.clone(), server.client());
    let mut conn = db.pool.get().unwrap();
    let entity = entity();

    for exists in [false, true] {
        if exists {
            store.store_raw_offer(&entity).unwrap();
        }
        let snapshot =
            "SELECT coalesce(jsonb_agg(to_jsonb(o)),'[]') AS value FROM offer_details_raw o";
        let before = json_query(&mut conn, snapshot);
        {
            let mut data = server.data.lock().unwrap();
            data.fail_create_at = Some(data.uploads.len() + 1);
        }
        assert!(store.store_raw_offer(&entity).is_err());
        assert_eq!(json_query(&mut conn, snapshot), before);
        server.data.lock().unwrap().fail_create_at = None;
        conn.batch_execute(
            "ALTER TABLE offer_details_raw ADD CONSTRAINT reject_write CHECK(false) NOT VALID",
        )
        .unwrap();
        assert!(store.store_raw_offer(&entity).is_err());
        assert_eq!(json_query(&mut conn, snapshot), before);
        conn.batch_execute("ALTER TABLE offer_details_raw DROP CONSTRAINT reject_write")
            .unwrap();
    }
}

#[test]
#[ignore = "requires DATABASE_URL_TEST; run make test-postgres"]
fn postgres_concurrent_updates_keep_identity_and_complete_references() {
    let db = Database::new();
    let server = Server::new();
    let objects = server.client();
    let store = PgStore::new(db.pool.clone(), objects.clone());
    let entity = entity();
    store.store_raw_offer(&entity).unwrap();
    let before = json_query(&mut db.pool.get().unwrap(), ROW);
    let barrier = Barrier::new(2);
    std_thread_scope(|scope| {
        for value in ["left", "right"] {
            let mut entity = entity.clone();
            entity.body = value.to_string();
            let store = &store;
            let barrier = &barrier;
            scope.spawn(move || {
                barrier.wait();
                store.store_raw_offer(&entity).unwrap();
            });
        }
    });
    let after = json_query(&mut db.pool.get().unwrap(), ROW);
    assert_eq!(before["id"], after["id"]);
    let storage: OfferStorageMetadata = from_value(after["storage"].clone()).unwrap();
    let body = objects.get_offer(RAW_OFFERS_BUCKET, &storage).unwrap();
    assert!(["left", "right"].contains(&body.as_str()));
    assert_eq!(server.data.lock().unwrap().records.len(), 3);
}

struct Page;

impl FetchOfferPage for Page {
    fn fetch(&self, _: &str) -> Result<String, FetchError> {
        let output = "<html>offer</html>".into();

        Ok(output)
    }
}

#[test]
#[ignore = "requires DATABASE_URL_TEST; run make test-postgres"]
fn postgres_download_records_one_acquisition_time_per_write() {
    let db = Database::new();
    let server = Server::new();
    let objects = server.client();
    let mut handler = Handler::new(PgStore::new(db.pool.clone(), objects.clone()), Page);
    let command = DownloadOfferPage {
        requested_context: None,
        offer_id: Uuid::now_v7(),
        consolidated_sitemap_id: Uuid::now_v7(),
        rc: RetailerCode::UgreenCa,
        url: "https://shop.test/products/a".into(),
        expected_version: None,
    };
    // Both times precede the database clock, so a column default or now() would differ.
    let clocks: [fn() -> DateTime<Utc>; 2] = [
        || {
            let output = "2020-01-01T00:00:00.000001999Z".parse().unwrap();

            output
        },
        || {
            let output = "2021-02-03T04:05:06.123456999Z".parse().unwrap();

            output
        },
    ];
    let times = ["2020-01-01T00:00:00.000001Z", "2021-02-03T04:05:06.123456Z"];
    let mut previous = None;

    for (clock, time) in clocks.into_iter().zip(times) {
        handler.clock = clock;
        let events = handler.handle_with_sleep(command.clone(), |_| {}).unwrap();
        let event = &events[0];
        let row = json_query(
            &mut db.pool.get().unwrap(),
            "SELECT to_jsonb(o) AS value FROM offer_details_raw o",
        );
        let storage: OfferStorageMetadata = from_value(row["storage"].clone()).unwrap();
        let time: DateTime<Utc> = time.parse().unwrap();
        assert_eq!(event.acquired_at, time);
        assert_eq!(event.storage, storage);
        assert_eq!(storage.acquired_at, time);
        assert_eq!(
            from_value::<DateTime<Utc>>(row["acquired_at"].clone()).unwrap(),
            time
        );
        assert_eq!(
            objects.get_offer(RAW_OFFERS_BUCKET, &storage).unwrap(),
            "<html>offer</html>"
        );
        assert_ne!(Some(storage.object_storage_id), previous);
        previous = Some(storage.object_storage_id);
    }
}
