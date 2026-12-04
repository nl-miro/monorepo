use retailer_data_extractor::load_retailer_config;
use tracing::debug;
use tracing::info;
use tracing::warn;

use crate::platform::object_storage::Stored;
use shared::retailer::RetailerCode;
use uuid::Uuid;

use sitemap::{BuildError, build_tree};

use super::super::Retailers;
use super::command::ProcessSitemap;
use super::entity::{ProcessedSitemap, RawSitemapDocument};
use super::event::SitemapProcessed;
use super::store::StoreError;
use crate::platform::bus::Handle;

/// The storage this slice needs.
pub trait Store: Send + Sync + 'static {
    fn raw_documents(&self, retrieval_id: Uuid) -> Result<Vec<RawSitemapDocument>, StoreError>;

    fn store_processed(
        &self,
        sitemap: &ProcessedSitemap,
    ) -> Result<Stored<ProcessedSitemap>, StoreError>;
}

/// Looks up the sitemaps a retailer's tree starts from, and the child
/// sitemaps its crawl downloads.
pub trait RootSitemaps: Send + Sync + 'static {
    fn root_sitemaps(&self, rc: &RetailerCode) -> Option<Vec<String>>;

    /// Whether the crawl downloads the child sitemap at `url`. Every one by
    /// default.
    fn should_process_sitemap(&self, _rc: RetailerCode, _url: &str) -> bool {
        true
    }
}

impl RootSitemaps for Retailers {
    fn root_sitemaps(&self, rc: &RetailerCode) -> Option<Vec<String>> {
        let output = load_retailer_config(rc.clone())
            .ok()
            .map(|config| config.sitemap_url());

        output
    }

    fn should_process_sitemap(&self, rc: RetailerCode, url: &str) -> bool {
        let output = load_retailer_config(rc.clone())
            .unwrap()
            .should_process_sitemap(url);

        output
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ProcessSitemapError {
    #[error("no sitemap configuration for retailer {0:?}")]
    NoSitemapConfig(RetailerCode),

    #[error("sitemap")]
    Build(#[from] BuildError),

    #[error("processing")]
    Store(#[from] StoreError),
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

impl<S: Store, R: RootSitemaps> Handle for Handler<S, R> {
    type Command = ProcessSitemap;
    type Event = SitemapProcessed;
    type Error = ProcessSitemapError;

    fn handle(
        &self,
        command: ProcessSitemap,
    ) -> Result<Vec<SitemapProcessed>, ProcessSitemapError> {
        let ProcessSitemap { retrieval_id, rc } = command;
        let root_urls = self
            .retailers
            .root_sitemaps(&rc)
            .ok_or(ProcessSitemapError::NoSitemapConfig(rc))?;
        let raw_documents = self.store.raw_documents(retrieval_id)?;
        for raw in &raw_documents {
            debug!(raw_sitemap_id = %raw.id, object_storage_id = %raw.object_storage_id, "raw sitemap loaded");
        }
        let raw_documents: Vec<_> = raw_documents.into_iter().map(|raw| raw.document).collect();

        // A root sitemap that can't be built is left out of the tree.
        let greylisted = |url: &str| self.retailers.should_process_sitemap(rc, url);
        let (document, errors) = build_tree(&root_urls, &raw_documents, greylisted)?;
        for error in &errors {
            warn!(%retrieval_id, retailer_code = ?rc, "sitemap left out of the tree: {error}");
        }

        let processed = ProcessedSitemap::new(retrieval_id, rc, document);
        let url_count = processed.url_count();
        let stored = self.store.store_processed(&processed)?;
        info!(
            object_storage_id = %stored.object_storage_id,
            %retrieval_id,
            retailer_code = ?rc,
            processed_sitemap_id = %processed.id,
            urls = url_count,
            "sitemap processed"
        );

        let items = vec![SitemapProcessed {
            retrieval_id,
            processed_sitemap_id: processed.id,
            rc,
            url_count,
        }];

        Ok(items)
    }
}

#[cfg(test)]
mod tests {
    use crate::platform::object_storage::Error as PlatformObjectStorageError;
    use sitemap::RawSitemapDocument as SitemapRawSitemapDocument;
    use uuid::Uuid as UuidUuid;

    use std::sync::Mutex;

    use super::*;

    const ROOT: &str = "https://shop.test/sitemap.xml";
    const PRODUCTS: &str = "https://shop.test/sitemap_products.xml";
    const PAGES: &str = "https://shop.test/sitemap_pages.xml";

    struct FakeStore {
        fail: bool,
        raw_documents: Vec<RawSitemapDocument>,
        processed: Mutex<Vec<(Uuid, usize)>>,
    }

    impl FakeStore {
        fn with(raw_documents: Vec<RawSitemapDocument>) -> Self {
            let fake_store = Self {
                raw_documents,
                fail: false,
                processed: Mutex::new(Vec::new()),
            };

            fake_store
        }
    }

    impl Store for FakeStore {
        fn raw_documents(&self, _: Uuid) -> Result<Vec<RawSitemapDocument>, StoreError> {
            Ok(self.raw_documents.clone())
        }

        fn store_processed(
            &self,
            sitemap: &ProcessedSitemap,
        ) -> Result<Stored<ProcessedSitemap>, StoreError> {
            if self.fail {
                {
                    let store_error =
                        StoreError::ObjectStorage(PlatformObjectStorageError::InvalidRecord);

                    return Err(store_error);
                };
            }

            let url_count = sitemap.url_count();
            self.processed
                .lock()
                .unwrap()
                .push((sitemap.retrieval_id, url_count));
            let stored = Stored {
                entity: sitemap.clone(),
                object_storage_id: UuidUuid::now_v7(),
            };

            Ok(stored)
        }
    }

    struct Roots(Option<Vec<String>>);

    impl RootSitemaps for Roots {
        fn root_sitemaps(&self, _: &RetailerCode) -> Option<Vec<String>> {
            self.0.clone()
        }
    }

    fn raw(url: &str, body: String) -> RawSitemapDocument {
        let raw_sitemap_document = RawSitemapDocument {
            id: Uuid::now_v7(),
            object_storage_id: Uuid::now_v7(),
            document: SitemapRawSitemapDocument {
                url: url.to_string(),
                last_modified: None,
                body_size: body.len(),
                body,
            },
        };

        raw_sitemap_document
    }

    fn urlset(urls: &[&str]) -> String {
        let entries: String = urls
            .iter()
            .map(|url| {
                let message = format!("<url><loc>{url}</loc></url>");

                message
            })
            .collect();
        let message = format!("<urlset>{entries}</urlset>");

        message
    }

    fn index(children: &[&str]) -> String {
        let entries: String = children
            .iter()
            .map(|child| {
                let message = format!("<sitemap><loc>{child}</loc></sitemap>");

                message
            })
            .collect();
        let message = format!("<sitemapindex>{entries}</sitemapindex>");

        message
    }

    #[test]
    fn builds_one_tree_from_the_stored_files() {
        let store = FakeStore::with(vec![
            raw(ROOT, index(&[PRODUCTS, PAGES])),
            raw(
                PRODUCTS,
                urlset(&[
                    "https://shop.test/products/a",
                    "https://shop.test/products/b",
                ]),
            ),
            raw(PAGES, urlset(&["https://shop.test/pages/about"])),
        ]);
        let handler = Handler::new(store, Roots(Some(vec![ROOT.to_string()])));
        let retrieval_id = Uuid::now_v7();

        let events = handler
            .handle(ProcessSitemap {
                retrieval_id,
                rc: RetailerCode::UgreenCa,
            })
            .unwrap();

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].retrieval_id, retrieval_id);
        assert_eq!(events[0].rc, RetailerCode::UgreenCa);
        assert_eq!(events[0].url_count, 3);
        assert_eq!(
            *handler.store.processed.lock().unwrap(),
            vec![(retrieval_id, 3)]
        );
    }

    #[test]
    fn fails_when_the_retailer_has_no_sitemaps() {
        let handler = Handler::new(FakeStore::with(Vec::new()), Roots(None));

        let error = handler
            .handle(ProcessSitemap {
                retrieval_id: Uuid::nil(),
                rc: RetailerCode::UgreenCa,
            })
            .unwrap_err();

        assert!(matches!(
            error,
            ProcessSitemapError::NoSitemapConfig(RetailerCode::UgreenCa)
        ));
        assert!(handler.store.processed.lock().unwrap().is_empty());
    }

    #[test]
    fn storage_failure_prevents_success_events() {
        let mut store = FakeStore::with(vec![raw(ROOT, urlset(&["https://shop.test/a"]))]);
        store.fail = true;
        let handler = Handler::new(store, Roots(Some(vec![ROOT.into()])));
        assert!(
            handler
                .handle(ProcessSitemap {
                    retrieval_id: Uuid::now_v7(),
                    rc: RetailerCode::UgreenCa
                })
                .is_err()
        );
    }
}
