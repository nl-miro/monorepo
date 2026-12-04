use crate::platform::object_storage::OfferStorageMetadata;
use chrono::DateTime;
use chrono::Utc;
use retailer_sauce::initial_fill::RequestedContext;
use retailer_sauce::prelude::MarketContext;

use serde::{Deserialize, Serialize};
use shared::retailer::RetailerCode;
use uuid::Uuid;

use crate::platform::bus::Command;

/// Extracts an offer's downloaded page into JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExtractHtmlOfferDetails {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_context: Option<RequestedContext>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<MarketContext>,

    pub offer_id: Uuid,
    pub consolidated_sitemap_id: Uuid,
    pub url: String,
    #[serde(rename = "retailer_code")]
    pub rc: RetailerCode,
    pub storage: OfferStorageMetadata,
    pub acquired_at: DateTime<Utc>,
}

impl Command for ExtractHtmlOfferDetails {
    const NAME: &'static str = "ExtractHtmlOfferDetails";
}
