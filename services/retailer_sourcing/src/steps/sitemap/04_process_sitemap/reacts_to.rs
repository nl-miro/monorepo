use super::super::_02_retrieve_sitemap::prelude::SitemapRetrieved;
use super::command::ProcessSitemap;

impl From<SitemapRetrieved> for ProcessSitemap {
    fn from(event: SitemapRetrieved) -> Self {
        let process_sitemap = Self {
            retrieval_id: event.retrieval_id,
            rc: event.rc,
        };

        process_sitemap
    }
}
