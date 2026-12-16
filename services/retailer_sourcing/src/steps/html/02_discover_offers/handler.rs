use retailer_data_extractor::html_context::matches_sitemap_context;
use serde_json::to_vec;
use tracing::debug;
use tracing::info;

use uuid::Uuid;

use super::command::DiscoverOffers;
use super::entity::ConsolidatedSitemap;
use super::event::OfferDiscovered;
use super::store::StoreError;
use crate::platform::bus::Handle;

/// The storage this slice needs.
pub trait Store: Send + Sync + 'static {
    /// The product URLs of a consolidated sitemap.
    fn consolidated_sitemap(&self, id: Uuid) -> Result<ConsolidatedSitemap, StoreError>;
}

pub struct Handler<S> {
    store: S,
}

impl<S> Handler<S> {
    pub fn new(store: S) -> Self {
        let handler = Self { store };

        handler
    }
}

impl<S: Store> Handle for Handler<S> {
    type Command = DiscoverOffers;
    type Event = OfferDiscovered;
    type Error = StoreError;

    fn handle(&self, command: DiscoverOffers) -> Result<Vec<OfferDiscovered>, StoreError> {
        let DiscoverOffers {
            consolidated_sitemap_id,
            rc,
            requested_contexts,
        } = command;

        let sitemap = self.store.consolidated_sitemap(consolidated_sitemap_id)?;
        debug!(object_storage_id = %sitemap.object_storage_id, "input object loaded");
        let urls = sitemap.product_urls;

        info!(
            %consolidated_sitemap_id,
            retailer_code = ?rc,
            offers = urls.len(),
            "offers discovered"
        );
        let contexts = match requested_contexts {
            Some(contexts) => contexts.into_iter().map(Some).collect(),
            None => vec![None],
        };
        let mut output = Vec::new();
        for url in urls {
            for requested_context in &contexts {
                let offer_id = if let Some(context) = requested_context {
                    if !matches_sitemap_context(rc, &url, context)? {
                        continue;
                    }
                    let identity = to_vec(&(rc, &url, &context.country, &context.language))?;

                    Uuid::new_v5(&consolidated_sitemap_id, &identity)
                } else {
                    Uuid::now_v7()
                };
                let event = OfferDiscovered {
                    offer_id,
                    consolidated_sitemap_id: sitemap.id,
                    rc,
                    url: url.clone(),
                    requested_context: requested_context.clone(),
                };
                output.push(event);
            }
        }

        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use retailer_sauce::prelude::{Country, Language};
    use shared::retailer::RetailerCode;

    use super::*;

    struct FakeStore {
        urls: Vec<String>,
    }

    impl Store for FakeStore {
        fn consolidated_sitemap(&self, id: Uuid) -> Result<ConsolidatedSitemap, StoreError> {
            let consolidated_sitemap = ConsolidatedSitemap {
                object_storage_id: Uuid::now_v7(),
                id,
                product_urls: self.urls.clone(),
            };

            Ok(consolidated_sitemap)
        }
    }

    fn handler(urls: &[&str]) -> Handler<FakeStore> {
        let handler = Handler::new(FakeStore {
            urls: urls
                .iter()
                .map(|url| {
                    let output = url.to_string();

                    output
                })
                .collect(),
        });

        handler
    }

    #[test]
    fn discovers_an_offer_per_product_url() {
        let handler = handler(&[
            "https://shop.test/products/a",
            "https://shop.test/products/b",
        ]);
        let consolidated_sitemap_id = Uuid::now_v7();

        let events = handler
            .handle(DiscoverOffers {
                requested_contexts: None,
                consolidated_sitemap_id,
                rc: RetailerCode::UgreenCa,
            })
            .unwrap();

        let urls: Vec<&str> = events.iter().map(|event| event.url.as_str()).collect();
        assert_eq!(
            urls,
            [
                "https://shop.test/products/a",
                "https://shop.test/products/b"
            ]
        );
        assert!(events.iter().all(|event| {
            event.consolidated_sitemap_id == consolidated_sitemap_id
                && event.rc == RetailerCode::UgreenCa
        }));
        assert_ne!(events[0].offer_id, events[1].offer_id);
    }

    #[test]
    fn discovers_nothing_without_product_urls() {
        let events = handler(&[])
            .handle(DiscoverOffers {
                requested_contexts: None,
                consolidated_sitemap_id: Uuid::now_v7(),
                rc: RetailerCode::UgreenCa,
            })
            .unwrap();

        assert!(events.is_empty());
    }
    #[test]
    fn canadian_discovery_keeps_each_listed_url_in_its_own_language() {
        use retailer_data_extractor::load_retailer_config;

        let rc = RetailerCode::AnkerCa;
        let contexts = load_retailer_config(rc)
            .unwrap()
            .initial_fill_contexts()
            .unwrap();
        let urls = [
            "https://www.anker.com/ca/products/camera",
            "https://www.anker.com/ca-fr/products/french-only",
        ];
        let handler = handler(&urls);
        let id = Uuid::now_v7();
        let command = DiscoverOffers {
            consolidated_sitemap_id: id,
            rc,
            requested_contexts: Some(contexts),
        };
        let events = handler.handle(command.clone()).unwrap();
        assert_eq!(events, handler.handle(command).unwrap());
        assert_eq!(events.len(), 2);
        for ((event, url), language) in events.iter().zip(urls).zip(["EN", "FR"]) {
            let context = event.requested_context.as_ref().unwrap();
            assert_eq!(event.url, url);
            assert_eq!(context.language.as_str(), language);
            let identity = to_vec(&(rc, url, "CA", language)).unwrap();
            assert_eq!(event.offer_id, Uuid::new_v5(&id, &identity));
        }
    }

    #[test]
    fn contextual_offers_have_stable_separate_identities() {
        use retailer_sauce::initial_fill::RequestedContext;
        let make_context = |country| RequestedContext {
            country: Some(country),
            language: Language::EN,
            currency: None,
            observed_country: None,
        };
        let command = DiscoverOffers {
            consolidated_sitemap_id: Uuid::now_v7(),
            rc: RetailerCode::AnkerAu,
            requested_contexts: Some(vec![
                make_context(Country::Australia),
                make_context(Country::NewZealand),
            ]),
        };
        let handler = handler(&["https://www.anker.com/au/products/test"]);
        let first = handler.handle(command.clone()).unwrap();
        let second = handler.handle(command).unwrap();
        assert_eq!(first, second);
        assert_eq!(first.len(), 2);
        assert_ne!(first[0].offer_id, first[1].offer_id);
    }
}
