//! Technical plumbing shared by every feature: the database, outbound HTTP and
//! the command and event bus. Nothing here knows about the domain.

pub mod auth;
pub mod bus;
pub mod bus_api;
pub mod db;
pub mod http;
pub mod logging;
pub mod octopus;
pub mod offers_publisher;
pub mod outbox;
pub mod state;
use db::DbError;
use db::DbPool;
use db::connect as db_connect;
use http::OfferClient;
use object_storage::ObjectStorage;
use octopus::{GraphqlHttp, OctopusHttp};

pub use retailer_sourcing::object_storage;
#[cfg(test)]
mod postgres_tests;
#[cfg(test)]
pub(crate) mod test_db;
#[cfg(test)]
#[path = "../../tests/support/mod.rs"]
pub(crate) mod test_objects;

/// The raw capabilities features are built from.
pub struct Platform {
    pub db: DbPool,
    pub graphql_http: GraphqlHttp,
    pub offer_details_http: OfferClient,
    pub sitemap_http: OfferClient,
    pub token_http: OctopusHttp,

    pub object_storage: ObjectStorage,
}

impl Platform {
    /// Connects to Postgres and applies pending migrations. Blocks, so call it
    /// off the async runtime.
    pub fn connect(
        database_url: &str,
        object_storage: ObjectStorage,
        graphql_http: GraphqlHttp,
        offer_details_http: OfferClient,
        sitemap_http: OfferClient,
        token_http: OctopusHttp,
    ) -> Result<Self, DbError> {
        let platform = Self {
            db: db_connect(database_url)?,
            graphql_http,
            offer_details_http,
            sitemap_http,
            token_http,

            object_storage,
        };

        Ok(platform)
    }
}
