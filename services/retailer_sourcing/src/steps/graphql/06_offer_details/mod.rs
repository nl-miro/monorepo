//! Step that fetches offer details.

mod schema;
mod store;

use crate::platform::bus::{Command, Event, Handle};
use crate::platform::object_storage::OfferStorageMetadata;
use crate::steps::acquired_at;
use crate::v2::prelude::{InitialFillNotConfigured, storefront_engine};
use chrono::DateTime;
use chrono::Utc;
use retailer_sauce::initial_fill::FetchedDetails;
use retailer_sauce::initial_fill::LocaleInitialFillIntegration;
use retailer_sauce::initial_fill::RequestedContext;
use retailer_sauce::prelude::MarketContext;
use retailer_sauce::prelude::{Http, InitialFillError, StorefrontToken};
use retailer_sauce::retailers::config::offer_details::SettingsVersion;
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::{from_str, to_string};
use shared::retailer::RetailerCode;
use std::collections::HashMap;
use tracing::info;
use uuid::Uuid;

pub use store::{PgStore, RawGraphQlOffer, Store, StoreError};

/// The source and input needed to fetch offer details.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SourceType {
    Html { url: String },
    GraphQl { product_id: String },
}

/// Fetches all selected offer details from the given source.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetrieveOfferDetailsUsingGraphQl {
    pub offer_id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<RequestedContext>,
    pub storefront_token: Option<StorefrontToken>,
    #[serde(rename = "retailer_code")]
    pub rc: RetailerCode,
    pub source: SourceType,
    /// The offer-details version the artifact is expected to match, if one is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_version: Option<SettingsVersion>,
}

impl RetrieveOfferDetailsUsingGraphQl {
    pub fn new(
        offer_id: Uuid,
        rc: RetailerCode,
        context: Option<RequestedContext>,
        storefront_token: Option<StorefrontToken>,
        source: SourceType,
        expected_version: Option<SettingsVersion>,
    ) -> Self {
        let retrieve_offer_details_using_graph_ql = Self {
            offer_id,
            context,
            storefront_token,
            rc,
            source,
            expected_version,
        };

        retrieve_offer_details_using_graph_ql
    }
}

impl Command for RetrieveOfferDetailsUsingGraphQl {
    const NAME: &'static str = "RetrieveOfferDetailsUsingGraphQl";
}

pub const BUCKET: &str = "offer_details_raw";
/// Fetching and storing one offer's details failed.
#[derive(Debug, thiserror::Error)]
pub enum RetrieveOfferDetailsError {
    #[error(transparent)]
    NotConfigured(#[from] InitialFillNotConfigured),
    #[error(transparent)]
    InitialFill(#[from] InitialFillError),
    #[error("HTML initial-fill details are not implemented")]
    HtmlUnsupported,
    #[error(transparent)]
    Stamp(#[from] StampError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// A raw offer cannot be stamped with its acquisition time.
#[derive(Debug, thiserror::Error)]
pub enum StampError {
    #[error("raw offer must not start with a byte order mark")]
    ByteOrderMark,
    #[error("raw offer must be a JSON object")]
    NotObject(#[source] serde_json::Error),
    #[error("raw offer already contains acquired_at")]
    AlreadyStamped,
    #[error("acquisition time could not be serialized")]
    Encode(#[source] serde_json::Error),
}

pub struct Handler<F, S> {
    pub fetcher: F,
    pub store: S,
    pub clock: fn() -> DateTime<Utc>,
}
impl<F: Http + Send + Sync + 'static, S: Store> Handle for Handler<F, S> {
    type Command = RetrieveOfferDetailsUsingGraphQl;
    type Event = OfferDetailsRetrievedUsingGraphQl;
    type Error = RetrieveOfferDetailsError;
    fn handle(
        &self,
        command: Self::Command,
    ) -> Result<Vec<Self::Event>, RetrieveOfferDetailsError> {
        let SourceType::GraphQl { product_id } = &command.source else {
            return Err(RetrieveOfferDetailsError::HtmlUnsupported);
        };
        let details = fetch_for_locale(
            &self.fetcher,
            command.rc,
            command.storefront_token.as_ref(),
            product_id,
            command.context.as_ref(),
        )?;
        let acquired_at = acquired_at((self.clock)());
        let body = stamp_acquired_at(&details.body, acquired_at)?;
        let raw = RawGraphQlOffer {
            offer_id: command.offer_id,
            rc: command.rc,
            product_id: product_id.clone(),
            requested_context: command.context.clone(),
            context: details.context.clone(),
            acquired_at,
            expected_version: command.expected_version,
            body,
        };
        let storage = self.store.store(&raw)?;
        info!(context = ?command.context, product_id, object_storage_id = %storage.object_storage_id, "complete offer details stored");
        let fetched = OfferDetailsRetrievedUsingGraphQl {
            offer_id: command.offer_id,
            context: details.context,
            rc: command.rc,
            source: command.source,
            acquired_at,
            storage,
        };

        let items = vec![fetched];

        Ok(items)
    }
}

/// Records the retailer and source used to fetch offer details.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OfferDetailsRetrievedUsingGraphQl {
    pub offer_id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<MarketContext>,
    pub storage: OfferStorageMetadata,
    #[serde(rename = "retailer_code")]
    pub rc: RetailerCode,
    pub source: SourceType,
    pub acquired_at: DateTime<Utc>,
}

impl Event for OfferDetailsRetrievedUsingGraphQl {
    const NAME: &'static str = "OfferDetailsRetrievedUsingGraphQl";
}

/// Records `acquired_at` at the start of the raw root object, keeping every other byte.
pub(crate) fn stamp_acquired_at(
    body: &str,
    acquired_at: DateTime<Utc>,
) -> Result<String, StampError> {
    if body.starts_with('\u{feff}') {
        return Err(StampError::ByteOrderMark);
    }
    // Ignoring values validates the whole document without converting its numbers.
    let root: HashMap<String, IgnoredAny> = from_str(body).map_err(StampError::NotObject)?;
    if root.contains_key("acquired_at") {
        return Err(StampError::AlreadyStamped);
    }
    // The document is an object, so its first byte after JSON whitespace is the brace.
    let brace = body.len() - body.trim_start_matches([' ', '\t', '\r', '\n']).len();
    let timestamp = to_string(&acquired_at).map_err(StampError::Encode)?;
    let separator = if root.is_empty() { "" } else { "," };
    let message = format!(
        "{}{{\"acquired_at\":{timestamp}{separator}{}",
        &body[..brace],
        &body[brace + 1..]
    );

    Ok(message)
}

pub fn fetch_for_locale<F: Http>(
    fetcher: &F,
    rc: RetailerCode,
    token: Option<&StorefrontToken>,
    id: &str,
    context: Option<&RequestedContext>,
) -> Result<FetchedDetails, RetrieveOfferDetailsError> {
    Ok(storefront_engine(rc)?.details_for_locale(fetcher, token, context, id)?)
}

#[cfg(test)]
pub fn fetch_in_context<F: Http>(
    fetcher: &F,
    rc: RetailerCode,
    token: Option<&StorefrontToken>,
    id: &str,
    context: Option<&MarketContext>,
) -> Result<String, RetrieveOfferDetailsError> {
    use retailer_sauce::prelude::InitialFillIntegration;

    Ok(storefront_engine(rc)?.details(fetcher, token, context, id)?)
}

#[cfg(test)]
mod stamp_tests {
    use super::*;

    fn time() -> DateTime<Utc> {
        acquired_at("2026-11-12T09:10:11.123456789Z".parse().unwrap())
    }

    const STAMP: &str = r#""acquired_at":"2026-11-12T09:10:11.123456Z""#;

    #[test]
    fn capture_truncates_to_microseconds() {
        assert_eq!(
            time(),
            "2026-11-12T09:10:11.123456Z"
                .parse::<DateTime<Utc>>()
                .unwrap()
        );
    }

    #[test]
    fn stamp_preserves_every_other_byte() {
        // A long numeric literal, unsorted keys and escapes must survive verbatim.
        let body = " \t\r\n{\"z\":12345678901234567890.12345678901234567890e-3,\"a\":\"\\u00e9\\\"q\\\\\",\"m\":[1.0, 2e400]}\n";
        let stamped = stamp_acquired_at(body, time()).unwrap();
        assert_eq!(
            stamped,
            format!(
                " \t\r\n{{{STAMP},\"z\":12345678901234567890.12345678901234567890e-3,\"a\":\"\\u00e9\\\"q\\\\\",\"m\":[1.0, 2e400]}}\n"
            )
        );
        assert_eq!(stamped.replacen(&format!("{STAMP},"), "", 1), body);
    }

    #[test]
    fn stamp_omits_the_separator_for_an_empty_object() {
        for (body, expected) in [
            ("{}", format!("{{{STAMP}}}")),
            ("{ }", format!("{{{STAMP} }}")),
            ("\n{\n}\n", format!("\n{{{STAMP}\n}}\n")),
        ] {
            assert_eq!(stamp_acquired_at(body, time()).unwrap(), expected);
        }
    }

    #[test]
    fn stamp_rejects_a_bom_a_non_object_or_an_existing_key() {
        for body in [
            "\u{feff}{}",
            "[]",
            "null",
            "\"text\"",
            "{",
            "{} {}",
            "{\"acquired_at\":null}",
            "{\"a\":1,\"acquired\\u005fat\":\"2026-11-12T09:10:11Z\"}",
        ] {
            assert!(stamp_acquired_at(body, time()).is_err(), "{body:?}");
        }
    }
}
