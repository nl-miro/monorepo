use crate::platform::object_storage::OfferStorageMetadata;
use crate::saga::initial_fill::shopify_graphql::saga::ShopifyGraphQlCommand;
use crate::steps::prelude::{
    AcquireStorefrontToken, ExtractGraphQlOfferDetails, FetchOfferCatalogIdentifiers,
    RetrieveOfferDetailsUsingGraphQl, SourceType, StructuralizeGraphQlOfferDetails,
};
use chrono::{DateTime, Utc};
use retailer_sauce::initial_fill::RequestedContext;

use retailer_sauce::prelude::StorefrontToken;
use retailer_sauce::retailers::config::offer_details::SettingsVersion;
use retailer_sauce::retailers::config::{RetailerConfigurationError, RetailerSourcingConfig};
use shared::prelude::RetailerCode;
use uuid::Uuid;

pub fn build_acquire_storefront_token(cfg: &RetailerSourcingConfig) -> ShopifyGraphQlCommand {
    let cmd = AcquireStorefrontToken::new(cfg.retailer_code(), cfg.storefront_url().into());

    let command = ShopifyGraphQlCommand::Token(cmd);

    command
}

pub fn build_fetch_identifiers(
    cfg: &RetailerSourcingConfig,
    token: Option<StorefrontToken>,
) -> Result<Vec<ShopifyGraphQlCommand>, RetailerConfigurationError> {
    let mut commands = Vec::new();

    for context in cfg.initial_fill_contexts().unwrap() {
        let cmd = FetchOfferCatalogIdentifiers::new(cfg.retailer_code(), context, token.clone());

        let wrapped = ShopifyGraphQlCommand::CatalogProductIds(cmd);

        commands.push(wrapped);
    }

    Ok(commands)
}

pub fn build_fetch_offer_details(
    rc: RetailerCode,
    product_ids: Vec<String>,
    context: Option<RequestedContext>,
    token: Option<StorefrontToken>,
    expected_version: Option<SettingsVersion>,
) -> Result<Vec<ShopifyGraphQlCommand>, RetailerConfigurationError> {
    let mut commands = vec![];

    for product_id in product_ids {
        let offer_id = Uuid::now_v7();

        let source = SourceType::GraphQl { product_id };
        let cmd = RetrieveOfferDetailsUsingGraphQl::new(
            offer_id,
            rc.clone(),
            context.clone(),
            token.clone(),
            source,
            expected_version,
        );

        let wrapped = ShopifyGraphQlCommand::RetrieveOfferDetailsUsingGraphQl(cmd);

        commands.push(wrapped);
    }

    Ok(commands)
}

pub fn build_extract_offer_details(
    offer_id: Uuid,
    rc: RetailerCode,
    source: SourceType,
    storage: OfferStorageMetadata,
    acquired_at: DateTime<Utc>,
) -> ShopifyGraphQlCommand {
    let cmd = ExtractGraphQlOfferDetails {
        offer_id,
        rc,
        source,
        storage,
        acquired_at,
    };

    let command = ShopifyGraphQlCommand::ExtractGraphQlOfferDetails(cmd);

    command
}

pub fn build_structuralize_offer_details(
    offer_id: Uuid,
    rc: RetailerCode,
    source: SourceType,
    storage: OfferStorageMetadata,
    acquired_at: DateTime<Utc>,
) -> ShopifyGraphQlCommand {
    let cmd = StructuralizeGraphQlOfferDetails {
        offer_id,
        rc,
        source,
        storage,
        acquired_at,
    };

    let command = ShopifyGraphQlCommand::StructuralizeGraphQlOfferDetails(cmd);

    command
}
