//! Sourcing's policy over types received from the retailer libraries.
//!
//! Which locale contexts an initial fill crawls is decided by sourcing, not by
//! `retailer_sauce`; this moved here from `retailer_sauce::request_initial_fill` in 0.3.0.
//! Every initial-fill storefront uses `retailer_sauce`'s shared Shopify engine,
//! built from the retailer's storefront configuration.

use retailer_data_extractor::load_retailer_config;
use retailer_sauce::retailers::config::RetailerConfigurationError;
use retailer_sauce::shopify::graphql::Engine;
use shared::retailer::RetailerCode;

/// The Shopify engine for a retailer's storefront, or an error when the
/// retailer has no storefront configuration.
pub(crate) fn storefront_engine(rc: RetailerCode) -> Result<Engine, InitialFillNotConfigured> {
    let engine = Engine::new(load_retailer_config(rc)?);

    Ok(engine)
}

/// The retailer has no storefront configuration.
#[derive(Debug, thiserror::Error)]
#[error("initial fill is not configured")]
pub(crate) struct InitialFillNotConfigured(#[from] RetailerConfigurationError);

#[cfg(test)]
mod tests {
    use retailer_data_extractor::load_retailer_config;
    use retailer_sauce::prelude::RetailerCode;

    #[test]
    fn inventory_contexts_exclude_advertised_entries_and_preserve_countryless_languages() {
        let contexts = |rc| {
            let output = load_retailer_config(rc)
                .unwrap()
                .initial_fill_contexts()
                .unwrap();

            output
        };
        let ca = contexts(RetailerCode::AnkerCa);
        assert_eq!(
            ca.iter()
                .map(|c| (
                    c.country.map(|country| country.as_str()),
                    c.language.as_str()
                ))
                .collect::<Vec<_>>(),
            [(Some("CA"), "EN"), (Some("CA"), "FR")]
        );
        assert_eq!(
            contexts(RetailerCode::AnkerEu)[0]
                .country
                .map(|country| country.as_str()),
            Some("AT")
        );
        assert_eq!(contexts(RetailerCode::AnkerDe).len(), 1);
        let eu = contexts(RetailerCode::MinisForumEu);
        assert_eq!(
            eu.iter()
                .map(|c| (
                    c.country.map(|country| country.as_str()),
                    c.language.as_str()
                ))
                .collect::<Vec<_>>(),
            [(None, "EN")]
        );
        let main = contexts(RetailerCode::UgreenCom);
        assert_eq!(main.len(), 2);
        assert!(main.iter().all(|c| c.currency.is_none()));
    }
}
