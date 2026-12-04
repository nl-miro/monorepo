//! Paced HTTP only. Each retailer builds and validates its own requests.
use crate::platform::http::{Client, OfferClient};
use retailer_sauce::prelude::GraphqlRequest;
use retailer_sauce::prelude::Http;
use retailer_sauce::prelude::HttpError;
use retailer_sauce::prelude::StorefrontToken;
use serde_json::Value;
use serde_json::from_str;
use serde_json::to_string;
use std::thread::sleep;
use std::time::Duration;
impl Http for OfferClient {
    fn configured_token(&self, name: &str) -> Result<Option<StorefrontToken>, HttpError> {
        Http::configured_token(&Client, name)
    }
    fn get(&self, url: &str) -> Result<String, HttpError> {
        let output = self
            .get_storefront(url)
            .map_err(|error| HttpError::Request(Box::new(error)));

        output
    }

    fn post(
        &self,
        url: &str,
        request: &GraphqlRequest,
        token: Option<&StorefrontToken>,
    ) -> Result<Value, HttpError> {
        let body = to_string(request).map_err(HttpError::Encode)?;
        sleep(Duration::from_secs(6));
        let response = match token {
            Some(token) => self.post_storefront_json(url, &body, token.as_str()),
            None => self.post_storefront_json_with_access(url, &body, None),
        }
        .map_err(|error| {
            let http_error = HttpError::Request(Box::new(error));

            http_error
        })?;
        let output = from_str(&response).map_err(HttpError::InvalidJson);

        output
    }
}
