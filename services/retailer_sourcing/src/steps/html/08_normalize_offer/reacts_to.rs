use crate::steps::prelude::{HtmlOfferDetailsExtracted, NormalizeHtmlOfferDetails};

/// Normalizes every offer as soon as its page is extracted.

impl From<HtmlOfferDetailsExtracted> for NormalizeHtmlOfferDetails {
    fn from(event: HtmlOfferDetailsExtracted) -> Self {
        let normalize_html_offer_details = Self {
            requested_context: event.requested_context.clone(),
            context: event.context.clone(),
            storage: event.storage,
            acquired_at: event.acquired_at,
            offer_id: event.offer_id,
            consolidated_sitemap_id: event.consolidated_sitemap_id,
            rc: event.rc,
            url: event.url,
        };

        normalize_html_offer_details
    }
}
