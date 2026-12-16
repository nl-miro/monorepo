use crate::platform::object_storage::OfferStorageMetadata;
use chrono::DateTime;
use chrono::Utc;
use http::OfferClient;
use http::safe_url;
use retailer_data_extractor::ExtractorError;
use retailer_data_extractor::html_context::{matches_sitemap_context, resolve_context, select_url};
use retailer_data_extractor::offer_request_for;
use retailer_data_extractor::validate_offer_download;
use retailer_sauce::html_context::HtmlContextError;
use std::thread::sleep as std_thread_sleep;
use tracing::info;

use std::time::Duration;

use super::command::DownloadOfferPage;
use super::entity::RawOffer;
use super::event::OfferPageWasDownloaded;
use super::store::StoreError;
use crate::platform::bus::Handle;
use crate::platform::http::{self, FetchError};
use crate::steps::acquired_at;
use crate::steps::prelude::SourceType;

const DOWNLOAD_OFFER_PAGE_DELAY: Duration = Duration::from_secs(6);

/// The storage this slice needs.
pub trait Store: Send + Sync + 'static {
    /// Stores the page, replacing any page stored for the offer before.
    fn store_raw_offer(&self, entity: &RawOffer) -> Result<OfferStorageMetadata, StoreError>;
}

/// Fetches the body of one offer page.
pub trait FetchOfferPage: Send + Sync + 'static {
    fn fetch(&self, url: &str) -> Result<String, FetchError>;

    fn post_json(&self, _url: &str, _body: &str) -> Result<String, FetchError> {
        let fetch_error = FetchError {
            message: "this fetcher does not support JSON POST requests".into(),
        };

        Err(fetch_error)
    }
}

impl FetchOfferPage for OfferClient {
    fn fetch(&self, url: &str) -> Result<String, FetchError> {
        self.get(url)
    }

    fn post_json(&self, url: &str, body: &str) -> Result<String, FetchError> {
        OfferClient::post_json(self, url, body)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum DownloadOfferPageError {
    #[error(transparent)]
    Context(#[from] HtmlContextError),
    #[error("offer page download failed for {}: {error}", safe_url(.url))]
    Fetch { url: String, error: FetchError },

    #[error("offer page for {} was rejected", safe_url(.url))]
    Rejected {
        url: String,
        #[source]
        source: ExtractorError,
    },

    #[error(transparent)]
    Store(#[from] StoreError),
}

pub struct Handler<S, F> {
    store: S,
    fetcher: F,
    pub(super) clock: fn() -> DateTime<Utc>,
}

impl<S, F> Handler<S, F> {
    pub fn new(store: S, fetcher: F) -> Self {
        let handler = Self {
            store,
            fetcher,
            clock: Utc::now,
        };

        handler
    }
}

impl<S: Store, F: FetchOfferPage> Handle for Handler<S, F> {
    type Command = DownloadOfferPage;
    type Event = OfferPageWasDownloaded;
    type Error = DownloadOfferPageError;

    fn handle(
        &self,
        command: DownloadOfferPage,
    ) -> Result<Vec<OfferPageWasDownloaded>, DownloadOfferPageError> {
        self.handle_with_sleep(command, std_thread_sleep)
    }
}

impl<S: Store, F: FetchOfferPage> Handler<S, F> {
    pub(super) fn handle_with_sleep(
        &self,
        command: DownloadOfferPage,
        sleep: impl FnOnce(Duration),
    ) -> Result<Vec<OfferPageWasDownloaded>, DownloadOfferPageError> {
        let selected_url = match command.requested_context.as_ref() {
            Some(context) if !matches_sitemap_context(command.rc, &command.url, context)? => {
                info!(offer_id = %command.offer_id, language = %context.language.as_str(),
                    "skipping download for the other Canadian storefront language");
                return Ok(Vec::new());
            }
            Some(context) => select_url(command.rc, &command.url, context)?,
            None => command.url.clone(),
        };
        let request = offer_request_for(command.rc, &selected_url).map_err(|source| {
            let rejected = DownloadOfferPageError::Rejected {
                url: command.url.clone(),
                source,
            };

            rejected
        })?;
        // Pacing is per handler invocation; concurrent workers may still fetch together.
        sleep(DOWNLOAD_OFFER_PAGE_DELAY);
        // A failed download fails the command, so it is retried later.
        let fetched = match request.json_body.as_deref() {
            Some(body) => self.fetcher.post_json(&request.url, body),
            None => self.fetcher.fetch(&request.url),
        };
        let body = fetched.map_err(|error| {
            let fetch = DownloadOfferPageError::Fetch {
                url: request.url,
                error,
            };

            fetch
        })?;
        validate_offer_download(command.rc, &command.url, &body).map_err(|source| {
            let rejected = DownloadOfferPageError::Rejected {
                url: command.url.clone(),
                source,
            };

            rejected
        })?;

        let context = match command.requested_context.as_ref() {
            Some(requested) => resolve_context(command.rc, &body, requested)?,
            None => None,
        };
        let acquired_at = acquired_at((self.clock)());
        let entity = RawOffer {
            requested_context: command.requested_context.clone(),
            context: context.clone(),
            acquired_at,
            offer_id: command.offer_id,
            rc: command.rc,
            url: command.url.clone(),
            expected_version: command.expected_version,
            body,
        };
        let stored = self.store.store_raw_offer(&entity)?;
        info!(
            object_storage_id = %stored.object_storage_id,
            offer_id = %command.offer_id,
            url = %safe_url(&command.url),
            bytes = entity.body.len(),
            "offer page downloaded"
        );

        let items = vec![OfferPageWasDownloaded {
            requested_context: command.requested_context.clone(),
            offer_id: command.offer_id,

            context,

            storage: stored,
            acquired_at,
            consolidated_sitemap_id: command.consolidated_sitemap_id,
            rc: command.rc,
            source: SourceType::Html {
                url: command.url.clone(),
            },
        }];

        Ok(items)
    }
}

#[cfg(test)]
mod tests {
    use crate::platform::object_storage::Error as PlatformObjectStorageError;
    use crate::platform::object_storage::OfferStorageMetadata as PlatformObjectStorageOfferStorageMetadata;
    use chrono::Utc as ChronoUtc;
    use retailer_sauce::prelude::{Country, Language};

    use shared::retailer::RetailerCode;
    use std::sync::Mutex;
    use uuid::Uuid;

    use super::*;

    const URL: &str = "https://shop.test/products/a";

    #[test]
    fn fetch_error_context_omits_url_credentials_and_query() {
        let error = DownloadOfferPageError::Fetch {
            url: "https://user:password@example.com/offer?token=private#hidden".into(),
            error: FetchError {
                message: "sanitized HTTP failure".into(),
            },
        };
        assert_eq!(
            error.to_string(),
            "offer page download failed for https://example.com/offer: sanitized HTTP failure"
        );
    }

    #[test]
    fn retired_aggregate_fails_before_download_or_storage() {
        struct NoRequests;
        impl FetchOfferPage for NoRequests {
            fn fetch(&self, _: &str) -> Result<String, FetchError> {
                panic!("retired aggregate must not download HTML")
            }
            fn post_json(&self, _: &str, _: &str) -> Result<String, FetchError> {
                panic!("retired aggregate must not request country prices")
            }
        }
        let mut command = command();
        command.rc = RetailerCode::AnkerNordicsCom;
        command.url = "https://www.ankernordics.com/products/t90r0121".into();
        let handler = Handler::new(FakeStore::default(), NoRequests);
        let error = handler
            .handle_with_sleep(command, |_| {
                panic!("unsupported work must fail before pacing")
            })
            .unwrap_err();
        assert!(matches!(
            error,
            DownloadOfferPageError::Rejected {
                source: ExtractorError::Retired(RetailerCode::AnkerNordicsCom),
                ..
            }
        ));
        assert!(handler.store.log.lock().unwrap().is_empty());
    }

    #[derive(Default)]
    struct FakeStore {
        fail: bool,
        log: Mutex<Vec<String>>,
    }

    impl FakeStore {
        fn log(&self, entry: String) -> Result<(), StoreError> {
            self.log.lock().unwrap().push(entry);

            Ok(())
        }
    }

    impl Store for FakeStore {
        fn store_raw_offer(
            &self,
            entity: &RawOffer,
        ) -> Result<PlatformObjectStorageOfferStorageMetadata, StoreError> {
            if self.fail {
                {
                    let store_error =
                        StoreError::ObjectStorage(PlatformObjectStorageError::InvalidRecord);

                    return Err(store_error);
                };
            }

            self.log(format!(
                "stored {:?} {:?} {}: {}",
                entity.rc, entity.expected_version, entity.url, entity.body
            ))?;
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

    /// Serves one page, or fails every request.
    struct Page(Option<&'static str>);

    impl FetchOfferPage for Page {
        fn fetch(&self, _: &str) -> Result<String, FetchError> {
            let output = self.0.map(str::to_string).ok_or_else(|| {
                let fetch_error = FetchError {
                    message: "403 Forbidden".to_string(),
                };

                fetch_error
            });

            output
        }
    }

    fn command() -> DownloadOfferPage {
        let download_offer_page = DownloadOfferPage {
            requested_context: None,
            offer_id: Uuid::now_v7(),
            consolidated_sitemap_id: Uuid::now_v7(),
            rc: RetailerCode::UgreenCa,
            url: URL.to_string(),
            expected_version: Some(1),
        };

        download_offer_page
    }

    #[test]
    fn every_attempt_waits_six_seconds_before_fetching_including_retries() {
        use std::sync::Arc;
        struct Attempts(Arc<Mutex<Vec<&'static str>>>);
        impl FetchOfferPage for Attempts {
            fn fetch(&self, _: &str) -> Result<String, FetchError> {
                self.0.lock().unwrap().push("fetch");
                let fetch_error = FetchError {
                    message: "retry me".into(),
                };

                Err(fetch_error)
            }
        }
        let order = Arc::new(Mutex::new(Vec::new()));
        let handler = Handler::new(FakeStore::default(), Attempts(order.clone()));
        let command = command();
        for _ in 0..2 {
            assert!(
                handler
                    .handle_with_sleep(command.clone(), |duration| {
                        assert_eq!(duration, Duration::from_secs(6));
                        order.lock().unwrap().push("sleep");
                    })
                    .is_err()
            );
        }
        assert_eq!(*order.lock().unwrap(), ["sleep", "fetch", "sleep", "fetch"]);
        assert!(handler.store.log.lock().unwrap().is_empty());
    }

    #[test]
    fn successful_fetch_waits_once_before_fetch_and_store_even_if_storage_fails() {
        use crate::platform::object_storage::OfferStorageMetadata as PlatformObjectStorageOfferStorageMetadata2;

        use std::sync::Arc;

        #[derive(Clone)]
        struct RecordedIo {
            order: Arc<Mutex<Vec<&'static str>>>,
            fail_store: bool,
        }
        impl FetchOfferPage for RecordedIo {
            fn fetch(&self, _: &str) -> Result<String, FetchError> {
                self.order.lock().unwrap().push("fetch");
                let output = "<html>offer</html>".into();

                Ok(output)
            }
        }
        impl Store for RecordedIo {
            fn store_raw_offer(
                &self,
                entity: &RawOffer,
            ) -> Result<PlatformObjectStorageOfferStorageMetadata2, StoreError> {
                self.order.lock().unwrap().push("store");
                assert_eq!(entity.body, "<html>offer</html>");

                FakeStore {
                    fail: self.fail_store,
                    ..Default::default()
                }
                .store_raw_offer(entity)
            }
        }

        for fail_store in [false, true] {
            let order = Arc::new(Mutex::new(Vec::new()));
            let io = RecordedIo {
                order: order.clone(),
                fail_store,
            };
            let handler = Handler::new(io.clone(), io);
            let result = handler.handle_with_sleep(command(), |duration| {
                assert_eq!(duration, Duration::from_secs(6));
                order.lock().unwrap().push("sleep");
            });
            assert_eq!(*order.lock().unwrap(), ["sleep", "fetch", "store"]);

            if fail_store {
                assert!(matches!(result, Err(DownloadOfferPageError::Store(_))));
            } else {
                assert_eq!(result.unwrap().len(), 1);
            }
        }
    }

    #[test]
    #[ignore = "retailer integration disconnected"]
    fn queued_retired_urls_download_replacements_without_changing_identity() {
        struct ReplacementPage;
        impl FetchOfferPage for ReplacementPage {
            fn fetch(&self, url: &str) -> Result<String, FetchError> {
                assert!(url.ends_with("/products/ugreen-nasync-dxp4800-pro-4-bay-nas"));
                let output = "<html>replacement</html>".into();

                Ok(output)
            }
        }

        for (rc, region) in [
            (RetailerCode::UgreenNasDe, "de"),
            (RetailerCode::UgreenNasUk, "uk"),
        ] {
            let mut command = command();
            command.rc = rc;
            command.url = format!("https://ai-{region}.ugreen.com/products/dxp4800-pro");
            let handler = Handler::new(FakeStore::default(), ReplacementPage);
            let events = handler.handle_with_sleep(command.clone(), |_| {}).unwrap();
            assert_eq!(events[0].offer_id, command.offer_id);
            assert_eq!(
                events[0].source,
                SourceType::Html {
                    url: command.url.clone()
                }
            );
        }
    }

    #[test]
    fn downloads_and_stores_the_page() {
        let mut handler = Handler::new(FakeStore::default(), Page(Some("<html>offer</html>")));
        let command = command();

        handler.clock = || {
            let output = "2026-10-26T12:00:00.123456789Z".parse().unwrap();

            output
        };
        let events = handler.handle_with_sleep(command.clone(), |_| {}).unwrap();
        let time: DateTime<ChronoUtc> = "2026-10-26T12:00:00.123456Z".parse().unwrap();
        assert_eq!(events[0].acquired_at, time);
        assert_eq!(events[0].storage.acquired_at, time);

        assert_eq!(
            events,
            vec![OfferPageWasDownloaded {
                requested_context: None,
                context: None,
                storage: events[0].storage,
                acquired_at: time,
                offer_id: command.offer_id,
                consolidated_sitemap_id: command.consolidated_sitemap_id,
                rc: RetailerCode::UgreenCa,
                source: SourceType::Html {
                    url: URL.to_string()
                },
            }]
        );
        assert_eq!(
            *handler.store.log.lock().unwrap(),
            vec![format!("stored UgreenCa Some(1) {URL}: <html>offer</html>")]
        );
    }

    #[test]
    fn downloads_a_url_again_every_time() {
        let handler = Handler::new(FakeStore::default(), Page(Some("<html>offer</html>")));

        for _ in 0..2 {
            let events = handler.handle_with_sleep(command(), |_| {}).unwrap();
            assert_eq!(events.len(), 1);
        }

        assert_eq!(handler.store.log.lock().unwrap().len(), 2);
    }

    #[test]
    fn fails_the_command_when_the_download_fails() {
        let handler = Handler::new(FakeStore::default(), Page(None));

        let error = handler.handle_with_sleep(command(), |_| {}).unwrap_err();

        assert!(
            matches!(&error, DownloadOfferPageError::Fetch { url, .. } if url == URL),
            "{error:?}"
        );
        assert!(handler.store.log.lock().unwrap().is_empty());
    }

    #[test]
    fn storage_failure_prevents_success_events() {
        let store = FakeStore {
            fail: true,
            ..Default::default()
        };
        let handler = Handler::new(store, Page(Some("<html>offer</html>")));
        assert!(handler.handle_with_sleep(command(), |_| {}).is_err());
    }
    #[test]
    fn canadian_commands_fetch_only_the_listed_language() {
        use retailer_sauce::initial_fill::RequestedContext;

        const CAMERA: &str =
            "https://www.anker.com/ca-fr/products/anker-eufy-window-camera-e10-prime-price";
        struct Camera;
        impl FetchOfferPage for Camera {
            fn fetch(&self, url: &str) -> Result<String, FetchError> {
                assert_eq!(url, CAMERA);
                Ok(
                    "<html lang='fr-CA'><meta property='product:price:currency' content='CAD'>"
                        .into(),
                )
            }
        }

        let mut command = command();
        command.rc = RetailerCode::AnkerCa;
        command.url = CAMERA.into();
        let context = RequestedContext {
            country: Some(Country::Canada),
            language: Language::FR,
            currency: None,
            observed_country: None,
        };
        command.requested_context = Some(context.clone());
        let handler = Handler::new(FakeStore::default(), Camera);
        let events = handler.handle_with_sleep(command.clone(), |_| {}).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].offer_id, command.offer_id);
        assert_eq!(events[0].requested_context, command.requested_context);
        assert_eq!(events[0].context, None);
        assert_eq!(events[0].source, SourceType::Html { url: CAMERA.into() });
        assert_eq!(handler.store.log.lock().unwrap().len(), 1);

        let conflicting = Handler::new(FakeStore::default(), Page(Some("<html lang='en'>")));
        assert!(matches!(
            conflicting.handle_with_sleep(command.clone(), |_| {}),
            Err(DownloadOfferPageError::Context(_))
        ));
        assert!(conflicting.store.log.lock().unwrap().is_empty());

        command.requested_context = Some(RequestedContext {
            language: Language::EN,
            ..context
        });
        let skipped = handler
            .handle_with_sleep(command, |_| panic!("skipped URL must not be fetched"))
            .unwrap();
        assert!(skipped.is_empty());
        assert_eq!(handler.store.log.lock().unwrap().len(), 1);
    }

    #[test]
    fn contextual_download_verifies_before_storage_and_preserves_intent() {
        use retailer_sauce::initial_fill::RequestedContext;
        let mut command = command();
        command.rc = RetailerCode::AnkerAu;
        command.url = "https://www.anker.com/au/products/test".into();
        command.requested_context = Some(RequestedContext {
            country: Some(Country::Australia),
            language: Language::EN,
            currency: None,
            observed_country: None,
        });
        for (body, expected_currency) in [
            (
                r#"<html lang="en-AU"><script>Shopify.country = "AU";</script><meta property="product:price:currency" content="AUD">"#,
                Some("AUD"),
            ),
            ("<html lang='en'>", None),
        ] {
            let handler = Handler::new(FakeStore::default(), Page(Some(body)));
            let events = handler.handle_with_sleep(command.clone(), |_| {}).unwrap();
            assert_eq!(events[0].requested_context, command.requested_context);
            assert_eq!(
                events[0].context.as_ref().map(|c| c.currency().as_str()),
                expected_currency
            );
            assert_eq!(handler.store.log.lock().unwrap().len(), 1);
        }
        let handler = Handler::new(
            FakeStore::default(),
            Page(Some(
                r#"<html lang="en"><script>Shopify.country = "US";</script>"#,
            )),
        );
        assert!(matches!(
            handler.handle_with_sleep(command, |_| {}),
            Err(DownloadOfferPageError::Context(_))
        ));
        assert!(handler.store.log.lock().unwrap().is_empty());
    }
}
