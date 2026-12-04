use crate::platform::object_storage::OfferStorageMetadata;
use chrono::DateTime;
use chrono::Utc;
use retailer_sauce::initial_fill::RequestedContext;
use retailer_sauce::prelude::MarketContext;

use serde::{Deserialize, Serialize};
use shared::retailer::RetailerCode;
use uuid::Uuid;

use crate::platform::bus::Event;

/// An offer's extracted JSON was normalized and stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HtmlOfferDetailsNormalized {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_context: Option<RequestedContext>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<MarketContext>,

    pub acquired_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage: Option<OfferStorageMetadata>,

    pub offer_id: Uuid,
    pub consolidated_sitemap_id: Uuid,
    #[serde(rename = "retailer_code")]
    pub rc: RetailerCode,
    pub url: String,
}

impl Event for HtmlOfferDetailsNormalized {
    const NAME: &'static str = "HtmlOfferDetailsNormalized";
}
