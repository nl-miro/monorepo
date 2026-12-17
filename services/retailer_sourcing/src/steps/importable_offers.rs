//! Import payloads paired with their source variant IDs.

use retailer_sauce::contracts::services::offers::import_offers::OfferImport;

/// Pairs each numeric Shopify variant ID with its import payload so the listener
/// can preserve stable outbox message IDs without parsing external identifiers
/// or changing the serialized payload. A tuple suffices for these two values;
/// a separate entry struct would add no behavior. Destructure with named bindings.
pub struct ImportableOffers {
    offers: Vec<(u64, OfferImport)>,
}

impl ImportableOffers {
    pub fn new(offers: Vec<(u64, OfferImport)>) -> Self {
        Self { offers }
    }

    pub fn offers(&self) -> impl Iterator<Item = (u64, &OfferImport)> {
        self.offers.iter().map(|(id, offer)| (*id, offer))
    }

    pub fn len(&self) -> usize {
        self.offers.len()
    }
}
