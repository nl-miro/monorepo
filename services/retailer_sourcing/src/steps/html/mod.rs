//! HTML offer workflow: discover, download, extract, normalize, structuralize,
//! prepare exports, and record export messages.

#[path = "02_discover_offers/mod.rs"]
mod _02_discover_offers;
#[path = "04_download_offer_page/mod.rs"]
mod _04_download_offer_page;

#[path = "06_extract_offer_page/mod.rs"]
mod _06_extract_offer_page;
#[path = "08_normalize_offer/mod.rs"]
mod _08_normalize_offer;
#[path = "10_structuralize_offer/mod.rs"]
mod _10_structuralize_offer;
#[path = "12_processing_for_export/mod.rs"]
mod _12_processing_for_export;
#[path = "14_record_export_messages/mod.rs"]
mod _14_record_export_messages;

pub mod prelude;

use _06_extract_offer_page::prelude::register as extract_offer_page_register;
use _08_normalize_offer::prelude::register as normalize_offer_register;
use _10_structuralize_offer::prelude::register as structuralize_offer_register;
use _12_processing_for_export::prelude::register as processing_for_export_register;
use _14_record_export_messages::prelude::register as record_export_messages_register;

use crate::platform::Platform;
use crate::platform::bus::Bus;
use _02_discover_offers::prelude::register as register_discover_offers;
use _04_download_offer_page::prelude::register as register_download_offer_page;

use panic::catch_unwind;
use retailer_data_extractor::ExtractorError;
use retailer_data_extractor::extract_offer_details_for;
use retailer_data_extractor::normalize_offer_details_for;
use retailer_data_extractor::structuralize_offer_details_for;

use std::any::Any;
use std::panic::{self, AssertUnwindSafe};

use shared::retailer::RetailerCode;

pub(crate) use _02_discover_offers::prelude::{DiscoverOffers, OfferDiscovered};
pub(crate) use _04_download_offer_page::prelude::{DownloadOfferPage, OfferPageWasDownloaded};

pub(crate) fn register_html_steps(bus: &mut Bus, platform: &Platform) {
    register_discover_offers(bus, platform);
    register_download_offer_page(bus, platform);
    extract_offer_page_register(bus, platform);
    normalize_offer_register(bus, platform);
    structuralize_offer_register(bus, platform);
    processing_for_export_register(bus, platform);
    record_export_messages_register(bus, platform);
}

/// The retailer registry: how each retailer's offer data is extracted,
/// normalized and structuralized.
///
/// Every method returns an error rather than panicking: a retailer step that
/// is still a `todo!()` stub fails the command instead of the whole run.
#[derive(Debug, Clone, Copy, Default)]
struct Retailers;

/// A retailer step failed, or the retailer has no such step.
#[derive(Debug, thiserror::Error)]
pub(crate) enum RetailerStepError {
    #[error("no {stage} for retailer {retailer:?}")]
    Missing {
        retailer: RetailerCode,
        stage: &'static str,
    },
    #[error("panicked: {0}")]
    Panicked(String),
    #[error(transparent)]
    Extractor(#[from] ExtractorError),
}

impl Retailers {
    /// The page extracted into JSON text.
    fn extract(self, rc: RetailerCode, html: &str) -> Result<String, RetailerStepError> {
        catch_panic(|| Ok(extract_offer_details_for(rc, html)?))
    }

    /// The normalized document, or `None` when the retailer produces none for
    /// this page.
    fn normalize(self, rc: RetailerCode, json: &str) -> Result<Option<String>, RetailerStepError> {
        catch_panic(|| {
            let output = normalize_offer_details_for(rc, json)
                .ok_or(RetailerStepError::Missing {
                    retailer: rc,
                    stage: "normalizer",
                })?
                .map(|data| data.document_json)
                .map_err(RetailerStepError::from);

            output
        })
    }

    /// The structuralized document, or `None` when the retailer produces none
    /// for this offer.
    fn structuralize(
        self,
        rc: RetailerCode,
        json: &str,
    ) -> Result<Option<String>, RetailerStepError> {
        catch_panic(|| {
            let output = structuralize_offer_details_for(rc, json)
                .ok_or(RetailerStepError::Missing {
                    retailer: rc,
                    stage: "structuralizer",
                })?
                .map(|data| data.document_json)
                .map_err(RetailerStepError::from);

            output
        })
    }
}

/// Runs `step`, turning a panic into an error with the panic's message.
fn catch_panic<T>(
    step: impl FnOnce() -> Result<T, RetailerStepError>,
) -> Result<T, RetailerStepError> {
    let output = catch_unwind(AssertUnwindSafe(step)).unwrap_or_else(|payload| {
        let retailer_step_error = RetailerStepError::Panicked(panic_message(&*payload).to_owned());

        Err(retailer_step_error)
    });

    output
}

fn panic_message(payload: &(dyn Any + Send)) -> &str {
    let output = payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| {
            let output = payload.downcast_ref::<String>().map(String::as_str);

            output
        })
        .unwrap_or("non-string panic payload");

    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panicking_step_becomes_an_error() {
        let result: Result<(), RetailerStepError> = catch_panic(|| todo!());

        assert!(
            matches!(result, Err(RetailerStepError::Panicked(ref message)) if message == "not yet implemented")
        );
    }

    #[test]
    fn a_retailer_without_a_structuralizer_is_an_error() {
        let result = Retailers.structuralize(RetailerCode::MiCom, "{}");

        assert!(matches!(
            result,
            Err(RetailerStepError::Missing {
                retailer: RetailerCode::MiCom,
                stage: "structuralizer"
            })
        ));
    }
}
