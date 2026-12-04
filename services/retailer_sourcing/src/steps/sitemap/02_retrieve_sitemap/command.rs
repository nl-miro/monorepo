use retailer_sauce::retailers::config::offer_details::SettingsVersion;
use serde::{Deserialize, Serialize};
use shared::retailer::RetailerCode;
use uuid::Uuid;

use crate::platform::bus::Command;

/// Fetches a retailer's sitemaps and stores them under `retrieval_id`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetrieveSitemap {
    retrieval_id: Uuid,
    #[serde(rename = "retailer_code")]
    rc: RetailerCode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    expected_version: Option<SettingsVersion>,
}

impl RetrieveSitemap {
    /// Starts a new retrieval for `rc`, with a fresh retrieval id.
    pub fn new(rc: RetailerCode) -> Self {
        Self::expecting(rc, None)
    }

    /// Starts a new retrieval whose sitemaps are expected to match `expected_version`.
    pub fn expecting(rc: RetailerCode, expected_version: Option<SettingsVersion>) -> Self {
        let retrieve_sitemap = Self {
            retrieval_id: Uuid::now_v7(),
            rc,
            expected_version,
        };

        retrieve_sitemap
    }

    pub fn retrieval_id(&self) -> Uuid {
        self.retrieval_id
    }

    pub fn rc(&self) -> RetailerCode {
        self.rc
    }

    pub fn expected_version(&self) -> Option<SettingsVersion> {
        self.expected_version
    }
}

impl Command for RetrieveSitemap {
    const NAME: &'static str = "RetrieveSitemap";
}
