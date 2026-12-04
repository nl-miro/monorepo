use super::command::DiscoverOffers;
use crate::steps::prelude::SitemapConsolidated;

/// Discovers offers in every consolidated sitemap that lists products.

impl From<SitemapConsolidated> for DiscoverOffers {
    fn from(event: SitemapConsolidated) -> Self {
        let discover_offers = Self {
            requested_contexts: None,
            consolidated_sitemap_id: event.consolidated_sitemap_id,
            rc: event.rc,
        };

        discover_offers
    }
}
