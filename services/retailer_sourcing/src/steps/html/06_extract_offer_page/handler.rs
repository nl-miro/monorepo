use crate::platform::object_storage::Error as PlatformObjectStorageError;
use crate::platform::object_storage::OfferStorageMetadata;
use serde_json::Error as SerdeJsonError;
use serde_json::from_str;
use tracing::debug;
use tracing::info;

use serde_json::Value;
use shared::retailer::RetailerCode;
use uuid::Uuid;

use super::command::ExtractHtmlOfferDetails;
use super::entity::{ExtractedOffer, RawOffer};
use super::event::HtmlOfferDetailsExtracted;
use super::store::StoreError;
use crate::platform::bus::Handle;
use crate::steps::html::{RetailerStepError, Retailers};

/// The storage this slice needs.
pub trait Store: Send + Sync + 'static {
    /// The offer's downloaded page.
    fn raw_offer(
        &self,
        offer_id: Uuid,
        storage: OfferStorageMetadata,
    ) -> Result<Option<RawOffer>, StoreError>;

    /// Stores the extracted JSON, replacing any stored for the offer before.
    fn store_extracted_offer(
        &self,
        entity: &ExtractedOffer,
    ) -> Result<OfferStorageMetadata, StoreError>;
}

/// The retailer step this slice runs.
pub trait Extract: Send + Sync + 'static {
    fn extract(&self, rc: RetailerCode, input: &str) -> Result<String, RetailerStepError>;
}

impl Extract for Retailers {
    fn extract(&self, rc: RetailerCode, input: &str) -> Result<String, RetailerStepError> {
        Retailers::extract(*self, rc, input)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum HandlerError {
    #[error("command context conflicts with its stored raw artifact")]
    ConflictingContext,
    #[error(transparent)]
    Store(#[from] StoreError),

    #[error("no downloaded page for offer {0}")]
    MissingInput(Uuid),

    #[error("extracting offer {offer_id} failed")]
    Step {
        offer_id: Uuid,
        #[source]
        source: RetailerStepError,
    },

    #[error("the extracted JSON of offer {offer_id} is not JSON")]
    NotJson {
        offer_id: Uuid,
        source: SerdeJsonError,
    },
}

pub struct Handler<S, R> {
    store: S,
    retailers: R,
}

impl<S, R> Handler<S, R> {
    pub fn new(store: S, retailers: R) -> Self {
        let handler = Self { store, retailers };

        handler
    }
}

impl<S: Store, R: Extract> Handle for Handler<S, R> {
    type Command = ExtractHtmlOfferDetails;
    type Event = HtmlOfferDetailsExtracted;
    type Error = HandlerError;

    fn handle(
        &self,
        command: ExtractHtmlOfferDetails,
    ) -> Result<Vec<HtmlOfferDetailsExtracted>, HandlerError> {
        let input = self
            .store
            .raw_offer(command.offer_id, command.storage)?
            .ok_or(HandlerError::MissingInput(command.offer_id))?;
        if command
            .requested_context
            .as_ref()
            .zip(input.requested_context.as_ref())
            .is_some_and(|(requested, stored)| requested != stored)
            || command
                .context
                .as_ref()
                .zip(input.context.as_ref())
                .is_some_and(|(context, stored)| context != stored)
        {
            return Err(HandlerError::ConflictingContext);
        }
        // The input must be the artifact acquired at the time the command carries.
        if input.acquired_at != command.acquired_at {
            {
                let handler_error = HandlerError::Store(StoreError::ObjectStorage(
                    PlatformObjectStorageError::InvalidRecord,
                ));

                return Err(handler_error);
            };
        }

        // A failure fails the command, so the bus retries it later.
        debug!(object_storage_id = %input.object_storage_id, "input object loaded");
        let output = self
            .retailers
            .extract(command.rc, &input.body)
            .map_err(|source| {
                let step = HandlerError::Step {
                    offer_id: command.offer_id,
                    source,
                };

                step
            })?;

        let document: Value = from_str(&output).map_err(|source| {
            let not_json = HandlerError::NotJson {
                offer_id: command.offer_id,
                source,
            };

            not_json
        })?;

        let stored = self.store.store_extracted_offer(&ExtractedOffer {
            acquired_at: command.acquired_at,
            offer_id: input.offer_id,
            document,
        })?;
        info!(
            object_storage_id = %stored.object_storage_id,
            offer_id = %command.offer_id,
            url = %command.url,
            bytes = output.len(),
            "offer page extracted"
        );

        let items = vec![HtmlOfferDetailsExtracted {
            requested_context: command
                .requested_context
                .clone()
                .or(input.requested_context.clone()),
            context: command.context.clone().or(input.context.clone()),
            storage: Some(stored),
            acquired_at: command.acquired_at,
            offer_id: command.offer_id,
            consolidated_sitemap_id: command.consolidated_sitemap_id,
            rc: command.rc,
            url: command.url,
        }];

        Ok(items)
    }
}

#[cfg(test)]
mod tests {
    use crate::platform::object_storage::Error as PlatformObjectStorageError2;
    use crate::platform::object_storage::OfferStorageMetadata as PlatformObjectStorageOfferStorageMetadata;
    use chrono::{DateTime, Utc};
    use serde_json::from_str as serde_json_from_str;
    use serde_json::from_value;
    use serde_json::json as serde_json_json;
    use serde_json::to_value;
    use uuid::Uuid as UuidUuid;

    use std::sync::Mutex;

    use super::*;

    const URL: &str = "https://shop.test/products/a";
    const ACQUIRED_AT: DateTime<Utc> = DateTime::from_timestamp_nanos(1_761_480_000_123_456_000);

    #[derive(Default)]
    struct FakeStore {
        fail: bool,
        input: Option<&'static str>,
        stored: Mutex<Vec<(Uuid, Value)>>,
    }

    impl FakeStore {
        fn with_input() -> Self {
            let fake_store = Self {
                input: Some("<html>offer</html>"),
                ..Self::default()
            };

            fake_store
        }
    }

    impl Store for FakeStore {
        fn raw_offer(
            &self,
            offer_id: Uuid,
            storage: PlatformObjectStorageOfferStorageMetadata,
        ) -> Result<Option<RawOffer>, StoreError> {
            Ok(self.input.map(|input| {
                let raw_offer = RawOffer {
                    requested_context: None,
                    context: None,
                    acquired_at: storage.acquired_at,
                    object_storage_id: UuidUuid::now_v7(),
                    offer_id,
                    body: input.to_string(),
                };

                raw_offer
            }))
        }

        fn store_extracted_offer(
            &self,
            entity: &ExtractedOffer,
        ) -> Result<PlatformObjectStorageOfferStorageMetadata, StoreError> {
            if self.fail {
                {
                    let store_error =
                        StoreError::ObjectStorage(PlatformObjectStorageError2::InvalidRecord);

                    return Err(store_error);
                };
            }

            self.stored
                .lock()
                .unwrap()
                .push((entity.offer_id, entity.document.clone()));
            let platform_object_storage_offer_storage_metadata =
                PlatformObjectStorageOfferStorageMetadata {
                    acquired_at: entity.acquired_at,
                    content_size: 0,
                    external_id: Uuid::nil(),
                    object_storage_id: Uuid::nil(),
                };

            Ok(platform_object_storage_offer_storage_metadata)
        }
    }

    /// Returns one output, or fails every call.
    struct FakeStep(Option<&'static str>);

    impl Extract for FakeStep {
        fn extract(&self, _: RetailerCode, _: &str) -> Result<String, RetailerStepError> {
            let output = self.0.map(str::to_string).ok_or_else(|| {
                let retailer_step_error = RetailerStepError::Panicked("broken".to_string());

                retailer_step_error
            });

            output
        }
    }

    fn command() -> ExtractHtmlOfferDetails {
        let extract_html_offer_details = ExtractHtmlOfferDetails {
            requested_context: None,
            context: None,
            storage: PlatformObjectStorageOfferStorageMetadata {
                acquired_at: ACQUIRED_AT,
                object_storage_id: Uuid::now_v7(),
                external_id: Uuid::now_v7(),
                content_size: 0,
            },
            acquired_at: ACQUIRED_AT,
            offer_id: Uuid::now_v7(),
            consolidated_sitemap_id: Uuid::now_v7(),
            rc: RetailerCode::AnkerAu,
            url: URL.to_string(),
        };

        extract_html_offer_details
    }

    #[test]
    fn extracts_and_stores_the_page() {
        let handler = Handler::new(
            FakeStore::with_input(),
            FakeStep(Some(r#"{"name":"offer"}"#)),
        );
        let command = command();

        let events = handler.handle(command.clone()).unwrap();

        assert_eq!(
            events,
            vec![HtmlOfferDetailsExtracted {
                requested_context: None,
                context: None,
                storage: events[0].storage,
                acquired_at: ACQUIRED_AT,
                offer_id: command.offer_id,
                consolidated_sitemap_id: command.consolidated_sitemap_id,
                rc: RetailerCode::AnkerAu,
                url: URL.to_string(),
            }]
        );
        assert_eq!(
            *handler.store.stored.lock().unwrap(),
            vec![(
                command.offer_id,
                serde_json_from_str::<Value>(r#"{"name":"offer"}"#).unwrap()
            )]
        );
    }

    #[test]
    fn fails_when_the_input_is_missing() {
        let handler = Handler::new(FakeStore::default(), FakeStep(Some(r#"{"name":"offer"}"#)));
        let command = command();

        let error = handler.handle(command.clone()).unwrap_err();

        assert!(matches!(error, HandlerError::MissingInput(id) if id == command.offer_id));
        assert!(handler.store.stored.lock().unwrap().is_empty());
    }

    #[test]
    fn fails_when_the_retailer_step_fails() {
        let handler = Handler::new(FakeStore::with_input(), FakeStep(None));

        let error = handler.handle(command()).unwrap_err();

        assert!(matches!(
            error,
            HandlerError::Step { source: RetailerStepError::Panicked(ref message), .. } if message == "broken"
        ));
        assert!(handler.store.stored.lock().unwrap().is_empty());
    }

    #[test]
    fn fails_when_the_output_is_not_json() {
        let handler = Handler::new(FakeStore::with_input(), FakeStep(Some("not json")));

        let error = handler.handle(command()).unwrap_err();

        assert!(matches!(error, HandlerError::NotJson { .. }));
        assert!(handler.store.stored.lock().unwrap().is_empty());
    }

    #[test]
    fn storage_failure_prevents_success_events() {
        let mut store = FakeStore::with_input();
        store.fail = true;
        let handler = Handler::new(store, FakeStep(Some("{}")));
        assert!(handler.handle(command()).is_err());
    }
    #[test]
    fn acquisition_time_survives_processing_and_inconsistent_provenance_fails() {
        let handler = Handler::new(
            FakeStore::with_input(),
            FakeStep(Some(r#"{"name":"offer"}"#)),
        );
        let mut command = command();
        for storage in [None, Some(serde_json_json!(null))] {
            let mut payload = to_value(&command).unwrap();
            payload.as_object_mut().unwrap().remove("storage");
            if let Some(storage) = storage {
                payload["storage"] = storage;
            }
            assert!(from_value::<ExtractHtmlOfferDetails>(payload).is_err());
        }
        let mut json = to_value(&command).unwrap();
        json.as_object_mut().unwrap().remove("acquired_at");
        assert!(from_value::<ExtractHtmlOfferDetails>(json.clone()).is_err());
        json["acquired_at"] = serde_json_json!("bad");
        assert!(from_value::<ExtractHtmlOfferDetails>(json).is_err());
        let time = DateTime::from_timestamp_micros(1_700_000_000_123_456).unwrap();
        command.storage = PlatformObjectStorageOfferStorageMetadata {
            acquired_at: time,
            object_storage_id: Uuid::now_v7(),
            external_id: Uuid::now_v7(),
            content_size: 10,
        };
        assert!(handler.handle(command.clone()).is_err());
        command.acquired_at = time;
        let events = handler.handle(command.clone()).unwrap();
        assert_eq!(events[0].acquired_at, time);
        assert_eq!(events[0].storage.unwrap().acquired_at, time);
    }
}
