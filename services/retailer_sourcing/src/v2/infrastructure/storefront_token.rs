use crate::platform::http::Client;
use retailer_sauce::prelude::{Http as Fetch, HttpError, StorefrontToken};
use std::env::VarError;
use std::env::var;

impl Fetch for Client {
    fn configured_token(&self, name: &str) -> Result<Option<StorefrontToken>, HttpError> {
        let invalid = |source| {
            let invalid_credential = HttpError::InvalidCredential {
                name: name.to_owned(),
                source,
            };

            invalid_credential
        };

        match var(name) {
            Ok(value) => {
                let output = StorefrontToken::new(value)
                    .map(Some)
                    .map_err(|error| invalid(Box::new(error)));

                output
            }
            Err(VarError::NotPresent) => Ok(None),
            Err(error) => Err(invalid(Box::new(error))),
        }
    }
    fn get(&self, url: &str) -> Result<String, HttpError> {
        let output = Client::get_storefront(self, url).map_err(|error| {
            let http_error = HttpError::Request(Box::new(error));

            http_error
        });

        output
    }
}
