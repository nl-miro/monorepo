use retailer_sauce::initial_fill::RequestedContext;
use serde::{Deserialize, Serialize};
use shared::retailer::RetailerCode;
use uuid::Uuid;

use crate::platform::bus::Command;

/// Records an offer for every product URL of a consolidated sitemap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiscoverOffers {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_contexts: Option<Vec<RequestedContext>>,
    pub consolidated_sitemap_id: Uuid,
    #[serde(rename = "retailer_code")]
    pub rc: RetailerCode,
}

impl Command for DiscoverOffers {
    const NAME: &'static str = "DiscoverOffers";
}
