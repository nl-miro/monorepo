use super::SitemapHtmlDetailsInitialFillSaga;
use super::saga::SitemapHtmlDetailsCommand;
use crate::platform::bus::{EventCommand, EventContext};
use crate::saga::record::DieselPgSagaRecord;
use crate::steps::prelude::{SitemapConsolidated, SitemapProcessed, SitemapRetrieved};
use retailer_sauce::retailers::config::offer_details::SourcingStrategy;
use serde_json::{Value, from_str, from_value, json};
use shared::retailer::RetailerCode;
use uuid::Uuid;

fn assert_command(command: SitemapHtmlDetailsCommand, name: &str, payload: Value) {
    let id = Uuid::now_v7();
    let context = EventContext {
        event_id: Uuid::now_v7(),
        correlation_id: Some(id),
        causation_id: None,
        source: None,
    };
    let envelope = command.into_envelope(id, "test", &context).unwrap();
    assert_eq!(envelope.command.command_type, name);
    assert_eq!(
        from_str::<Value>(&envelope.command.payload).unwrap(),
        payload
    );
}

const STRATEGY: SourcingStrategy = SourcingStrategy::SitemapHtml {
    sitemap_version: 2,
    offer_details_version: 3,
};

#[test]
fn retrieves_sitemaps_expecting_the_strategy_version() {
    let saga = SitemapHtmlDetailsInitialFillSaga::new(
        Uuid::now_v7(),
        Uuid::now_v7(),
        RetailerCode::AnkerAu,
        Some(STRATEGY),
    );
    let SitemapHtmlDetailsCommand::RetrieveSitemap(command) = saga.on_initial_fill_requested()
    else {
        panic!("expected a sitemap retrieval");
    };
    assert_eq!(command.expected_version(), Some(2));

    let unversioned = SitemapHtmlDetailsInitialFillSaga::new(
        Uuid::now_v7(),
        Uuid::now_v7(),
        RetailerCode::AnkerAu,
        None,
    );
    let SitemapHtmlDetailsCommand::RetrieveSitemap(command) =
        unversioned.on_initial_fill_requested()
    else {
        panic!("expected a sitemap retrieval");
    };
    assert_eq!(command.expected_version(), None);
}

#[test]
fn record_keeps_the_strategy_and_reads_sagas_stored_without_one() {
    let saga = SitemapHtmlDetailsInitialFillSaga::new(
        Uuid::now_v7(),
        Uuid::now_v7(),
        RetailerCode::AnkerAu,
        Some(STRATEGY),
    );
    let record = DieselPgSagaRecord::try_from(saga.clone()).unwrap();
    assert_eq!(
        record.payload,
        json!({
            "retailer_code": "ankerau",
            "strategy": {"kind": "sitemap_html", "sitemap_version": 2, "offer_details_version": 3},
        })
    );
    assert_eq!(
        SitemapHtmlDetailsInitialFillSaga::try_from(record).unwrap(),
        saga
    );

    let legacy = DieselPgSagaRecord {
        saga_id: saga.saga_id(),
        correlation_id: Uuid::now_v7(),
        saga_type: SitemapHtmlDetailsInitialFillSaga::SAGA_TYPE.into(),
        payload: json!({"retailer_code": "ankerau"}),
    };
    let loaded = SitemapHtmlDetailsInitialFillSaga::try_from(legacy).unwrap();
    let SitemapHtmlDetailsCommand::RetrieveSitemap(command) = loaded.on_initial_fill_requested()
    else {
        panic!("expected a sitemap retrieval");
    };
    assert_eq!(command.expected_version(), None);
}

#[test]
fn advances_sitemaps_and_discovers_only_when_products_exist() {
    let saga = SitemapHtmlDetailsInitialFillSaga::new(
        Uuid::now_v7(),
        Uuid::now_v7(),
        RetailerCode::AnkerAu,
        None,
    );
    let retrieval = Uuid::now_v7();
    let processed = Uuid::now_v7();
    let consolidated = Uuid::now_v7();
    let retrieved = SitemapRetrieved {
        retrieval_id: retrieval,
        rc: RetailerCode::AnkerAu,
        document_count: 2,
    };
    assert_command(
        saga.on_sitemap_retrieved(retrieved),
        "ProcessSitemap",
        json!({"retrieval_id":retrieval,"retailer_code":"ankerau"}),
    );
    let parsed = SitemapProcessed {
        retrieval_id: retrieval,
        processed_sitemap_id: processed,
        rc: RetailerCode::AnkerAu,
        url_count: 3,
    };
    assert_command(
        saga.on_sitemap_processed(parsed),
        "ConsolidateSitemap",
        json!({"processed_sitemap_id":processed}),
    );
    let mut classified = SitemapConsolidated {
        retrieval_id: retrieval,
        processed_sitemap_id: processed,
        consolidated_sitemap_id: consolidated,
        rc: RetailerCode::AnkerAu,
        product_count: 2,
        catalog_count: 0,
        content_count: 1,
        not_interested_count: 0,
        unknown_count: 0,
    };
    assert_command(
        saga.on_sitemap_consolidated(classified.clone())
            .unwrap()
            .pop()
            .unwrap(),
        "DiscoverOffers",
        json!({"consolidated_sitemap_id":consolidated,"retailer_code":"ankerau","requested_contexts":[{"country":"AU","language":"EN"}]}),
    );
    classified.product_count = 0;
    assert!(saga.on_sitemap_consolidated(classified).unwrap().is_empty());
}

#[test]
fn advances_individual_offers_with_required_artifact_metadata() {
    let saga = SitemapHtmlDetailsInitialFillSaga::new(
        Uuid::now_v7(),
        Uuid::now_v7(),
        RetailerCode::AnkerAu,
        Some(STRATEGY),
    );
    let sitemap = Uuid::now_v7();

    for item in ["a", "b"] {
        let mut offer = json!({
            "consolidated_sitemap_id": sitemap,
            "offer_id": Uuid::now_v7(),
            "url": format!("https://shop.test/{item}"),
            "retailer_code": "ankerau",
        });
        let discovered = from_value(offer.clone()).unwrap();
        let mut download = offer.clone();
        download["expected_version"] = json!(3);
        assert_command(
            saga.on_offer_discovered(discovered),
            "DownloadOfferPage",
            download,
        );

        offer["acquired_at"] = json!("2026-11-25T12:00:00.123456Z");
        {
            offer["storage"] = json!({
                "acquired_at": "2026-11-25T12:00:00.123456Z",
                "content_size": 123,
                "external_id": Uuid::now_v7(),
                "object_storage_id": Uuid::now_v7(),
            });
        }
        let legacy_downloaded = from_value(offer.clone()).unwrap();
        assert_command(
            saga.on_offer_page_was_downloaded(legacy_downloaded),
            "ExtractHtmlOfferDetails",
            offer.clone(),
        );
        let mut downloaded_payload = offer.clone();
        downloaded_payload["source"] = json!({"Html":{"url":offer["url"]}});
        offer["requested_context"] = json!({"country":"AU","language":"EN"});
        offer["context"] = json!({"country":"AU","language":"EN","currency":"AUD"});
        downloaded_payload["requested_context"] = offer["requested_context"].clone();
        downloaded_payload["context"] = offer["context"].clone();
        let downloaded = from_value(downloaded_payload).unwrap();
        assert_command(
            saga.on_offer_page_was_downloaded(downloaded),
            "ExtractHtmlOfferDetails",
            offer.clone(),
        );
        let extracted = from_value(offer.clone()).unwrap();
        assert_command(
            saga.on_offer_page_was_extracted(extracted),
            "NormalizeHtmlOfferDetails",
            offer.clone(),
        );
        let normalized = from_value(offer.clone()).unwrap();
        assert_command(
            saga.on_offer_was_normalized(normalized),
            "StructuralizeHtmlOfferDetails",
            offer,
        );
    }
}

#[test]
fn sitemap_and_offer_page_commands_use_their_own_wire_type_and_event_metadata() {
    let saga_id = Uuid::now_v7();
    let context = EventContext {
        event_id: Uuid::now_v7(),
        correlation_id: Some(saga_id),
        causation_id: None,
        source: None,
    };
    let check = |command: SitemapHtmlDetailsCommand, name: &str, payload: &Value| {
        let envelope = command
            .into_envelope(saga_id, "TestEvent", &context)
            .unwrap();
        assert_eq!(envelope.command.command_type, name);
        assert_eq!(
            from_str::<Value>(&envelope.command.payload).unwrap(),
            *payload
        );
        let metadata = envelope.metadata.unwrap();
        assert_eq!(metadata.command_id.get_version_num(), 7);
        assert_eq!(metadata.correlation_id, Some(saga_id));
        assert_eq!(metadata.causation_id, Some(context.event_id));
        assert_eq!(metadata.source.as_deref(), Some("event:TestEvent"));
    };

    let retrieval = json!({"retrieval_id": Uuid::now_v7(), "retailer_code": "ankerau"});
    check(
        SitemapHtmlDetailsCommand::RetrieveSitemap(from_value(retrieval.clone()).unwrap()),
        "RetrieveSitemap",
        &retrieval,
    );
    check(
        SitemapHtmlDetailsCommand::ProcessSitemap(from_value(retrieval.clone()).unwrap()),
        "ProcessSitemap",
        &retrieval,
    );

    let processed = json!({"processed_sitemap_id": Uuid::now_v7()});
    check(
        SitemapHtmlDetailsCommand::ConsolidateSitemap(from_value(processed.clone()).unwrap()),
        "ConsolidateSitemap",
        &processed,
    );

    let discovery = json!({
        "consolidated_sitemap_id": Uuid::now_v7(), "retailer_code": "ankerau",
    });
    check(
        SitemapHtmlDetailsCommand::DiscoverOffers(from_value(discovery.clone()).unwrap()),
        "DiscoverOffers",
        &discovery,
    );

    let download = json!({
        "offer_id": Uuid::now_v7(), "consolidated_sitemap_id": Uuid::now_v7(),
        "retailer_code": "ankerau", "url": "https://example.com/item",
    });
    check(
        SitemapHtmlDetailsCommand::DownloadOfferPage(from_value(download.clone()).unwrap()),
        "DownloadOfferPage",
        &download,
    );

    let offer = json!({
        "offer_id": Uuid::now_v7(), "consolidated_sitemap_id": Uuid::now_v7(),
        "retailer_code": "ankerau", "url": "https://example.com/item",
        "storage": { "acquired_at": "2026-11-25T12:00:00.123456Z", "content_size": 123, "external_id": Uuid::now_v7(), "object_storage_id": Uuid::now_v7() },
        "acquired_at": "2026-11-25T12:00:00.123456Z",
    });
    check(
        SitemapHtmlDetailsCommand::ExtractHtmlOfferDetails(from_value(offer.clone()).unwrap()),
        "ExtractHtmlOfferDetails",
        &offer,
    );
    check(
        SitemapHtmlDetailsCommand::NormalizeHtmlOfferDetails(from_value(offer.clone()).unwrap()),
        "NormalizeHtmlOfferDetails",
        &offer,
    );
    check(
        SitemapHtmlDetailsCommand::StructuralizeHtmlOfferDetails(
            from_value(offer.clone()).unwrap(),
        ),
        "StructuralizeHtmlOfferDetails",
        &offer,
    );
}
