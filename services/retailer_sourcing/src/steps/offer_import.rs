//! Offer import message model.

use chrono::{DateTime, Utc};
use money::Money;
use retailer_sauce::ExternalIdentifier;
use retailer_sauce::prelude::{
    Availability, Gtin, ItemCondition, Localization, Sku, StructuralizedContent,
};
use serde::{Deserialize, Serialize};
use shared::prelude::RetailerCode;

/// Matches offers' ImportOfferDetails command; this is not its HTTP form DTO.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfferImport {
    pub external_identifiers: Vec<ExternalIdentifier>,

    #[serde(rename = "retailer_code")]
    pub rc: RetailerCode,

    pub title: String,
    pub url: String,

    pub gtin: Option<Gtin>,
    pub sku: Option<Sku>,

    pub price: Option<Money>,
    pub was_price: Option<Money>,

    pub content: Option<StructuralizedContent>,
    pub images: Vec<String>,

    pub availability: Option<Availability>,
    pub item_condition: Option<ItemCondition>,
    pub localization: Option<Localization>,

    pub acquired_at: DateTime<Utc>,
}
