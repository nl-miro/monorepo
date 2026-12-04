use crate::steps::prelude::{ExtractHtmlOfferDetails, OfferPageWasDownloaded, SourceType};

/// Extracts every offer page as soon as it is downloaded.

impl From<OfferPageWasDownloaded> for ExtractHtmlOfferDetails {
    fn from(event: OfferPageWasDownloaded) -> Self {
        let url = match event.source {
            SourceType::Html { url } => url,
            _ => unreachable!(),
        };

        let extract_html_offer_details = Self {
            requested_context: event.requested_context.clone(),
            context: event.context.clone(),
            storage: event.storage,
            acquired_at: event.acquired_at,
            offer_id: event.offer_id,
            consolidated_sitemap_id: event.consolidated_sitemap_id,
            rc: event.rc,
            url,
        };

        extract_html_offer_details
    }
}
