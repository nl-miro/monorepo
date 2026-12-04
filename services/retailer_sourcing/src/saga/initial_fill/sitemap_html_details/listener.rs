//! Event listener for the sitemap and HTML details initial-fill saga.

use super::saga::SitemapHtmlDetailsCommand;
use crate::platform::bus::{EventCommand, EventContext, event_command_envelope};
use crate::saga::prelude::{
    DieselPgSagaRepository, RepositoryError, SagaRepository, SitemapHtmlDetailsInitialFillSaga,
};
use crate::steps::prelude::InitialFillRequested;
use crate::steps::prelude::{
    HtmlOfferDetailsExtracted, HtmlOfferDetailsNormalized, OfferDiscovered, OfferPageWasDownloaded,
    SitemapConsolidated, SitemapProcessed, SitemapRetrieved,
};
use diesel::result::Error as DieselError;
use kernel::prelude::NewCommandEnvelope;
use retailer_sauce::html_context::HtmlContextError;
use serde_json::Error as JsonError;
use std::sync::Arc;
use thiserror::Error;
use uuid::Uuid;

use retailer_sauce::retailers::config::offer_details::SourcingStrategy;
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

#[rustfmt::skip]
impl Listener {
    pub(crate) fn new(repository: Arc<DieselPgSagaRepository>) -> Self {
        let listener = Self { repository }; listener
    }

    pub(crate) fn on_initial_fill_requested(&self,event: InitialFillRequested,context: &EventContext) -> Result<(Uuid, Vec<SitemapHtmlDetailsCommand>), ListenerError> {

        let saga_id = event.saga_id();

        if !matches!(event.strategy(), SourcingStrategy::SitemapHtml { .. }) {
            { let output = (saga_id.into(), Vec::new()); return Ok(output); };
        }

        let correlation_id = context
            .correlation_id
            .ok_or(ListenerError::MissingCorrelation)?;

        let saga =
            SitemapHtmlDetailsInitialFillSaga::new(saga_id, correlation_id, event.rc(), Some(event.strategy()));

        let next_step = saga.on_initial_fill_requested();

        match self.repository.insert(saga.clone()) {
            Ok(()) => {}
            Err(error) if error.is_duplicate() => {
                if self
                    .repository
                    .load::<SitemapHtmlDetailsInitialFillSaga>(saga_id)?
                    != saga
                {
                    { let listener_error = ListenerError::Conflict(saga_id); return Err(listener_error); };
                }
            }
            Err(error) => { let output = error.into(); return Err(output); },
        }

        let output = (saga_id.into(), vec![next_step]); Ok(output)
    }

    pub(crate) fn on_sitemap_retrieved(&self,event: SitemapRetrieved,context: &EventContext) -> Result<(Uuid, Vec<SitemapHtmlDetailsCommand>), ListenerError> {
        let saga = self.load_saga(context)?;
        let command = saga.on_sitemap_retrieved(event);
        let output = (saga.saga_id().into(), vec![command]); Ok(output)
    }

    pub(crate) fn on_sitemap_processed(&self,event: SitemapProcessed,context: &EventContext) -> Result<(Uuid, Vec<SitemapHtmlDetailsCommand>), ListenerError> {
        let saga = self.load_saga(context)?;
        let command = saga.on_sitemap_processed(event);
        let output = (saga.saga_id().into(), vec![command]); Ok(output)
    }

    pub(crate) fn on_sitemap_consolidated(&self,event: SitemapConsolidated,context: &EventContext) -> Result<(Uuid, Vec<SitemapHtmlDetailsCommand>), ListenerError> {
        let saga = self.load_saga(context)?;
        let commands = saga.on_sitemap_consolidated(event)?;
        let output = (saga.saga_id().into(), commands); Ok(output)
    }

    pub(crate) fn on_offer_discovered(&self,event: OfferDiscovered,context: &EventContext) -> Result<(Uuid, Vec<SitemapHtmlDetailsCommand>), ListenerError> {
        let saga = self.load_saga(context)?;
        let command = saga.on_offer_discovered(event);
        let output = (saga.saga_id().into(), vec![command]); Ok(output)
    }

    pub(crate) fn on_offer_page_was_downloaded(&self,event: OfferPageWasDownloaded,context: &EventContext) -> Result<(Uuid, Vec<SitemapHtmlDetailsCommand>), ListenerError> {
        let saga = self.load_saga(context)?;
        let command = saga.on_offer_page_was_downloaded(event);
        let output = (saga.saga_id().into(), vec![command]); Ok(output)
    }

    pub(crate) fn on_offer_page_was_extracted(&self,event: HtmlOfferDetailsExtracted,context: &EventContext) -> Result<(Uuid, Vec<SitemapHtmlDetailsCommand>), ListenerError> {
        let saga = self.load_saga(context)?;
        let command = saga.on_offer_page_was_extracted(event);
        let output = (saga.saga_id().into(), vec![command]); Ok(output)
    }

    pub(crate) fn on_offer_was_normalized(&self,event: HtmlOfferDetailsNormalized,context: &EventContext) -> Result<(Uuid, Vec<SitemapHtmlDetailsCommand>), ListenerError> {
        let saga = self.load_saga(context)?;
        let command = saga.on_offer_was_normalized(event);
        let output = (saga.saga_id().into(), vec![command]); Ok(output)
    }

    fn load_saga(&self,context: &EventContext) -> Result<SitemapHtmlDetailsInitialFillSaga, ListenerError> {

        let correlation_id = context
            .correlation_id
            .ok_or(ListenerError::MissingCorrelation)?;

        let saga = self.repository.load(correlation_id)?;

        Ok(saga)
    }
}

#[derive(Debug, Error)]
pub(crate) enum ListenerError {
    #[error(transparent)]
    Context(#[from] HtmlContextError),
    #[error("initial fill event is missing its correlation ID")]
    MissingCorrelation,
    #[error("initial fill correlation ID must be a UUIDv7")]
    InvalidCorrelation,
    #[error(transparent)]
    Repository(#[from] RepositoryError),
    #[error("initial fill request conflicts with the stored saga {0:?}")]
    Conflict(Uuid),
}

impl ListenerError {
    pub(crate) fn is_standalone(&self) -> bool {
        matches!(
            self,
            Self::MissingCorrelation
                | Self::InvalidCorrelation
                | Self::Repository(RepositoryError::Database(DieselError::NotFound))
        )
    }
}

#[rustfmt::skip]
impl EventCommand for SitemapHtmlDetailsCommand {
    fn into_envelope(self, correlation_id: Uuid, event_name: &str, context: &EventContext) -> Result<NewCommandEnvelope, JsonError> {
        match self {
            // Each sitemap event yields at most one command. Reuse its ID on redelivery.
            Self::RetrieveSitemap(command) =>    event_command_envelope(&command, context.event_id, correlation_id, event_name, context),
            Self::ProcessSitemap(command) =>     event_command_envelope(&command, context.event_id, correlation_id, event_name, context),
            Self::ConsolidateSitemap(command) => event_command_envelope(&command, context.event_id, correlation_id, event_name, context),
            Self::DiscoverOffers(command) =>     event_command_envelope(&command, context.event_id, correlation_id, event_name, context),
            Self::DownloadOfferPage(command) =>  event_command_envelope(&command, context.event_id, correlation_id, event_name, context),
            Self::ExtractHtmlOfferDetails(command) =>   event_command_envelope(&command, context.event_id, correlation_id, event_name, context),
            Self::NormalizeHtmlOfferDetails(command) =>     event_command_envelope(&command, context.event_id, correlation_id, event_name, context),
            Self::StructuralizeHtmlOfferDetails(command) => event_command_envelope(&command, context.event_id, correlation_id, event_name, context),
        }
    }
}
