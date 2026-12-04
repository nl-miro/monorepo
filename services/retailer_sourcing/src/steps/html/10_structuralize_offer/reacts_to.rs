use crate::steps::prelude::{HtmlOfferDetailsNormalized, StructuralizeHtmlOfferDetails};

/// Structuralizes every offer as soon as it is normalized.

impl From<HtmlOfferDetailsNormalized> for StructuralizeHtmlOfferDetails {
    fn from(event: HtmlOfferDetailsNormalized) -> Self {
        let structuralize_html_offer_details = Self {
            requested_context: event.requested_context.clone(),
            context: event.context.clone(),
            storage: event.storage,
            acquired_at: event.acquired_at,
            offer_id: event.offer_id,
            consolidated_sitemap_id: event.consolidated_sitemap_id,
            rc: event.rc,
            url: event.url,
        };

        structuralize_html_offer_details
    }
}

#[cfg(test)]
mod tests {
    use shared::retailer::RetailerCode;
    use uuid::Uuid;

    use super::*;

    #[test]
    fn structuralizes_the_offer_that_was_normalized() {
        let event = HtmlOfferDetailsNormalized {
            requested_context: None,
            context: None,
            storage: None,
            acquired_at: "2026-10-26T12:00:00.123456Z".parse().unwrap(),
            offer_id: Uuid::now_v7(),
            consolidated_sitemap_id: Uuid::now_v7(),
            rc: RetailerCode::AnkerAu,
            url: "https://shop.test/products/a".to_string(),
        };

        let expected = StructuralizeHtmlOfferDetails {
            requested_context: None,
            context: None,
            storage: event.storage,
            acquired_at: event.acquired_at,
            offer_id: event.offer_id,
            consolidated_sitemap_id: event.consolidated_sitemap_id,
            rc: RetailerCode::AnkerAu,
            url: event.url.clone(),
        };
        assert_eq!(StructuralizeHtmlOfferDetails::from(event), expected);
    }
}
