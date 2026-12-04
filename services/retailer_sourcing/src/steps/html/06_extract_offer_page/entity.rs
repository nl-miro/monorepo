//! Domain input and output for this feature slice.
use chrono::DateTime;
use chrono::Utc;

use retailer_sauce::initial_fill::RequestedContext;
use retailer_sauce::prelude::MarketContext;
use serde_json::Value;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq)]
pub(super) struct RawOffer {
    pub requested_context: Option<RequestedContext>,
    pub context: Option<MarketContext>,
    pub acquired_at: DateTime<Utc>,
    pub object_storage_id: Uuid,
    pub offer_id: Uuid,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct ExtractedOffer {
    pub acquired_at: DateTime<Utc>,
    pub offer_id: Uuid,
    pub document: Value,
}
