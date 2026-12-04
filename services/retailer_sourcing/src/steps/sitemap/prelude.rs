//! Everything other modules may use from sitemap discovery: its registration,
//! its routes, and the events other contexts may react to.

use _02_retrieve_sitemap::prelude::register as retrieve_sitemap_register;
use _02_retrieve_sitemap::prelude::routes as retrieve_sitemap_routes;
use _04_process_sitemap::prelude::register as process_sitemap_register;
use _06_consolidate_sitemap::prelude::register as consolidate_sitemap_register;

use utoipa_axum::router::OpenApiRouter;

use super::{_02_retrieve_sitemap, _04_process_sitemap, _06_consolidate_sitemap};
use crate::platform::Platform;
use crate::platform::bus::Bus;
use crate::platform::state::AppState;

pub use super::_02_retrieve_sitemap::prelude::{RetrieveSitemap, SitemapRetrieved};
pub use super::_04_process_sitemap::prelude::{ProcessSitemap, SitemapProcessed};
pub use super::_06_consolidate_sitemap::prelude::{ConsolidateSitemap, SitemapConsolidated};

/// Registers every sitemap discovery slice.
pub fn register(bus: &mut Bus, platform: &Platform) {
    retrieve_sitemap_register(bus, platform);
    process_sitemap_register(bus, platform);
    consolidate_sitemap_register(bus, platform);
}

/// Sitemap discovery's HTTP routes, to nest under `/api`.
pub fn routes() -> OpenApiRouter<AppState> {
    retrieve_sitemap_routes()
}
