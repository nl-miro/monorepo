use http::OfferClient;
use http::safe_url;
use retailer_data_extractor::load_retailer_config;
use retailer_sauce::retailers::config::RetailerConfigurationError;
use std::thread::sleep;
use tracing::info;
use tracing::warn;

use shared::retailer::RetailerCode;

use super::super::Retailers;
use super::command::RetrieveSitemap;
use super::crawl::crawl;
use super::entity::{RetrievedSitemapDocument, StoredSitemapDocument};
use super::event::SitemapRetrieved;
use super::store::StoreError;
use crate::platform::bus::Handle;
use crate::platform::http::{self, FetchError};

/// The storage this slice needs.
pub trait Store: Send + Sync + 'static {
    fn store_documents(
        &self,
        documents: &[RetrievedSitemapDocument],
    ) -> Result<Vec<StoredSitemapDocument>, StoreError>;
}

/// Fetches the body of one sitemap file.
pub trait FetchSitemapBody: Send + Sync + 'static {
    fn fetch(&self, url: &str) -> Result<String, FetchError>;
}

impl FetchSitemapBody for OfferClient {
    fn fetch(&self, url: &str) -> Result<String, FetchError> {
        self.get(url)
    }
}

/// Looks up the sitemaps a retailer's crawl starts from, and the child
/// sitemaps it downloads.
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
}

#[derive(Debug, thiserror::Error)]
pub enum RetrieveSitemapError {
    #[error("no sitemap configuration for retailer {0:?}")]
    NoSitemapConfig(RetailerCode),

    #[error("retailer configuration not found")]
    RetailerConfigurationError(#[from] RetailerConfigurationError),

    #[error("retrieval")]
    Store(#[from] StoreError),
}

pub struct Handler<S, F, R> {
    store: S,
    fetcher: F,
    retailers: R,
}

impl<S, F, R> Handler<S, F, R> {
    pub fn new(store: S, fetcher: F, retailers: R) -> Self {
        let handler = Self {
            store,
            fetcher,
            retailers,
        };

        handler
    }
}

impl<S: Store, F: FetchSitemapBody, R: RootSitemaps> Handle for Handler<S, F, R> {
    type Command = RetrieveSitemap;
    type Event = SitemapRetrieved;
    type Error = RetrieveSitemapError;

    fn handle(
        &self,
        command: RetrieveSitemap,
    ) -> Result<Vec<SitemapRetrieved>, RetrieveSitemapError> {
        let sleep_in_seconds =
            load_retailer_config(command.rc())?.sitemap_pause_between_queries_in_seconds();

        self.handle_with_pause(command, || sleep(sleep_in_seconds))
    }
}

impl<S: Store, F: FetchSitemapBody, R: RootSitemaps> Handler<S, F, R> {
    fn handle_with_pause(
        &self,
        command: RetrieveSitemap,
        pause: impl FnMut(),
    ) -> Result<Vec<SitemapRetrieved>, RetrieveSitemapError> {
        let retrieval_id = command.retrieval_id();
        let rc = command.rc();

        let Some(root_urls) = self.retailers.root_sitemaps(&rc) else {
            {
                let retrieve_sitemap_error = RetrieveSitemapError::NoSitemapConfig(rc);

                return Err(retrieve_sitemap_error);
            };
        };

        // A problem with one sitemap file skips that file; the crawl goes on.
        let greylisted = |url: &str| self.retailers.should_process_sitemap(rc, url);
        let (documents, not_greylisted, errors) =
            crawl(&self.fetcher, &root_urls, greylisted, pause);
        for url in &not_greylisted {
            info!(%retrieval_id, retailer_code = ?rc, url=%safe_url(url), "sitemap file not greylisted, not downloaded");
        }
        for error in &errors {
            let error = retailer_sauce::error::Chain(error);
            warn!(%retrieval_id, retailer_code = ?rc, "sitemap file skipped: {error}");
        }

        let documents = RetrievedSitemapDocument::from_documents(
            retrieval_id,
            command.expected_version(),
            documents,
        );
        let documents = self.store.store_documents(&documents)?;
        info!(
            %retrieval_id,
            retailer_code = ?rc,
            documents = documents.len(),
            not_greylisted = not_greylisted.len(),
            skipped = errors.len(),
            "sitemaps retrieved"
        );

        let items = vec![SitemapRetrieved {
            retrieval_id,
            rc,
            document_count: documents.len(),
        }];

        Ok(items)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;
    use uuid::Uuid;

    use super::*;

    const ROOT: &str = "https://shop.test/sitemap.xml";
    const PRODUCTS: &str = "https://shop.test/sitemap_products.xml";
    const PAGES: &str = "https://shop.test/sitemap_pages.xml";

    #[derive(Default)]
    struct FakeStore {
        documents: Mutex<Vec<String>>,
        fail: bool,
    }

    impl Store for FakeStore {
        fn store_documents(
            &self,
            documents: &[RetrievedSitemapDocument],
        ) -> Result<Vec<StoredSitemapDocument>, StoreError> {
            if self.fail {
                return Err(StoreError::InvalidBodySize);
            }
            let urls = documents
                .iter()
                .map(|document| document.document.url.clone());
            self.documents.lock().unwrap().extend(urls);
            let output = documents
                .iter()
                .cloned()
                .map(|sitemap| {
                    let stored_sitemap_document = StoredSitemapDocument {
                        sitemap,
                        object_storage_id: Uuid::now_v7(),
                    };

                    stored_sitemap_document
                })
                .collect();

            Ok(output)
        }
    }

    /// Serves canned bodies and fails every other URL.
    struct Pages(HashMap<&'static str, String>);

    impl FetchSitemapBody for Pages {
        fn fetch(&self, url: &str) -> Result<String, FetchError> {
            let output = self.0.get(url).cloned().ok_or_else(|| {
                let fetch_error = FetchError {
                    message: "404 Not Found".to_string(),
                };

                fetch_error
            });

            output
        }
    }

    struct Roots(Option<Vec<String>>);

    impl RootSitemaps for Roots {
        fn root_sitemaps(&self, _: &RetailerCode) -> Option<Vec<String>> {
            self.0.clone()
        }
    }

    /// Starts from [`ROOT`] and downloads every child sitemap except `.0`.
    struct AllBut(&'static str);

    impl RootSitemaps for AllBut {
        fn root_sitemaps(&self, _: &RetailerCode) -> Option<Vec<String>> {
            let items = vec![ROOT.to_string()];

            Some(items)
        }

        fn should_process_sitemap(&self, _: RetailerCode, url: &str) -> bool {
            let output = url != self.0;

            output
        }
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

    fn urlset(url: &str) -> String {
        let message = format!("<urlset><url><loc>{url}</loc></url></urlset>");

        message
    }

    fn handler(pages: Pages, roots: Roots) -> Handler<FakeStore, Pages, Roots> {
        let handler = Handler::new(FakeStore::default(), pages, roots);

        handler
    }

    fn command() -> RetrieveSitemap {
        let retrieve_sitemap = RetrieveSitemap::new(RetailerCode::UgreenCa);

        retrieve_sitemap
    }

    #[test]
    fn retrieves_the_root_and_every_child_sitemap() {
        let pages = Pages(HashMap::from([
            (ROOT, index(&[PRODUCTS, PAGES])),
            (PRODUCTS, urlset("https://shop.test/products/a")),
            (PAGES, urlset("https://shop.test/pages/about")),
        ]));
        let handler = handler(pages, Roots(Some(vec![ROOT.to_string()])));

        let command = command();
        let retrieval_id = command.retrieval_id();

        let events = handler.handle_with_pause(command, || {}).unwrap();

        assert_eq!(
            events,
            vec![SitemapRetrieved {
                retrieval_id,
                rc: RetailerCode::UgreenCa,
                document_count: 3,
            }]
        );
        assert_eq!(
            *handler.store.documents.lock().unwrap(),
            vec![ROOT, PRODUCTS, PAGES]
        );
    }

    #[test]
    fn fetches_a_child_listed_twice_only_once() {
        let pages = Pages(HashMap::from([
            (ROOT, index(&[PRODUCTS, PRODUCTS])),
            (PRODUCTS, urlset("https://shop.test/products/a")),
        ]));
        let handler = handler(pages, Roots(Some(vec![ROOT.to_string()])));

        let events = handler.handle_with_pause(command(), || {}).unwrap();

        assert_eq!(events[0].document_count, 2);
    }

    #[test]
    fn does_not_fetch_a_child_that_is_not_greylisted() {
        let pages = Pages(HashMap::from([
            (ROOT, index(&[PRODUCTS, PAGES])),
            (PRODUCTS, urlset("https://shop.test/products/a")),
            (PAGES, urlset("https://shop.test/pages/about")),
        ]));
        let handler = Handler::new(FakeStore::default(), pages, AllBut(PAGES));

        let events = handler.handle_with_pause(command(), || {}).unwrap();

        assert_eq!(events[0].document_count, 2);
        assert_eq!(
            *handler.store.documents.lock().unwrap(),
            vec![ROOT, PRODUCTS]
        );
    }

    #[test]
    fn fails_when_the_retailer_has_no_sitemaps() {
        let handler = handler(Pages(HashMap::new()), Roots(None));

        let error = handler.handle_with_pause(command(), || {}).unwrap_err();

        assert!(matches!(
            error,
            RetrieveSitemapError::NoSitemapConfig(RetailerCode::UgreenCa)
        ));
        assert!(handler.store.documents.lock().unwrap().is_empty());
    }
    #[test]
    fn storage_failure_does_not_publish_a_retrieved_event() {
        let mut handler = handler(
            Pages(HashMap::from([(ROOT, urlset("https://shop.test/a"))])),
            Roots(Some(vec![ROOT.into()])),
        );
        handler.store.fail = true;
        assert!(matches!(
            handler.handle_with_pause(command(), || {}),
            Err(RetrieveSitemapError::Store(_))
        ));
    }
}
