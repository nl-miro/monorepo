//! Entities for the sitemap and HTML details initial-fill saga.

use crate::saga::prelude::RecordableSaga;
use crate::saga::record::{DieselPgSagaRecord, SagaRecordError, SagaTypeMismatch};
use crate::steps::prelude::{
    ConsolidateSitemap, DiscoverOffers, DownloadOfferPage, ExtractHtmlOfferDetails,
    HtmlOfferDetailsExtracted, HtmlOfferDetailsNormalized, NormalizeHtmlOfferDetails,
    OfferDiscovered, OfferPageWasDownloaded, ProcessSitemap, RetrieveSitemap, SitemapConsolidated,
    SitemapProcessed, SitemapRetrieved, StructuralizeHtmlOfferDetails,
};
use retailer_data_extractor::load_retailer_config;
use retailer_sauce::html_context::HtmlContextError;
use retailer_sauce::retailers::config::offer_details::{SettingsVersion, SourcingStrategy};
use serde::{Deserialize, Serialize};
use serde_json::json;
use shared::retailer::RetailerCode;
use uuid::Uuid;

#[derive(Serialize, Deserialize, Clone, Debug, Eq, PartialEq)]
pub(crate) struct SitemapHtmlDetailsInitialFillSaga {
    saga_id: Uuid,
    correlation_id: Uuid,
    #[serde(rename = "retailer_code")]
    rc: RetailerCode,
    /// The strategy the fill started with; absent for sagas stored before it was recorded.
    strategy: Option<SourcingStrategy>,
}

impl RecordableSaga for SitemapHtmlDetailsInitialFillSaga {}

impl SitemapHtmlDetailsInitialFillSaga {
    pub(crate) const SAGA_TYPE: &'static str = "SitemapHtmlDetailsInitialFill";

    pub(super) fn saga_id(&self) -> Uuid {
        self.saga_id
    }

    pub(crate) fn new(
        saga_id: Uuid,
        correlation_id: Uuid,
        rc: RetailerCode,
        strategy: Option<SourcingStrategy>,
    ) -> Self {
        let sitemap_html_details_initial_fill_saga = Self {
            saga_id,
            correlation_id,
            rc,
            strategy,
        };

        sitemap_html_details_initial_fill_saga
    }

    /// The sitemap version downloads are expected to match.
    fn sitemap_version(&self) -> Option<SettingsVersion> {
        match self.strategy {
            Some(SourcingStrategy::SitemapHtml {
                sitemap_version, ..
            }) => Some(sitemap_version),
            _ => None,
        }
    }

    /// The offer-details version downloaded pages are expected to match.
    fn offer_details_version(&self) -> Option<SettingsVersion> {
        match self.strategy {
            Some(SourcingStrategy::SitemapHtml {
                offer_details_version,
                ..
            }) => Some(offer_details_version),
            _ => None,
        }
    }
}

pub(crate) enum SitemapHtmlDetailsCommand {
    RetrieveSitemap(RetrieveSitemap),
    ProcessSitemap(ProcessSitemap),
    ConsolidateSitemap(ConsolidateSitemap),
    DiscoverOffers(DiscoverOffers),
    DownloadOfferPage(DownloadOfferPage),
    ExtractHtmlOfferDetails(ExtractHtmlOfferDetails),
    NormalizeHtmlOfferDetails(NormalizeHtmlOfferDetails),
    StructuralizeHtmlOfferDetails(StructuralizeHtmlOfferDetails),
}

#[rustfmt::skip]
impl SitemapHtmlDetailsInitialFillSaga {
    pub fn on_initial_fill_requested(&self) -> SitemapHtmlDetailsCommand {
        let cmd = RetrieveSitemap::expecting(self.rc, self.sitemap_version());

        let sitemap_html_details_command = SitemapHtmlDetailsCommand::RetrieveSitemap(cmd); sitemap_html_details_command
    }

    pub(super) fn on_sitemap_retrieved(&self, event: SitemapRetrieved) -> SitemapHtmlDetailsCommand {
        let command = ProcessSitemap::from(event);

        let sitemap_html_details_command = SitemapHtmlDetailsCommand::ProcessSitemap(command); sitemap_html_details_command
    }

    pub(super) fn on_sitemap_processed(&self, event: SitemapProcessed) -> SitemapHtmlDetailsCommand {
        let command = ConsolidateSitemap::from(event);

        let sitemap_html_details_command = SitemapHtmlDetailsCommand::ConsolidateSitemap(command); sitemap_html_details_command
    }

    pub(super) fn on_sitemap_consolidated(
        &self,
        event: SitemapConsolidated,
    ) -> Result<Vec<SitemapHtmlDetailsCommand>, HtmlContextError> {
        if event.product_count == 0 {
            let commands = Vec::new();

            return Ok(commands);
        }

        let config = load_retailer_config(event.rc).map_err(|_| HtmlContextError::Unsupported)?;
        let contexts = config
            .initial_fill_contexts()
            .map_err(|_| HtmlContextError::Unsupported)?;
        let mut command = DiscoverOffers::from(event);
        command.requested_contexts = Some(contexts);

        let commands = vec![SitemapHtmlDetailsCommand::DiscoverOffers(command)];

        Ok(commands)
    }

    pub(super) fn on_offer_discovered(&self, event: OfferDiscovered) -> SitemapHtmlDetailsCommand {

        let mut command = DownloadOfferPage::from(event);
        command.expected_version = self.offer_details_version();

        let sitemap_html_details_command = SitemapHtmlDetailsCommand::DownloadOfferPage(command); sitemap_html_details_command
    }

    pub(super) fn on_offer_page_was_downloaded(&self, event: OfferPageWasDownloaded) -> SitemapHtmlDetailsCommand {

        let command = ExtractHtmlOfferDetails::from(event);

        let sitemap_html_details_command = SitemapHtmlDetailsCommand::ExtractHtmlOfferDetails(command); sitemap_html_details_command
    }

    pub(super) fn on_offer_page_was_extracted(&self, event: HtmlOfferDetailsExtracted) -> SitemapHtmlDetailsCommand {

        let command = NormalizeHtmlOfferDetails::from(event);

        let sitemap_html_details_command = SitemapHtmlDetailsCommand::NormalizeHtmlOfferDetails(command); sitemap_html_details_command
    }

    pub(super) fn on_offer_was_normalized(&self, event: HtmlOfferDetailsNormalized) -> SitemapHtmlDetailsCommand {

        let command = StructuralizeHtmlOfferDetails::from(event);

        let sitemap_html_details_command = SitemapHtmlDetailsCommand::StructuralizeHtmlOfferDetails(command); sitemap_html_details_command
    }
}

impl TryFrom<SitemapHtmlDetailsInitialFillSaga> for DieselPgSagaRecord {
    type Error = SagaTypeMismatch;

    fn try_from(fill: SitemapHtmlDetailsInitialFillSaga) -> Result<Self, Self::Error> {
        let res = DieselPgSagaRecord {
            saga_id: fill.saga_id,
            correlation_id: fill.correlation_id,
            saga_type: SitemapHtmlDetailsInitialFillSaga::SAGA_TYPE.into(),
            payload: json!({"retailer_code": fill.rc, "strategy": fill.strategy}),
        };

        Ok(res)
    }
}

impl TryFrom<DieselPgSagaRecord> for SitemapHtmlDetailsInitialFillSaga {
    type Error = SagaRecordError;

    fn try_from(record: DieselPgSagaRecord) -> Result<Self, Self::Error> {
        if record.saga_type != Self::SAGA_TYPE {
            let err = SagaTypeMismatch::new(Self::SAGA_TYPE, record.saga_type);

            {
                let output = err.into();

                return Err(output);
            };
        }

        let rc = RetailerCode::deserialize(&record.payload["retailer_code"])?;
        let strategy = Option::<SourcingStrategy>::deserialize(&record.payload["strategy"])
            .map_err(SagaRecordError::InvalidStrategy)?;
        let res = Self::new(record.saga_id, record.correlation_id, rc, strategy);

        Ok(res)
    }
}
