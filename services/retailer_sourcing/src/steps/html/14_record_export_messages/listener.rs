use serde_json::Error as SerdeJsonError;
use serde_json::to_string;
use tracing::info;

use diesel::r2d2::PoolError;
use uuid::Uuid;

use crate::platform::bus::{Event, EventContext, Listen};
use crate::platform::outbox::{OutgoingMessage, RecordError};
use crate::steps::prelude::{ExportStoreError, OfferExport, OfferExportWasPrepared};

/// The offers service's inbox destination.
const ROUTING_KEY: &str = "offers";

pub(super) trait Store: Send + Sync + 'static {
    /// The completed export, or `None` while it is missing or still pending.
    fn load(&self, id: Uuid) -> Result<Option<OfferExport>, StoreError>;
    fn record(
        &self,
        messages: &[OutgoingMessage],
        context: &EventContext,
    ) -> Result<(), StoreError>;
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("connection pool error")]
    Connection(#[from] PoolError),
    #[error(transparent)]
    Export(#[from] ExportStoreError),
    #[error(transparent)]
    Record(#[from] RecordError),
}

#[derive(Debug, thiserror::Error)]
pub enum ListenerError {
    #[error("offer export {0} is not completed")]
    NotCompleted(Uuid),
    #[error("offer export {0} does not match the event's source or schema")]
    Mismatch(Uuid),
    #[error("offer export {0} payload serialization failed: {1}")]
    Serialization(Uuid, SerdeJsonError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

pub(super) struct Listener<S> {
    store: S,
}

impl<S> Listener<S> {
    pub fn new(store: S) -> Self {
        let listener = Self { store };

        listener
    }
}

impl<S: Store> Listen for Listener<S> {
    type Event = OfferExportWasPrepared;
    type Error = ListenerError;
    const NAME: &'static str = "RecordOfferExportMessages";

    fn listen(&self, event: Self::Event, context: &EventContext) -> Result<(), Self::Error> {
        let export_id = event.export_id;
        // The event names an immutable snapshot; never the latest source data.
        let export = self
            .store
            .load(export_id)?
            .ok_or(ListenerError::NotCompleted(export_id))?;
        if !export.valid_schema() || export.id != export_id || export.source != event.source {
            {
                let listener_error = ListenerError::Mismatch(export_id);

                return Err(listener_error);
            };
        }
        let messages = export
            .entries
            .iter()
            .map(|entry| {
                let outgoing_message = OutgoingMessage {
                    id: entry.id,
                    payload: to_string(&entry.payload).map_err(|error| {
                        let listener_error = ListenerError::Serialization(export_id, error);

                        listener_error
                    })?,
                    routing_key: ROUTING_KEY,
                    event_type: OfferExportWasPrepared::NAME,
                };

                Ok(outgoing_message)
            })
            .collect::<Result<Vec<_>, ListenerError>>()?;
        self.store.record(&messages, context)?;
        info!(
            %export_id,
            offer_id = %export.source.offer_id,
            recorded = messages.len(),
            excluded = export.exclusions.len(),
            "offer export recorded for delivery"
        );

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::from_str;
    use serde_json::from_value;
    use shared::retailer::RetailerCode;

    use std::sync::Mutex;

    use money::Money;
    use serde_json::{Value, json};

    use super::*;
    use crate::steps::prelude::export_testing::{
        ExclusionReason, ExportEntry, ExportExclusion, OfferImport, source,
    };

    #[derive(Default)]
    struct FakeStore {
        export: Option<OfferExport>,
        fail_load: bool,
        fail_record: bool,
        recorded: Mutex<Vec<(Vec<OutgoingMessage>, EventContext)>>,
    }

    impl Store for FakeStore {
        fn load(&self, id: Uuid) -> Result<Option<OfferExport>, StoreError> {
            if self.fail_load {
                {
                    let output = ExportStoreError::InvalidRecord.into();

                    return Err(output);
                };
            }
            let output = self.export.clone().filter(|export| {
                let output = export.id == id;

                output
            });

            Ok(output)
        }

        fn record(
            &self,
            messages: &[OutgoingMessage],
            context: &EventContext,
        ) -> Result<(), StoreError> {
            if self.fail_record {
                {
                    let output = RecordError::Conflict(messages[0].id).into();

                    return Err(output);
                };
            }
            self.recorded
                .lock()
                .unwrap()
                .push((messages.to_vec(), context.clone()));

            Ok(())
        }
    }

    fn entry(variation_index: usize, amount: i64) -> ExportEntry {
        let export_entry = ExportEntry {
            id: Uuid::now_v7(),
            variation_index,
            payload: OfferImport {
                was_price: Default::default(),
                availability: Default::default(),
                item_condition: Default::default(),
                content: None,
                gtin: None,
                sku: None,
                external_identifiers: vec![],
                localization: Some(Default::default()),
                acquired_at: source().storage.acquired_at,
                images: vec![],
                rc: RetailerCode::AnkerAu,
                title: "USB charger".into(),
                price: Some(
                    from_value::<Money>(json!({"amount": amount, "currency": "AUD"})).unwrap(),
                ),
                url: format!("https://shop.example/Charger?variant={variation_index}#details"),
            },
        };

        export_entry
    }

    fn export(entries: Vec<ExportEntry>, exclusions: Vec<ExportExclusion>) -> OfferExport {
        let offer_export = OfferExport {
            id: Uuid::now_v7(),
            source: source(),
            entries,
            exclusions,
        };

        offer_export
    }

    fn event(export: &OfferExport) -> OfferExportWasPrepared {
        let offer_export_was_prepared = OfferExportWasPrepared {
            export_id: export.id,
            source: export.source.clone(),
        };

        offer_export_was_prepared
    }

    fn context() -> EventContext {
        let event_context = EventContext {
            event_id: Uuid::now_v7(),
            correlation_id: Some(Uuid::now_v7()),
            causation_id: Some(Uuid::now_v7()),
            source: Some("event:HtmlOfferDetailsStructuralized".into()),
        };

        event_context
    }

    fn listener(export: OfferExport) -> Listener<FakeStore> {
        let listener = Listener::new(FakeStore {
            export: Some(export),
            ..Default::default()
        });

        listener
    }

    #[test]
    fn records_one_message_per_entry_and_none_for_exclusions() {
        let exclusion = ExportExclusion {
            variation_index: 1,
            url: "https://shop.example/Charger?variant=1".into(),
            reason: ExclusionReason::MissingPrice,
        };

        for (entries, exclusions) in [
            (vec![], vec![]),
            (vec![], vec![exclusion.clone()]),
            (vec![entry(0, 1999)], vec![]),
            (vec![entry(0, 1999), entry(2, 0)], vec![exclusion]),
        ] {
            let export = export(entries, exclusions);
            let listener = listener(export.clone());
            let context = context();

            listener.listen(event(&export), &context).unwrap();

            let recorded = listener.store.recorded.lock().unwrap();
            assert_eq!(recorded.len(), 1);
            let (messages, recorded_context) = &recorded[0];
            assert_eq!(recorded_context, &context);
            assert_eq!(messages.len(), export.entries.len());

            for (message, entry) in messages.iter().zip(&export.entries) {
                assert_eq!(message.id, entry.id);
                assert_eq!(message.routing_key, "offers");
                assert_eq!(message.event_type, "OfferExportWasPrepared");
                assert_eq!(
                    from_str::<OfferImport>(&message.payload).unwrap(),
                    entry.payload
                );
            }
        }
    }

    #[test]
    fn payload_is_the_bare_import_command() {
        let export = export(vec![entry(0, 1999)], vec![]);
        let listener = listener(export.clone());

        listener.listen(event(&export), &context()).unwrap();

        let recorded = listener.store.recorded.lock().unwrap();
        let payload: Value = from_str(&recorded[0].0[0].payload).unwrap();
        assert_eq!(
            payload,
            json!({
                "retailer_code": "ankerau",
                "title": "USB charger",
                "price": {"amount": 1999, "currency": "AUD"},
                "url": "https://shop.example/Charger?variant=0#details",
                "acquired_at": "2026-10-26T12:00:00.123456Z",
                "external_identifiers": [],
                "gtin": null, "sku": null, "content": null,
                "was_price": null, "availability": null, "item_condition": null,
                "localization": {"target_market": null, "language": null},
                "images": []
            })
        );
    }

    #[test]
    fn a_missing_or_pending_export_fails() {
        let export = export(vec![entry(0, 1999)], vec![]);
        let listener = Listener::new(FakeStore::default());

        let error = listener.listen(event(&export), &context()).unwrap_err();

        assert!(matches!(error, ListenerError::NotCompleted(id) if id == export.id));
        assert!(listener.store.recorded.lock().unwrap().is_empty());
    }

    #[test]
    fn store_failures_fail_the_event() {
        let export = export(vec![entry(0, 1999)], vec![]);

        for (fail_load, fail_record) in [(true, false), (false, true)] {
            let listener = Listener::new(FakeStore {
                export: Some(export.clone()),
                fail_load,
                fail_record,
                ..Default::default()
            });

            let error = listener.listen(event(&export), &context()).unwrap_err();

            assert!(matches!(error, ListenerError::Store(_)), "{error}");
            assert!(listener.store.recorded.lock().unwrap().is_empty());
        }
    }

    #[test]
    fn an_invalid_snapshot_or_different_source_records_nothing() {
        let export = export(vec![entry(0, 1999)], vec![]);
        let mut other_source = event(&export);
        other_source.source.offer_id = Uuid::now_v7();
        let mut other_snapshot = export.clone();
        other_snapshot.entries[0].payload.acquired_at = "2026-10-26T12:00:01Z".parse().unwrap();

        let listener = listener(export.clone());
        assert!(matches!(
            listener.listen(other_source, &context()).unwrap_err(),
            ListenerError::Mismatch(_)
        ));
        let mismatched = self::listener(other_snapshot);
        assert!(matches!(
            mismatched.listen(event(&export), &context()).unwrap_err(),
            ListenerError::Mismatch(_)
        ));
        assert!(listener.store.recorded.lock().unwrap().is_empty());
        assert!(mismatched.store.recorded.lock().unwrap().is_empty());
    }
}
