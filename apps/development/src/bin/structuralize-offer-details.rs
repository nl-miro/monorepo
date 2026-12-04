//! Structuralizes each page `normalize-offer-details` wrote to
//! `<data_dir>/<retailer>/offer_details/html-normalized/<page>.json`, into
//! `offer_details/html-structuralized/<page>.json`.
//!
//! Usage: `structuralize-offer-details <data_dir> [retailer ...]`, where each
//! retailer is a folder name such as `ankerau`. With none given, every retailer
//! folder with normalized pages is processed.

use offer_details::main_stages;

use development::offer_details::{self, Stage};
use retailer_data_extractor::{structuralize_offer_details_for, structuralize_v2_for};
use retailer_sauce::error::Chain;
use shared::retailer::RetailerCode;

fn main() {
    main_stages(&[
        &Stage {
            name: "structuralize-offer-details",
            directory: "offer_details",
            input: "html-normalized",
            input_extension: "json",
            output: "html-structuralized",
            process: structuralize,
        },
        &Stage {
            name: "structuralize-offer-details",
            directory: "offer_details",
            input: "graphql-extracted",
            input_extension: "json",
            output: "graphql-structuralized",
            process: structuralize_graphql,
        },
    ]);
}

/// `None` when the retailer has no structuralizer or the page no document.
fn structuralize(code: RetailerCode, json: &str) -> Result<Option<String>, String> {
    let Some(structuralized) = structuralize_offer_details_for(code, json) else {
        return Ok(None);
    };
    let structuralized = structuralized.map_err(|e| format!("structuralize: {}", Chain(&e)))?;
    Ok(structuralized.document_json)
}

fn structuralize_graphql(code: RetailerCode, json: &str) -> Result<Option<String>, String> {
    structuralize_v2_for(code, json)
        .map(Some)
        .map_err(|error| Chain(&error).to_string())
}
