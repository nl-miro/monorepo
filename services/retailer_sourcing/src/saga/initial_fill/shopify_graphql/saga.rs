//! Saga domain entities.

use crate::platform::object_storage::OfferStorageMetadata;
use crate::saga::initial_fill::shopify_graphql::builders::{
    build_acquire_storefront_token, build_extract_offer_details, build_fetch_identifiers,
    build_fetch_offer_details, build_structuralize_offer_details,
};
use crate::saga::prelude::RecordableSaga;
use crate::saga::record::{DieselPgSagaRecord, SagaRecordError, SagaTypeMismatch};
use crate::steps::prelude::{
    AcquireStorefrontToken, ExtractGraphQlOfferDetails, FetchOfferCatalogIdentifiers,
    RetrieveOfferDetailsUsingGraphQl, SourceType, StructuralizeGraphQlOfferDetails,
};
use chrono::{DateTime, Utc};
use retailer_data_extractor::load_retailer_config;
use retailer_sauce::initial_fill::RequestedContext;
use retailer_sauce::prelude::StorefrontToken;
use retailer_sauce::retailers::config::RetailerConfigurationError;
use retailer_sauce::retailers::config::offer_details::{SettingsVersion, SourcingStrategy};
use serde::{Deserialize, Serialize};
use serde_json::json;
use shared::retailer::RetailerCode;
use uuid::Uuid;

#[derive(Serialize, Deserialize, Clone, Debug, Eq, PartialEq)]
pub(crate) struct ShopifyGraphQlInitialFillSaga {
    saga_id: Uuid,
    correlation_id: Uuid,
    #[serde(rename = "retailer_code")]
    rc: RetailerCode,
    /// The strategy the fill started with; absent for sagas stored before it was recorded.
    strategy: Option<SourcingStrategy>,
}

impl RecordableSaga for ShopifyGraphQlInitialFillSaga {}

impl ShopifyGraphQlInitialFillSaga {
    pub(crate) const SAGA_TYPE: &'static str = "ShopifyGraphQlInitialFill";

    pub(super) fn saga_id(&self) -> Uuid {
        self.saga_id
    }

    pub(crate) fn new(
        saga_id: Uuid,
        correlation_id: Uuid,
        rc: RetailerCode,
        strategy: Option<SourcingStrategy>,
    ) -> Self {
        let shopify_graph_ql_initial_fill_saga = Self {
            saga_id,
            correlation_id,
            rc,
            strategy,
        };

        shopify_graph_ql_initial_fill_saga
    }

    /// The offer-details version fetched artifacts are expected to match.
    fn offer_details_version(&self) -> Option<SettingsVersion> {
        match self.strategy {
            Some(SourcingStrategy::GraphQl {
                offer_details_version,
                ..
            }) => Some(offer_details_version),
            _ => None,
        }
    }
}

pub(crate) enum ShopifyGraphQlCommand {
    Token(AcquireStorefrontToken),
    CatalogProductIds(FetchOfferCatalogIdentifiers),
    RetrieveOfferDetailsUsingGraphQl(RetrieveOfferDetailsUsingGraphQl),
    ExtractGraphQlOfferDetails(ExtractGraphQlOfferDetails),
    StructuralizeGraphQlOfferDetails(StructuralizeGraphQlOfferDetails),
}

#[rustfmt::skip]
impl ShopifyGraphQlInitialFillSaga {
    pub(crate) fn on_initial_fill_requested(&self) -> Result<Vec<ShopifyGraphQlCommand>, RetailerConfigurationError> {
        let cfg = load_retailer_config(self.rc)?;

        if cfg.attempts_token() {
            let cmd = build_acquire_storefront_token(&cfg);

            let items = vec![cmd]; Ok(items)
        } else {
            build_fetch_identifiers(&cfg, None)
        }
    }

    pub(super) fn on_storefront_token_acquired(&self, storefront_token: Option<StorefrontToken>) -> Result<Vec<ShopifyGraphQlCommand>, RetailerConfigurationError> {


        let cfg = load_retailer_config(self.rc)?;

        build_fetch_identifiers(&cfg, storefront_token)
    }

    pub(super) fn on_product_catalog_ids_retrieved(&self, product_ids: Vec<String>, context: Option<RequestedContext>, token: Option<StorefrontToken>) -> Result<Vec<ShopifyGraphQlCommand>, RetailerConfigurationError> {


        build_fetch_offer_details(self.rc, product_ids, context, token, self.offer_details_version())
    }

    pub(super) fn on_offer_details_fetched(&self,offer_id: Uuid, rc: RetailerCode, source: SourceType, storage: OfferStorageMetadata, acquired_at: DateTime<Utc>) -> ShopifyGraphQlCommand {

        build_extract_offer_details(offer_id,rc, source, storage, acquired_at)
    }

    pub(super) fn on_offer_details_extracted(&self,offer_id: Uuid, rc: RetailerCode, source: SourceType, storage: OfferStorageMetadata, acquired_at: DateTime<Utc>) -> ShopifyGraphQlCommand {

        build_structuralize_offer_details(offer_id,rc, source, storage, acquired_at)
    }
}

impl TryFrom<ShopifyGraphQlInitialFillSaga> for DieselPgSagaRecord {
    type Error = SagaTypeMismatch;

    fn try_from(fill: ShopifyGraphQlInitialFillSaga) -> Result<Self, Self::Error> {
        let res = DieselPgSagaRecord {
            saga_id: fill.saga_id,
            correlation_id: fill.correlation_id,
            saga_type: ShopifyGraphQlInitialFillSaga::SAGA_TYPE.into(),
            payload: json!({"retailer_code": fill.rc, "strategy": fill.strategy}),
        };

        Ok(res)
    }
}

impl TryFrom<DieselPgSagaRecord> for ShopifyGraphQlInitialFillSaga {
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
