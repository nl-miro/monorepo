//! Storefront access discovery through Octopus. It supports GET only.
use crate::platform::http::Client;
use crate::platform::octopus::OctopusHttp;
use retailer_sauce::prelude::Http;
use retailer_sauce::prelude::HttpError;
use retailer_sauce::prelude::StorefrontToken;

impl Http for OctopusHttp {
    fn configured_token(&self, name: &str) -> Result<Option<StorefrontToken>, HttpError> {
        Http::configured_token(&Client, name)
    }

    fn get(&self, url: &str) -> Result<String, HttpError> {
        let output = self
            .get_page(url)
            .map_err(|error| HttpError::Request(Box::new(error)));

        output
    }
}
