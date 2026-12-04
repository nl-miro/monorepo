//! Extracts each offer page `dump-offer-details` wrote to
//! `<data_dir>/<retailer>/offer_details/html-sources/<page>.html` with its
//! retailer's architecture, into `offer_details/html-extracted/<page>.json`.
//!
//! Usage: `extract-offer-details <data_dir> [retailer ...]`, where each
//! retailer is a folder name such as `ankerau`. With none given, every retailer
//! folder with sources is processed.

use offer_details::main_stages;

use development::offer_details::{self, Stage};
use retailer_data_extractor::{extract_offer_details_for, extract_v2_for};
use retailer_sauce::error::Chain;
use shared::retailer::RetailerCode;

fn main() {
    main_stages(&[
        &Stage {
            name: "extract-offer-details",
            directory: "offer_details",
            input: "html-sources",
            input_extension: "html",
            output: "html-extracted",
            process: extract,
        },
        &Stage {
            name: "extract-offer-details",
            directory: "offer_details",
            input: "graphql-sources",
            input_extension: "json",
            output: "graphql-extracted",
            process: extract_graphql,
        },
    ]);
}

fn extract(code: RetailerCode, html: &str) -> Result<Option<String>, String> {
    extract_offer_details_for(code, html)
        .map(Some)
        .map_err(|e| format!("extract: {}", Chain(&e)))
}

fn extract_graphql(code: RetailerCode, json: &str) -> Result<Option<String>, String> {
    extract_v2_for(code, json)
        .map(Some)
        .map_err(|error| Chain(&error).to_string())
}
