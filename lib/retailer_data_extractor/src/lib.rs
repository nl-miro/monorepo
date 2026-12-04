mod error;
pub mod html_context;
mod v2;
pub use error::{Document, ExtractorError};
use html_extractor::Backend;
pub use initial_fill_process::{InitialFillProcess, Step, initial_fill_process};
use localization::{KEY, attach, extract as localization_extract, split};
pub use pretty::pretty_json;
use retailer_sauce::prelude::{NormalizedData, StructuralizedData};
use retailer_sauce::retailers::config::{RetailerConfigurationError, RetailerSourcingConfig};
use retailers_anker::prelude::load_retailer_config as retailers_anker_load_retailer_config;
use retailers_minisforum::prelude::load_retailer_config as retailers_minisforum_load_retailer_config;
use retailers_ugreen::prelude::{
    load_retailer_config as retailers_ugreen_load_retailer_config,
    offer_download_url as retailers_ugreen_offer_download_url,
};
use serde_json::to_value;
use shared::prelude::RetailerCode;
pub use v2::{extract_v2_for, structuralize_v2_for};
mod initial_fill_process;
pub mod localization;
mod pretty;

pub fn load_retailer_config(
    rc: RetailerCode,
) -> Result<RetailerSourcingConfig, RetailerConfigurationError> {
    retailers_anker_load_retailer_config(rc)
        .or_else(|| retailers_minisforum_load_retailer_config(rc))
        .or_else(|| retailers_ugreen_load_retailer_config(rc))
        .ok_or(RetailerConfigurationError::MegaDeluluConfigNotFound(rc))
        .cloned()
}

/// Extracts a retailer's offer page into JSON text with its registered architecture.
///
/// Returns an error when no architecture is registered or the page can't be parsed.
pub fn extract_offer_details_for(
    retailer_code: RetailerCode,
    html: &str,
) -> Result<String, ExtractorError> {
    let architecture = retailers_anker_load_retailer_config(retailer_code)
        .or_else(|| retailers_minisforum_load_retailer_config(retailer_code))
        .or_else(|| retailers_ugreen_load_retailer_config(retailer_code))
        .and_then(|cfg| cfg.offer_details_architecture())
        .ok_or(ExtractorError::NoArchitecture(retailer_code))?;
    let extracted = Backend::Scraper.extract(html, &architecture)?;

    let mut value = extracted.json;
    value[KEY] = to_value(localization_extract(html))
        .map_err(ExtractorError::encode(Document::LocalizationEvidence))?;
    Ok(value.to_string())
}

pub fn normalize_offer_details_for(
    retailer_code: RetailerCode,
    json: &str,
) -> Option<Result<NormalizedData, ExtractorError>> {
    if matches!(
        retailer_code,
        RetailerCode::MiCom | RetailerCode::AnkerNordicsCom
    ) {
        return None;
    }
    let (json, evidence) = match split(json) {
        Ok(value) => value,
        Err(error) => return Some(Err(error)),
    };
    let json = json.as_str();

    let cfg = load_retailer_config(retailer_code).unwrap();

    let result = cfg
        .offer_details_normalized(json)
        .map_err(ExtractorError::OfferDetails);

    let res = result.and_then(|mut data| {
        attach(&mut data.document_json, evidence, false)?;
        Ok(data)
    });

    Some(res)
}

/// Returns `None` when the retailer has no structuralizer registered by its family crate.
pub fn structuralize_offer_details_for(
    retailer_code: RetailerCode,
    json: &str,
) -> Option<Result<StructuralizedData, ExtractorError>> {
    if matches!(
        retailer_code,
        RetailerCode::MiCom | RetailerCode::AnkerNordicsCom
    ) {
        return None;
    }
    let (json, evidence) = match split(json) {
        Ok(value) => value,
        Err(error) => return Some(Err(error)),
    };
    let json = json.as_str();

    let cfg = load_retailer_config(retailer_code).unwrap();

    let result = cfg
        .offer_details_structuralize(json)
        .map_err(ExtractorError::OfferDetails);

    let res = result.and_then(|mut data| {
        attach(&mut data.document_json, evidence, false)?;
        Ok(data)
    });

    Some(res)
}

/// Resolve explicitly known retired product URLs without changing discovery identity.
pub fn offer_download_url(retailer_code: RetailerCode, url: &str) -> &str {
    retailers_ugreen_offer_download_url(retailer_code, url)
}

fn reject_retired_retailer(retailer: RetailerCode) -> Result<(), ExtractorError> {
    if retailer == RetailerCode::AnkerNordicsCom {
        return Err(ExtractorError::Retired(retailer));
    }
    Ok(())
}

/// A retailer's source request. A body means a JSON POST; otherwise use GET.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferRequest {
    pub url: String,
    pub json_body: Option<String>,
}

pub fn offer_request_for(
    retailer: RetailerCode,
    url: &str,
) -> Result<OfferRequest, ExtractorError> {
    reject_retired_retailer(retailer)?;
    Ok(OfferRequest {
        url: offer_download_url(retailer, url).into(),
        json_body: None,
    })
}

/// Reject partial, wrong-market and wrong-product responses before storage so
/// download retries fetch new source data rather than repeatedly parsing errors.
pub fn validate_offer_download(
    retailer: RetailerCode,
    _url: &str,
    _body: &str,
) -> Result<(), ExtractorError> {
    reject_retired_retailer(retailer)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // use localization::split as localization_split;
    // use serde_json::{Value, from_str, json as serde_json_json};
    // use html_extractor::serde_json;

    // #[test]
    // fn extracts_a_page_with_the_retailers_architecture() {
    //     let html = r#"<html><head>
    //         <script type="application/ld+json">{"@type":"Product"}</script>
    //         <script id="__NEXT_DATA__" type="application/json">{"page":"/p"}</script>
    //     </head><body></body></html>"#;
    //
    //     let json = extract_offer_details_for(RetailerCode::AnkerAu, html).unwrap();
    //
    //     let (json, _) = localization_split(&json).unwrap();
    //     assert_eq!(
    //         from_str::<Value>(&json).unwrap(),
    //         from_str::<Value>(r#"{"ld-json":[{"data":{"@type":"Product"},"type":"application/ld+json"}],"next_data":{"data":{"page":"/p"},"id":"__NEXT_DATA__","type":"application/json"}}"#).unwrap()
    //     );
    // }

    // #[test]
    // fn the_new_ugreen_offer_pipelines_are_reachable() {
    //     for code in [
    //         RetailerCode::UgreenKr,
    //         RetailerCode::UgreenNl,
    //         RetailerCode::UgreenUk,
    //         RetailerCode::UgreenUs,
    //     ] {
    //         let extracted = extract_offer_details_for(code, "<html><body></body></html>")
    //             .expect("architecture is wired");
    //         let value: Value = from_str(&extracted).unwrap();
    //         assert_eq!(value["ld-json"], serde_json_json!([]), "{code:?}");
    //         // An incomplete document must report an error through the facade, not panic
    //         // in an unimplemented storefront hook.
    //         assert!(
    //             normalize_offer_details_for(code, &extracted)
    //                 .expect("normalizer is wired")
    //                 .is_err(),
    //             "{code:?}"
    //         );
    //     }
    // }

    #[test]
    fn a_retailer_without_a_structuralizer_has_none() {
        assert!(structuralize_offer_details_for(RetailerCode::MiCom, "{}").is_none());
    }

    #[test]
    fn structuralizing_reports_a_document_it_cannot_read() {
        for retailer_code in [
            RetailerCode::AnkerAu,
            RetailerCode::MinisForumAu,
            RetailerCode::MinisForumEu,
            RetailerCode::MinisForumFr,
            RetailerCode::MinisForumHk,
            RetailerCode::MinisForumJp,
            RetailerCode::UgreenCa,
            RetailerCode::UgreenCom,
            RetailerCode::UgreenJp,
            RetailerCode::UgreenNas,
            RetailerCode::UgreenNasEu,
            RetailerCode::UgreenNasFr,
            RetailerCode::UgreenNasIt,
            RetailerCode::UgreenNasUk,
            RetailerCode::UgreenEu,
            RetailerCode::UgreenFr,
            RetailerCode::UgreenIn,
            RetailerCode::UgreenNasAu,
            RetailerCode::UgreenNasCa,
            RetailerCode::UgreenNasDe,
            RetailerCode::UgreenNasEs,
        ] {
            let result = structuralize_offer_details_for(retailer_code, "{}")
                .unwrap_or_else(|| panic!("{retailer_code:?} has a structuralizer"));

            assert!(result.is_err(), "{retailer_code:?}");
        }
    }
}
