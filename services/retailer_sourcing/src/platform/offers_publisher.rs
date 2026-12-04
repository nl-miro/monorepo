//! Temporary HTTP outbox transport. Only durable inbox acceptance completes a row.

use io::Error;
use io::Result as IoResult;
use serde_json::Value;
use serde_json::from_slice;
use std::env::var;

use std::{env::VarError, io};

use inbox::prelude::SubmitInboxRequest;
use inbox_client::{ConfigError, InboxClient, SubmitError};
use outbox::prelude::{OutboundMessageEnvelope, OutboxError, OutboxPublisherPort};
use tokio::runtime::Handle;

const DESTINATION: &str = "offers";
const COMMAND: &str = "ImportOfferDetails";

#[derive(Clone)]
pub struct OffersPublisher {
    client: InboxClient,
}

impl OffersPublisher {
    pub fn from_env(runtime: Handle) -> IoResult<Option<Self>> {
        Self::from_value(var("OFFERS_URL"), runtime)
    }

    fn from_value(value: Result<String, VarError>, runtime: Handle) -> IoResult<Option<Self>> {
        let output = InboxClient::from_env_value(value, runtime)
            .map(|client| {
                client.map(|client| {
                    let offers_publisher = Self { client };

                    offers_publisher
                })
            })
            .map_err(err_configuration);

        output
    }

    /// Builds a publisher for `origin`; startup reads it from the environment.
    #[cfg(test)]
    pub fn new(origin: &str, runtime: Handle) -> IoResult<Self> {
        let output = InboxClient::new(origin, runtime)
            .map(|client| {
                let offers_publisher = Self { client };

                offers_publisher
            })
            .map_err(err_configuration);

        output
    }
}

impl OutboxPublisherPort for OffersPublisher {
    /// Called on Mulac's blocking worker; the application owns the async runtime.
    fn publish(&self, envelope: OutboundMessageEnvelope) -> Result<(), OutboxError> {
        let expected = envelope.metadata.message_id;
        let request = submission(envelope)?;
        let output = self.client.submit(&request, expected).map_err(err_delivery);

        output
    }
}

fn submission(envelope: OutboundMessageEnvelope) -> Result<SubmitInboxRequest, OutboxError> {
    if envelope.metadata.routing_key != DESTINATION {
        return Err(err_destination());
    }
    let payload: Value = from_slice(&envelope.payload).map_err(|_| err_payload())?;
    if !payload.is_object() {
        return Err(err_payload());
    }
    let request = SubmitInboxRequest {
        payload: Some(payload),
        routing_key: COMMAND.into(),
        message_id: Some(envelope.metadata.message_id.to_string()),
        correlation_id: envelope.metadata.correlation_id.map(|id| {
            let output = id.to_string();

            output
        }),
        source: Some(envelope.metadata.source.unwrap_or_else(|| {
            let output = "retailer_sourcing".into();

            output
        })),
    };
    request.validate().map_err(|_| err_payload())?;

    Ok(request)
}

fn err_configuration(error: ConfigError) -> Error {
    match error {
        ConfigError::InvalidOrigin => Error::other(
            "OFFERS_URL must be an HTTP(S) origin without credentials, path, query or fragment",
        ),
        ConfigError::Client => Error::other("offers HTTP client could not be configured"),
    }
}
fn err_delivery(error: SubmitError) -> OutboxError {
    match error {
        SubmitError::Payload => err_payload(),
        SubmitError::Transport => err_transport(),
        SubmitError::Timeout => err_timeout(),
        SubmitError::Rejected => err_rejected(),
        SubmitError::Acknowledgement => err_acknowledgement(),
    }
}
fn err_payload() -> OutboxError {
    let outbox_error = OutboxError::Conversion(
        "outbox message must contain a valid offers inbox submission".into(),
    );

    outbox_error
}
fn err_destination() -> OutboxError {
    let outbox_error = OutboxError::Routing("outbox message destination must be offers".into());

    outbox_error
}
fn err_transport() -> OutboxError {
    let outbox_error = OutboxError::Transport("offers inbox request failed".into());

    outbox_error
}
fn err_timeout() -> OutboxError {
    let outbox_error = OutboxError::Transport("offers inbox request timed out".into());

    outbox_error
}
fn err_rejected() -> OutboxError {
    let outbox_error =
        OutboxError::Transport("offers inbox did not return durable acceptance".into());

    outbox_error
}
fn err_acknowledgement() -> OutboxError {
    let outbox_error = OutboxError::Transport("offers inbox acknowledgement is invalid".into());

    outbox_error
}

#[cfg(test)]
pub(crate) mod tests;
