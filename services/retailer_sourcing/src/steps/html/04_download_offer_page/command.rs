use retailer_sauce::initial_fill::RequestedContext;
use retailer_sauce::retailers::config::offer_details::SettingsVersion;
use serde::{Deserialize, Serialize};
use shared::retailer::RetailerCode;
use uuid::Uuid;

use crate::platform::bus::Command;

/// Downloads the page of an offer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DownloadOfferPage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_context: Option<RequestedContext>,

    pub offer_id: Uuid,
    pub consolidated_sitemap_id: Uuid,
    #[serde(rename = "retailer_code")]
    pub rc: RetailerCode,
    pub url: String,
    /// The offer-details version the page is expected to match, if one is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_version: Option<SettingsVersion>,
}

impl Command for DownloadOfferPage {
    const NAME: &'static str = "DownloadOfferPage";
}
