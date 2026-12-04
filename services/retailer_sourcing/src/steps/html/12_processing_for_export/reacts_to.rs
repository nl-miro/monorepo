use crate::steps::prelude::{HtmlOfferDetailsStructuralized, ProcessOfferForExport};

pub fn on(event: &HtmlOfferDetailsStructuralized) -> Option<ProcessOfferForExport> {
    let process_offer_for_export = ProcessOfferForExport {
        requested_context: event.requested_context.clone(),
        context: event.context.clone(),
        acquired_at: event.acquired_at,
        offer_id: event.offer_id,
        consolidated_sitemap_id: event.consolidated_sitemap_id,
        rc: event.rc,
        url: event.url.clone(),
        storage: event.storage,
    };

    Some(process_offer_for_export)
}
