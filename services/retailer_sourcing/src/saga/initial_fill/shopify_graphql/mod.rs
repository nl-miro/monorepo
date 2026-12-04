//! Shopify GraphQL initial-fill saga.

mod builders;
mod listener;
mod saga;

pub(super) use listener::Listener;
pub(crate) use saga::ShopifyGraphQlInitialFillSaga;

#[cfg(test)]
mod tests {
    use super::ShopifyGraphQlInitialFillSaga;
    use super::saga::ShopifyGraphQlCommand;
    use crate::platform::bus::{Command, Event, EventCommand, EventContext};
    use crate::platform::object_storage::OfferStorageMetadata;
    use crate::saga::record::DieselPgSagaRecord;
    use crate::steps::prelude::{
        ExtractGraphQlOfferDetails, GraphQlOfferDetailsExtracted, InitialFillRequested,
        OfferDetailsRetrievedUsingGraphQl, SourceType, StructuralizeGraphQlOfferDetails,
    };
    use retailer_data_extractor::load_retailer_config;
    use retailer_sauce::prelude::StorefrontToken;
    use retailer_sauce::retailers::config::offer_details::SourcingStrategy;
    use serde_json::{Value, from_str, json};
    use shared::retailer::RetailerCode;
    use uuid::Uuid;

    #[test]
    fn detail_commands_expect_the_strategy_offer_details_version() {
        let strategy = SourcingStrategy::GraphQl {
            catalog_version: 1,
            offer_details_version: 4,
        };
        let saga = ShopifyGraphQlInitialFillSaga::new(
            Uuid::now_v7(),
            Uuid::now_v7(),
            RetailerCode::AnkerAu,
            Some(strategy),
        );
        let record = DieselPgSagaRecord::try_from(saga.clone()).unwrap();
        let saga = ShopifyGraphQlInitialFillSaga::try_from(record).unwrap();
        let ids = vec!["gid://shopify/Product/1".to_string()];
        let mut commands = saga
            .on_product_catalog_ids_retrieved(ids.clone(), None, None)
            .unwrap();
        let Some(ShopifyGraphQlCommand::RetrieveOfferDetailsUsingGraphQl(command)) = commands.pop()
        else {
            panic!("expected an offer details command");
        };
        assert_eq!(command.expected_version, Some(4));

        let legacy = DieselPgSagaRecord {
            saga_id: Uuid::now_v7(),
            correlation_id: Uuid::now_v7(),
            saga_type: ShopifyGraphQlInitialFillSaga::SAGA_TYPE.into(),
            payload: json!({"retailer_code": "ankerau"}),
        };
        let legacy = ShopifyGraphQlInitialFillSaga::try_from(legacy).unwrap();
        let mut commands = legacy
            .on_product_catalog_ids_retrieved(ids, None, None)
            .unwrap();
        let Some(ShopifyGraphQlCommand::RetrieveOfferDetailsUsingGraphQl(command)) = commands.pop()
        else {
            panic!("expected an offer details command");
        };
        assert_eq!(command.expected_version, None);
    }

    #[test]
    fn starting_envelopes_use_the_saga_id_as_correlation_and_event_id_as_causation() {
        let id = Uuid::now_v7();
        let request_id = Uuid::now_v7();
        let context = EventContext {
            event_id: Uuid::now_v7(),
            correlation_id: Some(request_id),
            causation_id: None,
            source: None,
        };

        for rc in [RetailerCode::AnkerAu, RetailerCode::UgreenEu] {
            let saga = ShopifyGraphQlInitialFillSaga::new(id, request_id, rc, None);
            let commands = saga.on_initial_fill_requested().unwrap();
            assert!(!commands.is_empty());

            for command in commands {
                let envelope = command
                    .into_envelope(saga.saga_id(), InitialFillRequested::NAME, &context)
                    .unwrap();
                let metadata = envelope.metadata.unwrap();
                assert_eq!(metadata.correlation_id, Some(id));
                assert_eq!(metadata.causation_id, Some(context.event_id));
            }
        }
    }

    #[test]
    fn derived_commands_carry_offer_details_and_use_the_source_object_for_identity() {
        let saga_id = Uuid::now_v7();
        let rc = RetailerCode::AnkerAu;
        let saga = ShopifyGraphQlInitialFillSaga::new(saga_id, Uuid::now_v7(), rc, None);
        let raw = OfferStorageMetadata {
            acquired_at: "2026-11-12T00:00:00.123456Z".parse().unwrap(),
            content_size: 10,
            object_storage_id: Uuid::now_v7(),
            external_id: Uuid::now_v7(),
        };
        let fetched = OfferDetailsRetrievedUsingGraphQl {
            offer_id: Uuid::now_v7(),
            context: None,
            rc,
            acquired_at: raw.acquired_at,
            storage: raw,
            source: SourceType::GraphQl {
                product_id: "gid://shopify/Product/1".into(),
            },
        };
        let extracted = GraphQlOfferDetailsExtracted {
            offer_id: fetched.offer_id,
            rc: fetched.rc,
            source: fetched.source.clone(),
            storage: OfferStorageMetadata {
                object_storage_id: Uuid::now_v7(),
                external_id: raw.object_storage_id,
                ..raw
            },
            acquired_at: fetched.acquired_at,
        };

        for (command, event_name, name, payload, source_id) in [
            (
                saga.on_offer_details_fetched(
                    fetched.offer_id,
                    fetched.rc,
                    fetched.source.clone(),
                    fetched.storage,
                    fetched.acquired_at,
                ),
                OfferDetailsRetrievedUsingGraphQl::NAME,
                ExtractGraphQlOfferDetails::NAME,
                json!({
                    "offer_id": fetched.offer_id,
                    "retailer_code": fetched.rc,
                    "source": fetched.source,
                    "storage": fetched.storage,
                    "acquired_at": fetched.acquired_at,
                }),
                raw.object_storage_id,
            ),
            (
                saga.on_offer_details_extracted(
                    extracted.offer_id,
                    extracted.rc,
                    extracted.source.clone(),
                    extracted.storage,
                    extracted.acquired_at,
                ),
                GraphQlOfferDetailsExtracted::NAME,
                StructuralizeGraphQlOfferDetails::NAME,
                json!(extracted),
                extracted.storage.object_storage_id,
            ),
        ] {
            let context = EventContext {
                event_id: Uuid::now_v7(),
                correlation_id: Some(saga_id),
                causation_id: None,
                source: None,
            };
            let envelope = command
                .into_envelope(saga_id, event_name, &context)
                .unwrap();
            let meta = envelope.metadata.unwrap();
            assert_eq!(envelope.command.command_type, name);
            assert_eq!(
                from_str::<Value>(&envelope.command.payload).unwrap(),
                payload
            );
            assert_eq!(meta.command_id, Uuid::new_v5(&source_id, name.as_bytes()));
            assert_eq!(meta.causation_id, Some(context.event_id));
            assert_eq!(meta.correlation_id, Some(saga_id));
            assert_eq!(meta.source, Some(format!("event:{event_name}")));
        }
    }

    #[test]
    fn starts_each_configured_storefront_with_its_token_policy_and_locales() {
        let mut token_stores = Vec::new();
        let mut tokenless_stores = Vec::new();
        for rc in RetailerCode::ALL {
            let Ok(config) = load_retailer_config(rc) else {
                continue;
            };
            if !matches!(config.strategy(), SourcingStrategy::GraphQl { .. }) {
                continue;
            }
            let id = Uuid::now_v7();
            let saga = ShopifyGraphQlInitialFillSaga::new(
                id,
                Uuid::now_v7(),
                rc,
                Some(config.strategy().clone()),
            );
            let initial = saga.on_initial_fill_requested().unwrap();
            let (commands, token) = if config.attempts_token() {
                token_stores.push(rc);
                let [ShopifyGraphQlCommand::Token(command)] = initial.as_slice() else {
                    panic!("expected one token command for {rc:?}");
                };
                assert_eq!(command.rc, rc);
                assert_eq!(command.url, config.storefront_url());
                let token = Some(StorefrontToken::new("test-token".into()).unwrap());
                let output = (
                    saga.on_storefront_token_acquired(token.clone()).unwrap(),
                    token,
                );

                output
            } else {
                tokenless_stores.push(rc);
                let output = (initial, None);

                output
            };

            let locales = config.initial_fill_contexts().unwrap();
            assert_eq!(commands.len(), locales.len());

            for (queued, locale) in commands.into_iter().zip(locales) {
                let ShopifyGraphQlCommand::CatalogProductIds(command) = queued else {
                    panic!("expected a catalog command for {rc:?}");
                };
                assert_eq!(command.rc, rc);
                assert_eq!(command.context, Some(locale));
                assert_eq!(command.storefront_token, token);
            }
        }
        assert!(token_stores.contains(&RetailerCode::AnkerCom));
        assert!(token_stores.contains(&RetailerCode::AnkerAu));
        assert!(!tokenless_stores.contains(&RetailerCode::AnkerAu));
        assert!(tokenless_stores.contains(&RetailerCode::UgreenEu));
    }
}
