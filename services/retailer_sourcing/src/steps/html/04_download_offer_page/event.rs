use crate::platform::object_storage::OfferStorageMetadata;
use chrono::DateTime;
use chrono::Utc;
use retailer_sauce::initial_fill::RequestedContext;
use retailer_sauce::prelude::MarketContext;
use serde::{Deserialize, Serialize};
use shared::retailer::RetailerCode;
use uuid::Uuid;

use crate::platform::bus::Event;
use crate::steps::prelude::SourceType;

/// An offer's page was downloaded and stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "DownloadedPageWire")]
pub struct OfferPageWasDownloaded {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_context: Option<RequestedContext>,

    pub offer_id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<MarketContext>,
    pub storage: OfferStorageMetadata,
    pub consolidated_sitemap_id: Uuid,
    #[serde(rename = "retailer_code")]
    pub rc: RetailerCode,
    pub source: SourceType,
    pub acquired_at: DateTime<Utc>,
}

impl Event for OfferPageWasDownloaded {
    const NAME: &'static str = "OfferPageWasDownloaded";
}

// Older durable events carried a URL directly rather than SourceType.
#[derive(Deserialize)]
struct DownloadedPageWire {
    requested_context: Option<RequestedContext>,
    offer_id: Uuid,
    context: Option<MarketContext>,
    storage: OfferStorageMetadata,
    consolidated_sitemap_id: Uuid,
    #[serde(rename = "retailer_code")]
    rc: RetailerCode,
    source: Option<SourceType>,
    url: Option<String>,
    acquired_at: DateTime<Utc>,
}

impl TryFrom<DownloadedPageWire> for OfferPageWasDownloaded {
    type Error = &'static str;

    fn try_from(wire: DownloadedPageWire) -> Result<Self, Self::Error> {
        let source = match (wire.source, wire.url) {
            (Some(SourceType::Html { url }), legacy) => {
                if legacy.as_ref().is_some_and(|legacy| legacy != &url) {
                    return Err("conflicting downloaded page URLs");
                }
                let source = SourceType::Html { url };

                source
            }
            (None, Some(url)) => {
                let source = SourceType::Html { url };

                source
            }
            _ => return Err("downloaded page requires an HTML source"),
        };
        let event = Self {
            requested_context: wire.requested_context,
            offer_id: wire.offer_id,
            context: wire.context,
            storage: wire.storage,
            consolidated_sitemap_id: wire.consolidated_sitemap_id,
            rc: wire.rc,
            source,
            acquired_at: wire.acquired_at,
        };

        Ok(event)
    }
}
