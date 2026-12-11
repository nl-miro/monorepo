//! Step that acquires a storefront token.

use crate::platform::bus::{Command, Event, Handle};
use crate::platform::octopus::OctopusHttp;
use crate::v2::prelude::{InitialFillNotConfigured, storefront_engine};
use chrono::{DateTime, Utc};
pub use retailer_sauce::prelude::Http as Fetch;
use retailer_sauce::prelude::{InitialFillError, InitialFillIntegration, StorefrontToken};
use retailer_sauce::shopify::graphql::Engine;
use serde::{Deserialize, Serialize};
use shared::retailer::RetailerCode;
use tracing::info;

/// Acquires a storefront token from the given retailer URL.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcquireStorefrontToken {
    #[serde(rename = "retailer_code")]
    pub rc: RetailerCode,
    pub url: String,
}

impl AcquireStorefrontToken {
    pub fn new(rc: RetailerCode, url: String) -> Self {
        let acquire_storefront_token = Self { rc, url };

        acquire_storefront_token
    }
}

impl Command for AcquireStorefrontToken {
    const NAME: &'static str = "AcquireStorefrontToken";
}

/// Resolving storefront access failed.
#[derive(Debug, thiserror::Error)]
pub enum AcquireStorefrontTokenError {
    #[error(transparent)]
    NotConfigured(#[from] InitialFillNotConfigured),
    #[error(transparent)]
    InitialFill(#[from] InitialFillError),
}

pub trait TokenFetcher {
    fn acquire(
        &self,
        engine: &Engine,
        url: &str,
    ) -> Result<Option<StorefrontToken>, InitialFillError>;
}

impl<T: Fetch> TokenFetcher for T {
    fn acquire(
        &self,
        engine: &Engine,
        url: &str,
    ) -> Result<Option<StorefrontToken>, InitialFillError> {
        engine.resolve_access(self, url)
    }
}

impl TokenFetcher for OctopusHttp {
    fn acquire(
        &self,
        engine: &Engine,
        url: &str,
    ) -> Result<Option<StorefrontToken>, InitialFillError> {
        let flow = self
            .flow(url)
            .with_retailer(engine.config().retailer_code());

        engine.resolve_access(&flow, url)
    }
}

pub struct Handler<F> {
    pub fetcher: F,
}

impl<F: TokenFetcher + Send + Sync + 'static> Handle for Handler<F> {
    type Command = AcquireStorefrontToken;
    type Event = StorefrontTokenAcquired;
    type Error = AcquireStorefrontTokenError;
    fn handle(
        &self,
        cmd: AcquireStorefrontToken,
    ) -> Result<Vec<Self::Event>, AcquireStorefrontTokenError> {
        let rc = cmd.rc;
        let url = cmd.url.clone();

        // TODO: convert implementation to intention
        let engine = storefront_engine(rc)?;
        let token = self.fetcher.acquire(&engine, &url)?;

        // TODO: convert implementation to intention
        info!(retailer = ?rc, has_token = token.is_some(), "Storefront access resolved");

        // TODO: convert implementation to intention
        let evt = StorefrontTokenAcquired::new(token, rc, url, Utc::now());

        let items = vec![evt];

        Ok(items)
    }
}

/// Resolves storefront access. None means an optional public token was not found.
/// Historical events containing a token string still deserialize as Some.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StorefrontTokenAcquired {
    pub storefront_token: Option<StorefrontToken>,
    #[serde(rename = "retailer_code")]
    pub rc: RetailerCode,
    pub url: String,
    pub acquired_at: DateTime<Utc>,
}

impl StorefrontTokenAcquired {
    fn new(
        storefront_token: Option<StorefrontToken>,
        rc: RetailerCode,
        url: String,
        acquired_at: DateTime<Utc>,
    ) -> Self {
        let storefront_token_acquired = Self {
            storefront_token,
            rc,
            url,
            acquired_at,
        };

        storefront_token_acquired
    }
}

impl Event for StorefrontTokenAcquired {
    const NAME: &'static str = "StorefrontTokenAcquired";
}
