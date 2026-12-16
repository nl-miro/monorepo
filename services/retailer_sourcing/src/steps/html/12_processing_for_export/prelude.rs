pub(crate) use super::conversion::{ConversionError, shopify_imports};
use handler::Handler;
use reacts_to::on as reacts_to_on;
use store::PgStore as StorePgStore;

use super::{handler, reacts_to, store};
use crate::platform::{Platform, bus::Bus};

pub use super::{
    command::ProcessOfferForExport,
    entity::OfferExport,
    event::OfferExportWasPrepared,
    store::{PgStore, StoreError},
};

pub fn register(bus: &mut Bus, platform: &Platform) {
    let store = StorePgStore::new(platform.db.clone(), platform.object_storage.clone());
    bus.handle(Handler::new(store));
    bus.on(reacts_to_on);
}

/// Builds exports for other contexts' tests.
#[cfg(test)]
pub(crate) mod testing {
    pub(crate) use super::super::conversion::tests::{ANKER, source};
    pub use super::super::entity::{ExclusionReason, ExportEntry, ExportExclusion, ExportSource};
    use super::super::handler::Store;
    pub(crate) use super::super::test_facts::{
        assert_payloads as assert_fact_payloads, document as fact_document,
    };
    use super::{OfferExport, OfferExportWasPrepared, PgStore};
    use crate::platform::db::DbPool;
    use crate::platform::object_storage::{ObjectStorage, STRUCTURALIZED_OFFERS_BUCKET};
    pub(crate) use crate::steps::prelude::OfferImport;

    /// A source whose structuralized `document` is in object storage.
    pub fn stored_source(objects: &ObjectStorage, document: &str) -> ExportSource {
        let mut source = source();
        source.storage = objects
            .create_offer(
                STRUCTURALIZED_OFFERS_BUCKET,
                document,
                source.storage.acquired_at,
            )
            .unwrap();

        source
    }

    /// Prepares and completes the export of `source`.
    pub fn completed(db: &DbPool, objects: ObjectStorage, source: ExportSource) -> OfferExport {
        let store = PgStore::new(db.clone(), objects);
        let output = store.complete(store.prepare(source).unwrap()).unwrap();

        output
    }

    /// Prepares the export of `source` without completing it.
    pub fn pending(db: &DbPool, objects: ObjectStorage, source: ExportSource) -> OfferExport {
        PgStore::new(db.clone(), objects)
            .prepare(source)
            .unwrap()
            .snapshot
    }

    pub fn event(export: &OfferExport) -> OfferExportWasPrepared {
        let offer_export_was_prepared = OfferExportWasPrepared {
            export_id: export.id,
            source: export.source.clone(),
        };

        offer_export_was_prepared
    }
}
