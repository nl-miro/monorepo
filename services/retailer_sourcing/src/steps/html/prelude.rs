//! Shared commands, events, and export types for HTML offer steps.

pub use super::_06_extract_offer_page::prelude::{
    ExtractHtmlOfferDetails, HtmlOfferDetailsExtracted,
};
pub use super::_08_normalize_offer::prelude::{
    HtmlOfferDetailsNormalized, NormalizeHtmlOfferDetails,
};
pub use super::_10_structuralize_offer::prelude::{
    HtmlOfferDetailsStructuralized, StructuralizeHtmlOfferDetails,
};
pub use super::_12_processing_for_export::prelude::{
    OfferExportWasPrepared, ProcessOfferForExport,
};

#[cfg(test)]
pub(crate) use super::_12_processing_for_export::prelude::testing as export_testing;
pub(crate) use super::_12_processing_for_export::prelude::{ConversionError, shopify_imports};
pub use super::_12_processing_for_export::prelude::{
    OfferExport, PgStore as ExportStore, StoreError as ExportStoreError,
};
