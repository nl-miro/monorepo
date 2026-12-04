//! A downloaded offer page, independent of its database row.
use chrono::DateTime;
use chrono::Utc;
use retailer_sauce::initial_fill::RequestedContext;
use retailer_sauce::prelude::MarketContext;
use retailer_sauce::retailers::config::offer_details::SettingsVersion;

use shared::retailer::RetailerCode;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub(super) struct RawOffer {
    pub requested_context: Option<RequestedContext>,
    pub context: Option<MarketContext>,
    pub acquired_at: DateTime<Utc>,
    pub offer_id: Uuid,
    pub rc: RetailerCode,
    pub url: String,
    pub expected_version: Option<SettingsVersion>,
    pub body: String,
}
