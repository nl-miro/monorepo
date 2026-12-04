//! Event listener for the Shopify GraphQL initial-fill saga.

use super::saga::ShopifyGraphQlCommand;
use crate::platform::bus::{Command, EventCommand, EventContext, event_command_envelope};
use crate::saga::model::InvalidSagaId;
use crate::saga::prelude::{DieselPgSagaRepository, ShopifyGraphQlInitialFillSaga};
use crate::saga::repository::{RepositoryError, SagaRepository};
use crate::steps::prelude::{
    ExtractGraphQlOfferDetails, GraphQlOfferDetailsExtracted, InitialFillRequested,
    OfferCatalogIdsRetrieved, OfferDetailsRetrievedUsingGraphQl, StorefrontTokenAcquired,
    StructuralizeGraphQlOfferDetails,
};
use kernel::prelude::NewCommandEnvelope;
use retailer_sauce::retailers::config::RetailerConfigurationError;
use retailer_sauce::retailers::config::offer_details::SourcingStrategy;
use serde_json::Error as JsonError;
use std::sync::Arc;
use thiserror::Error;
use uuid::Uuid;

pub(crate) struct Listener {
    // TODO:
    //     1. Make the listener generic — recommended here
    //
    //     pub(crate) struct Listener<R> {
    //     repository: R,
    //     }
    //
    //     impl<R> Listen for Listener<R>
    //     where
    //     R: SagaRepository + Send + Sync + 'static,
    //     {
    //     // Existing associated types and methods.
    // }
    //
    // Production uses Listener<DieselPgSagaRepository>; tests can use a fake repository. Your existing SagaRepository stays unchanged. The Send + Sync + 'static bounds are required by Listen.
    //
    // This matches the pattern already used by the export-message listener.
    // TODO:
    repository: Arc<DieselPgSagaRepository>,
}

#[derive(Debug, Error)]
pub(crate) enum ListenerError {
    #[error("initial fill event is missing its correlation ID")]
    MissingCorrelation,
    #[error("invalid initial fill correlation ID")]
    InvalidCorrelation(#[from] InvalidSagaId),
    #[error("could not prepare initial fill")]
    Preparation(#[from] RetailerConfigurationError),
    #[error(transparent)]
    Repository(#[from] RepositoryError),
    #[error("initial fill request conflicts with the stored saga {0:?}")]
    Conflict(Uuid),
}

#[rustfmt::skip]
impl Listener {
    pub(crate) fn new(repository: Arc<DieselPgSagaRepository>) -> Self {
        let listener = Self { repository }; listener
    }

    pub(crate) fn on_initial_fill_requested(&self, event: InitialFillRequested, context: &EventContext) -> Result<(Uuid, Vec<ShopifyGraphQlCommand>), ListenerError> {

        let saga_id = event.saga_id();

        if !matches!(event.strategy(), SourcingStrategy::GraphQl { .. }) {
            { let output = (saga_id.into(), Vec::new()); return Ok(output); };
        }

        let correlation_id = context
            .correlation_id
            .ok_or(ListenerError::MissingCorrelation)?;

        let saga =
            ShopifyGraphQlInitialFillSaga::new(saga_id, correlation_id, event.rc(), Some(event.strategy()));

        let commands = saga.on_initial_fill_requested()?;

        match self.repository.insert(saga.clone()) {
            Ok(()) => {}
            Err(error) if error.is_duplicate() => {
                if self
                    .repository
                    .load::<ShopifyGraphQlInitialFillSaga>(saga_id)?
                    != saga
                {
                    { let listener_error = ListenerError::Conflict(saga_id); return Err(listener_error); };
                }
            }
            Err(error) => { let output = error.into(); return Err(output); },
        }

        let output = (saga_id, commands); Ok(output)
    }

    pub(crate) fn on_storefront_token_acquired(&self, event: StorefrontTokenAcquired, context: &EventContext) -> Result<(Uuid, Vec<ShopifyGraphQlCommand>), ListenerError> {
        let saga = self.load_saga(context)?;
        let commands = saga.on_storefront_token_acquired(event.storefront_token)?;

        let output = (saga.saga_id(), commands); Ok(output)
    }

    pub(crate) fn on_product_catalog_ids_retrieved(&self, event: OfferCatalogIdsRetrieved, context: &EventContext) -> Result<(Uuid, Vec<ShopifyGraphQlCommand>), ListenerError> {

        let saga = self.load_saga(context)?;
        let commands = saga.on_product_catalog_ids_retrieved(
            event.product_ids,
            event.context,
            event.storefront_token,
        )?;

        let output = (saga.saga_id(), commands); Ok(output)
    }

    pub(crate) fn on_offer_details_fetched(&self, event: OfferDetailsRetrievedUsingGraphQl, context: &EventContext) -> Result<(Uuid, Vec<ShopifyGraphQlCommand>), ListenerError> {

        let saga = self.load_saga(context)?;
        let command = saga.on_offer_details_fetched(
            event.offer_id,
            event.rc,
            event.source,
            event.storage,
            event.acquired_at,
        );
        let output = (saga.saga_id(), vec![command]); Ok(output)
    }

    pub(crate) fn on_offer_details_extracted(&self, event: GraphQlOfferDetailsExtracted,  context: &EventContext) -> Result<(Uuid, Vec<ShopifyGraphQlCommand>), ListenerError> {

        let saga = self.load_saga(context)?;
        let command = saga.on_offer_details_extracted(
            event.offer_id,
            event.rc,
            event.source,
            event.storage,
            event.acquired_at,
        );
        let output = (saga.saga_id(), vec![command]); Ok(output)
    }

    fn load_saga(
        &self,
        context: &EventContext,
    ) -> Result<ShopifyGraphQlInitialFillSaga, ListenerError> {
        let correlation_id = context
            .correlation_id
            .ok_or(ListenerError::MissingCorrelation)?;

        Ok(self.repository.load(correlation_id)?)
    }
}

impl EventCommand for ShopifyGraphQlCommand {
    fn into_envelope(
        self,
        correlation_id: Uuid,
        event_name: &str,
        context: &EventContext,
    ) -> Result<NewCommandEnvelope, JsonError> {
        match self {
            Self::Token(command) => event_command_envelope(
                &command,
                Uuid::now_v7(),
                correlation_id,
                event_name,
                context,
            ),
            Self::CatalogProductIds(command) => event_command_envelope(
                &command,
                Uuid::now_v7(),
                correlation_id,
                event_name,
                context,
            ),
            Self::RetrieveOfferDetailsUsingGraphQl(command) => event_command_envelope(
                &command,
                Uuid::now_v7(),
                correlation_id,
                event_name,
                context,
            ),
            Self::ExtractGraphQlOfferDetails(command) => {
                let id = Uuid::new_v5(
                    &command.storage.object_storage_id,
                    ExtractGraphQlOfferDetails::NAME.as_bytes(),
                );

                event_command_envelope(&command, id, correlation_id, event_name, context)
            }
            Self::StructuralizeGraphQlOfferDetails(command) => {
                let id = Uuid::new_v5(
                    &command.storage.object_storage_id,
                    StructuralizeGraphQlOfferDetails::NAME.as_bytes(),
                );

                event_command_envelope(&command, id, correlation_id, event_name, context)
            }
        }
    }
}
