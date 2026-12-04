use super::super::_02_discover_offers::prelude::OfferDiscovered;
use super::command::DownloadOfferPage;

/// Downloads every offer's page as soon as the offer is discovered.

impl From<OfferDiscovered> for DownloadOfferPage {
    fn from(event: OfferDiscovered) -> Self {
        let download_offer_page = Self {
            requested_context: event.requested_context.clone(),
            offer_id: event.offer_id,
            consolidated_sitemap_id: event.consolidated_sitemap_id,
            rc: event.rc,
            url: event.url,
            expected_version: None,
        };

        download_offer_page
    }
}
