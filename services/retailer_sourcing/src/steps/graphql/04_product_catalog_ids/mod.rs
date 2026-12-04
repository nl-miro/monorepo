//! Collect all product identifiers for one configured retailer locale.

use crate::platform::bus::{Command, Event, Handle};
use crate::v2::prelude::{InitialFillNotConfigured, storefront_engine};
use chrono::DateTime;
use chrono::Utc;
use retailer_sauce::initial_fill::LocaleInitialFillIntegration;
use retailer_sauce::initial_fill::RequestedContext;
use retailer_sauce::prelude::{Http, InitialFillError, StorefrontToken};
use serde::{Deserialize, Serialize};
use shared::retailer::RetailerCode;
use std::collections::HashSet;
use tracing::info;

/// Collect every catalog identifier of one locale within an initial-fill run.
/// Commands queued by the former per-batch continuation also carried `after`;
/// serde ignores it, so they walk the whole catalog from the start.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FetchOfferCatalogIdentifiers {
    /// Locale and consistency checks carried through the traversal. Older queued
    /// commands may omit this field, so deserialization still accepts `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<RequestedContext>,
    #[serde(rename = "retailer_code")]
    pub rc: RetailerCode,
    pub storefront_token: Option<StorefrontToken>,
}

impl FetchOfferCatalogIdentifiers {
    pub fn new(
        rc: RetailerCode,
        context: RequestedContext,
        storefront_token: Option<StorefrontToken>,
    ) -> Self {
        let fetch_offer_catalog_identifiers = Self {
            rc,
            context: Some(context),
            storefront_token,
        };

        fetch_offer_catalog_identifiers
    }
}

impl Command for FetchOfferCatalogIdentifiers {
    const NAME: &'static str = "FetchOfferCatalogIdentifiers";
}

/// Fetching one locale's catalog failed.
#[derive(Debug, thiserror::Error)]
pub enum FetchOfferCatalogIdentifiersError {
    #[error(transparent)]
    NotConfigured(#[from] InitialFillNotConfigured),
    #[error(transparent)]
    InitialFill(#[from] InitialFillError),
    #[error("catalog cursor {cursor} repeated")]
    CursorRepeated { cursor: String },
}

pub struct Handler<F> {
    pub fetcher: F,
}
impl<F: Http + Send + Sync + 'static> Handle for Handler<F> {
    type Command = FetchOfferCatalogIdentifiers;
    type Event = OfferCatalogIdsRetrieved;
    type Error = FetchOfferCatalogIdentifiersError;
    fn handle(
        &self,
        command: Self::Command,
    ) -> Result<Vec<Self::Event>, FetchOfferCatalogIdentifiersError> {
        // The storefront engine owns API requests, pagination within a batch and
        // response validation. Propagate failures so the queue can retry them.
        let engine = storefront_engine(command.rc)?;
        let mut context = command.context;
        let mut after = None;
        let mut seen_cursors = HashSet::new();
        let mut seen_ids = HashSet::new();
        let mut product_ids = Vec::new();
        let mut loop_count = 0;
        loop {
            loop_count += 1;
            let batch = engine.catalog_for_locale(
                &self.fetcher,
                command.storefront_token.as_ref(),
                context.as_ref(),
                after.take(),
            )?;
            // Carry the integration's resolved context forward, including any
            // observed defaults needed to check later batches and details.
            context = batch.context;
            let count = batch.batch.product_ids.len();
            // Integrations deduplicate within a batch; keep first-seen order
            // across batches too.
            for id in batch.batch.product_ids {
                if seen_ids.insert(id.clone()) {
                    product_ids.push(id);
                }
            }
            info!(retailer = ?command.rc, context = ?context, loop_count, count, total = product_ids.len(), "catalog batch retrieved");

            match batch.batch.next_cursor {
                None => break,
                // Integrations only detect stalled cursors within a batch; a
                // cycle across batches would otherwise loop forever.
                Some(cursor) if !seen_cursors.insert(cursor.clone()) => {
                    {
                        let cursor_repeated =
                            FetchOfferCatalogIdentifiersError::CursorRepeated { cursor };

                        return Err(cursor_repeated);
                    };
                }
                Some(cursor) => after = Some(cursor),
            }
        }
        let retrieved = OfferCatalogIdsRetrieved {
            context,
            rc: command.rc,
            storefront_token: command.storefront_token,
            product_count: product_ids.len(),
            loop_count,
            product_ids,
            retrieved_at: Utc::now(),
        };

        let items = vec![retrieved];

        Ok(items)
    }
}

/// Every product ID of one locale's catalog.
/// Historical per-batch events also carried `after` and `next_cursor`; serde
/// ignores those fields when reading them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OfferCatalogIdsRetrieved {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<RequestedContext>,
    #[serde(rename = "retailer_code")]
    pub rc: RetailerCode,
    pub storefront_token: Option<StorefrontToken>,
    /// Number of unique product IDs found. Historical events read as 0.
    #[serde(default)]
    pub product_count: usize,
    /// Number of catalog batches fetched to walk the whole catalog. Historical
    /// events read as 0.
    #[serde(default)]
    pub loop_count: usize,
    pub product_ids: Vec<String>,
    pub retrieved_at: DateTime<Utc>,
}
impl Event for OfferCatalogIdsRetrieved {
    const NAME: &'static str = "OfferCatalogIdsRetrieved";
}
