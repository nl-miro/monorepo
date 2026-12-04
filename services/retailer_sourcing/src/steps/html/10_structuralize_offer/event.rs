use chrono::DateTime;
use chrono::Utc;
use retailer_sauce::initial_fill::RequestedContext;
use retailer_sauce::prelude::MarketContext;

use serde::{Deserialize, Serialize};
use shared::retailer::RetailerCode;
use uuid::Uuid;

use crate::platform::bus::Event;
use crate::platform::object_storage::OfferStorageMetadata;

/// An offer's normalized document was structuralized and stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HtmlOfferDetailsStructuralized {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_context: Option<RequestedContext>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<MarketContext>,

    pub acquired_at: DateTime<Utc>,

    pub offer_id: Uuid,
    pub consolidated_sitemap_id: Uuid,
    #[serde(rename = "retailer_code")]
    pub rc: RetailerCode,
    pub url: String,
    /// Immutable source for downstream processing. Older queued events lack it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage: Option<OfferStorageMetadata>,
}

impl Event for HtmlOfferDetailsStructuralized {
    const NAME: &'static str = "HtmlOfferDetailsStructuralized";
}
