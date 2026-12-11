//! Token-acquisition HTTP adapters.
use crate::platform::http::Client;
use crate::platform::octopus::OctopusFlow;
use retailer_sauce::initial_fill::TokenDiscoveryEvent;
use retailer_sauce::prelude::{Http, HttpError, StorefrontToken};

impl Http for OctopusFlow<'_> {
    fn configured_token(&self, name: &str) -> Result<Option<StorefrontToken>, HttpError> {
        Http::configured_token(&Client, name)
    }

    fn allows_token_asset(&self, url: &str) -> bool {
        self.allows_asset(url)
    }

    fn token_asset_priority(&self, url: &str) -> u8 {
        self.asset_priority(url)
    }

    fn token_discovery_event(&self, event: TokenDiscoveryEvent<'_>) {
        self.discovery_event(event);
    }

    fn get(&self, url: &str) -> Result<String, HttpError> {
        self.get_token_page(url)
    }
}
