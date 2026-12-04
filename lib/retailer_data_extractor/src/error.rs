//! Failures of the retailer data extraction facade.

use html_extractor::ParserError;
use retailer_sauce::error::ErrorKind;
use retailer_sauce::retailers::config::offer_details::OfferDetailsError;
use retailer_sauce::shopify::extracted::ExtractionError;
use retailer_sauce::shopify::structuralized::ShopifyStructuralizeError;
use shared::retailer::RetailerCode;
use std::fmt;

/// Extracting, normalizing, or structuralizing retailer data failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ExtractorError {
    #[error("no architecture for retailer {0:?}")]
    NoArchitecture(RetailerCode),
    #[error("retailer {} no longer supports offer processing", .0.as_str())]
    Retired(RetailerCode),
    #[error("offer page could not be extracted")]
    Html(#[from] ParserError),
    #[error("{document} is not valid JSON")]
    Decode {
        document: Document,
        #[source]
        source: serde_json::Error,
    },
    #[error("{document} could not be serialized")]
    Encode {
        document: Document,
        #[source]
        source: serde_json::Error,
    },
    #[error(transparent)]
    OfferDetails(#[from] OfferDetailsError),
    #[error("no v2 extractor for {0:?}")]
    NoV2Extractor(RetailerCode),
    #[error("not support graphql for {0:?}")]
    GraphQlUnsupported(RetailerCode),
    #[error("no v2 structuralizer for {0:?}")]
    NoV2Structuralizer(RetailerCode),
    #[error(transparent)]
    Extraction(#[from] ExtractionError),
    #[error(transparent)]
    Structuralize(#[from] ShopifyStructuralizeError),
}

impl ExtractorError {
    pub(crate) fn decode(document: Document) -> impl FnOnce(serde_json::Error) -> Self {
        move |source| Self::Decode { document, source }
    }

    pub(crate) fn encode(document: Document) -> impl FnOnce(serde_json::Error) -> Self {
        move |source| Self::Encode { document, source }
    }

    pub fn kind(&self) -> ErrorKind {
        match self {
            Self::NoArchitecture(_)
            | Self::Retired(_)
            | Self::NoV2Extractor(_)
            | Self::GraphQlUnsupported(_)
            | Self::NoV2Structuralizer(_) => ErrorKind::Unsupported,
            Self::Html(ParserError::InvalidJson(_) | ParserError::MultipleMatches(_)) => {
                ErrorKind::InvalidSource
            }
            Self::Html(_) => ErrorKind::Configuration,
            Self::Decode {
                document: Document::StageOutput,
                ..
            }
            | Self::Encode { .. } => ErrorKind::Internal,
            Self::Decode { .. } => ErrorKind::InvalidSource,
            Self::OfferDetails(error) => error.kind(),
            Self::Extraction(error) => error.kind(),
            Self::Structuralize(error) => error.kind(),
        }
    }
}

/// A JSON document the facade reads or writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Document {
    /// The document handed to a retailer stage, with its localization envelope.
    StageInput,
    /// The document a retailer stage produced.
    StageOutput,
    /// Localization evidence collected from the offer page.
    LocalizationEvidence,
    /// A persisted raw initial-fill artifact.
    RawArtifact,
    /// The extracted offer details document.
    Extracted,
}

impl fmt::Display for Document {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::StageInput => "stage input",
            Self::StageOutput => "stage output",
            Self::LocalizationEvidence => "localization evidence",
            Self::RawArtifact => "raw artifact",
            Self::Extracted => "extracted document",
        })
    }
}
