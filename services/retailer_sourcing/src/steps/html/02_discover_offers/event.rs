use retailer_sauce::initial_fill::RequestedContext;
use serde::{Deserialize, Serialize};
use shared::retailer::RetailerCode;
use uuid::Uuid;

use crate::platform::bus::Event;

/// A product URL was recorded as an offer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OfferDiscovered {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_context: Option<RequestedContext>,

    pub offer_id: Uuid,
    pub consolidated_sitemap_id: Uuid,
    #[serde(rename = "retailer_code")]
    pub rc: RetailerCode,
    pub url: String,
}

impl Event for OfferDiscovered {
    const NAME: &'static str = "OfferDiscovered";
}
