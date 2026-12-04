use retailer_sauce::prelude::Availability;
use retailer_sauce::prelude::ContentValidationError;
use retailer_sauce::prelude::IdentifierError;
use retailer_sauce::prelude::ItemCondition;
use retailer_sauce::prelude::Localization;
use retailer_sauce::prelude::LocalizationError;
use retailer_sauce::prelude::OfferContent;
use retailer_sauce::prelude::OfferContentError;
use retailer_sauce::prelude::ProductIdentifiers;
use retailer_sauce::prelude::SourceStatusError;
use retailer_sauce::prelude::StructuralizedContent;
use retailer_sauce::prelude::offer_content::guard as retailer_sauce_offer_content_guard;
use retailer_sauce::prelude::offer_content::selected as retailer_sauce_offer_content_selected;
use retailer_sauce::prelude::offer_content::sort;
use shared::images::filter;

use chrono::{DateTime, Utc};
use kernel::ApplicationEvent;
use money::Money;
use shared::retailer::RetailerCode;
use testimony::prelude::HasAggregateId;

use super::retailer_offer_id::RetailerOfferId;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum RetailerOfferEvent {
    OfferCreated(Box<OfferCreatedEvent>),
    OfferPricingChanged(OfferPricingChangedEvent),
    OfferAvailabilityChanged(OfferAvailabilityChangedEvent),
    OfferItemConditionChanged(OfferItemConditionChangedEvent),
    OfferContentChanged(OfferContentChangedEvent),
    OfferContentsChanged(OfferContentsChangedEvent),
    OfferIdentifiersChanged(OfferIdentifiersChangedEvent),
    OfferLocalizationChanged(OfferLocalizationChangedEvent),
    OfferImageAdded(OfferImageAddedEvent),
    OfferTitleChanged(OfferTitleChangedEvent),
    OfferPriceChanged(OfferPriceChangedEvent),
    OfferAcquiredAtUpdated(OfferAcquiredAtUpdatedEvent),
}

impl ApplicationEvent for RetailerOfferEvent {
    fn event_type(&self) -> &'static str {
        match self {
            Self::OfferPricingChanged(event) => event.event_type(),
            Self::OfferAvailabilityChanged(event) => event.event_type(),
            Self::OfferItemConditionChanged(event) => event.event_type(),
            Self::OfferContentChanged(event) => event.event_type(),
            Self::OfferContentsChanged(event) => event.event_type(),
            Self::OfferCreated(event) => event.event_type(),
            Self::OfferIdentifiersChanged(event) => event.event_type(),
            Self::OfferLocalizationChanged(event) => event.event_type(),
            Self::OfferImageAdded(event) => event.event_type(),
            Self::OfferTitleChanged(event) => event.event_type(),
            Self::OfferPriceChanged(event) => event.event_type(),
            Self::OfferAcquiredAtUpdated(event) => event.event_type(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(from = "CurrentOfferCreatedEvent")]
pub struct OfferCreatedEvent {
    #[serde(flatten)]
    pub facts: OfferFacts,
    #[serde(flatten)]
    pub identifiers: ProductIdentifiers,
    #[serde(default)]
    pub localization: Localization,
    #[serde(default)]
    pub acquired_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub images: Vec<String>,
    pub id: RetailerOfferId,
    pub retailer_code: RetailerCode,
    pub title: String,
    pub price: Money,
    pub url: String,
    pub created_at: DateTime<Utc>,
}

/// Deserialized creations keep their content in canonical order.
#[derive(serde::Deserialize)]
struct CurrentOfferCreatedEvent {
    #[serde(flatten)]
    pub facts: OfferFacts,
    #[serde(flatten)]
    pub identifiers: ProductIdentifiers,
    #[serde(default)]
    pub localization: Localization,
    #[serde(default)]
    pub acquired_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub images: Vec<String>,
    pub id: RetailerOfferId,
    pub retailer_code: RetailerCode,
    pub title: String,
    pub price: Money,
    pub url: String,
    pub created_at: DateTime<Utc>,
}

impl From<CurrentOfferCreatedEvent> for OfferCreatedEvent {
    fn from(mut value: CurrentOfferCreatedEvent) -> Self {
        sort(&mut value.facts.content);
        Self {
            facts: value.facts,
            identifiers: value.identifiers,
            localization: value.localization,
            acquired_at: value.acquired_at,
            images: value.images,
            id: value.id,
            retailer_code: value.retailer_code,
            title: value.title,
            price: value.price,
            url: value.url,
            created_at: value.created_at,
        }
    }
}
impl OfferCreatedEvent {
    pub fn guard(&self) -> Result<(), OfferValidationError> {
        self.facts.guard()?;
        self.localization.guard()?;
        self.identifiers.guard()?;
        retailer_sauce_offer_content_guard(&self.facts.content, &self.localization.language)?;
        let selected = retailer_sauce_offer_content_selected(
            &self.facts.content,
            &self.localization.language,
        )?;
        if selected.title != self.title {
            let error = OfferValidationError::SelectedTitleMismatch;
            return Err(error);
        }
        guard_images(&self.images)
    }
}

/// Why an offer's facts, observation or event failed validation.
///
/// Errors from `retailer_sauce` guards are kept as their own typed variants.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum OfferValidationError {
    #[error("title must match selected content")]
    SelectedTitleMismatch,
    #[error("creation images must be valid, unique URLs within position capacity")]
    InvalidImages,
    #[error("was_price must use the current currency and be greater than price")]
    InvalidWasPrice,
    #[error(transparent)]
    Localization(#[from] LocalizationError),
    #[error(transparent)]
    Identifiers(#[from] IdentifierError),
    #[error(transparent)]
    SourceContent(#[from] ContentValidationError),
    #[error(transparent)]
    SourceStatus(#[from] SourceStatusError),
    #[error(transparent)]
    OfferContent(#[from] OfferContentError),
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct OfferTitleChangedEvent {
    pub id: RetailerOfferId,
    pub title: String,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct OfferPriceChangedEvent {
    pub id: RetailerOfferId,
    pub price: Money,
}

impl HasAggregateId for RetailerOfferEvent {
    fn aggregate_id(&self) -> String {
        match self {
            Self::OfferPricingChanged(event) => event.id.to_string(),
            Self::OfferAvailabilityChanged(event) => event.id.to_string(),
            Self::OfferItemConditionChanged(event) => event.id.to_string(),
            Self::OfferContentChanged(event) => event.id.to_string(),
            Self::OfferContentsChanged(event) => event.id.to_string(),
            Self::OfferCreated(event) => event.id.to_string(),
            Self::OfferIdentifiersChanged(event) => event.id.to_string(),
            Self::OfferLocalizationChanged(event) => event.id.to_string(),
            Self::OfferImageAdded(event) => event.id.to_string(),
            Self::OfferTitleChanged(event) => event.id.to_string(),
            Self::OfferPriceChanged(event) => event.id.to_string(),
            Self::OfferAcquiredAtUpdated(event) => event.id.to_string(),
        }
    }
}

pub const OFFER_CREATED_EVENT: &str = "OfferCreated";
pub const OFFER_TITLE_CHANGED_EVENT: &str = "OfferTitleChanged";
pub const OFFER_PRICE_CHANGED_EVENT: &str = "OfferPriceChangedEvent";

impl ApplicationEvent for OfferCreatedEvent {
    fn event_type(&self) -> &'static str {
        OFFER_CREATED_EVENT
    }
}
impl ApplicationEvent for OfferTitleChangedEvent {
    fn event_type(&self) -> &'static str {
        OFFER_TITLE_CHANGED_EVENT
    }
}
impl ApplicationEvent for OfferPriceChangedEvent {
    fn event_type(&self) -> &'static str {
        OFFER_PRICE_CHANGED_EVENT
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OfferImageAddedEvent {
    pub id: RetailerOfferId,
    pub image_url: String,
    pub position: u32,
}
pub const OFFER_IMAGE_ADDED_EVENT: &str = "OfferImageAdded";
impl ApplicationEvent for OfferImageAddedEvent {
    fn event_type(&self) -> &'static str {
        OFFER_IMAGE_ADDED_EVENT
    }
}

/// Events contain validated, ordered unique images; filtering happens at import.
pub(crate) fn guard_images(images: &[String]) -> Result<(), OfferValidationError> {
    if images.len() as u64 > u64::from(u32::MAX) + 1 {
        let error = OfferValidationError::InvalidImages;
        return Err(error);
    }
    let (filtered, skipped) = filter(images.to_vec());
    if skipped != 0 || filtered != images {
        let error = OfferValidationError::InvalidImages;
        return Err(error);
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OfferAcquiredAtUpdatedEvent {
    pub id: RetailerOfferId,
    pub acquired_at: DateTime<Utc>,
}
pub const OFFER_ACQUIRED_AT_UPDATED_EVENT: &str = "OfferAcquiredAtUpdated";
impl ApplicationEvent for OfferAcquiredAtUpdatedEvent {
    fn event_type(&self) -> &'static str {
        OFFER_ACQUIRED_AT_UPDATED_EVENT
    }
}

/// Preserve the exact Testimony envelope revision without changing the payload.
#[derive(serde::Serialize)]
#[serde(transparent)]
pub struct SequencedOfferEvent {
    pub event: RetailerOfferEvent,
    #[serde(skip)]
    pub sequence: u64,
}
impl ApplicationEvent for SequencedOfferEvent {
    fn event_type(&self) -> &'static str {
        self.event.event_type()
    }
    fn sequence(&self) -> Option<u64> {
        Some(self.sequence)
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OfferLocalizationChangedEvent {
    pub id: RetailerOfferId,
    pub localization: Localization,
}
pub const OFFER_LOCALIZATION_CHANGED_EVENT: &str = "OfferLocalizationChanged";
impl ApplicationEvent for OfferLocalizationChangedEvent {
    fn event_type(&self) -> &'static str {
        OFFER_LOCALIZATION_CHANGED_EVENT
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OfferIdentifiersChangedEvent {
    pub id: RetailerOfferId,
    #[serde(
        flatten,
        deserialize_with = "retailer_sauce::prelude::complete_identifiers"
    )]
    pub identifiers: ProductIdentifiers,
}
pub const OFFER_IDENTIFIERS_CHANGED_EVENT: &str = "OfferIdentifiersChanged";
impl ApplicationEvent for OfferIdentifiersChangedEvent {
    fn event_type(&self) -> &'static str {
        OFFER_IDENTIFIERS_CHANGED_EVENT
    }
}

#[cfg(test)]
mod tests {
    use money::Currency;
    use retailer_sauce::prelude::Sku;
    use retailer_sauce::prelude::offer_content::singleton;
    use serde::de::Error as SerdeDeError;
    use serde_json::Error as SerdeJsonError;
    use serde_json::from_value;
    use serde_json::json;
    use serde_json::to_value;

    use super::*;

    #[test]
    fn identifiers_do_not_capture_other_untagged_events_or_accept_partial_sets() {
        let id = "00000000-0000-0000-0000-000000000001";
        for (fields, kind) in [
            (json!({"title":"changed"}), OFFER_TITLE_CHANGED_EVENT),
            (
                json!({"localization":{"target_market":null,"language":null}}),
                OFFER_LOCALIZATION_CHANGED_EVENT,
            ),
            (
                json!({"acquired_at":"2026-10-26T12:00:00Z"}),
                OFFER_ACQUIRED_AT_UPDATED_EVENT,
            ),
            (
                json!({"gtin":null,"sku":null,"external_identifiers":{}}),
                OFFER_IDENTIFIERS_CHANGED_EVENT,
            ),
        ] {
            let mut payload = fields;
            payload["id"] = json!(id);
            let event: RetailerOfferEvent = from_value(payload).unwrap();
            assert_eq!(event.event_type(), kind);
        }
        assert!(
            from_value::<OfferIdentifiersChangedEvent>(json!({"id":id,"sku":"partial"})).is_err()
        );
    }

    fn created() -> OfferCreatedEvent {
        let facts = OfferFacts {
            content: singleton("Charger".into(), None, None),
            ..Default::default()
        };
        OfferCreatedEvent {
            facts,
            identifiers: Default::default(),
            localization: Default::default(),
            acquired_at: None,
            images: vec!["https://example.com/charger.png".into()],
            id: RetailerOfferId::new("offer-1"),
            retailer_code: RetailerCode::AnkerCom,
            title: "Charger".into(),
            price: Money::new(1999, Currency::USD),
            url: "https://example.com/charger".into(),
            created_at: DateTime::UNIX_EPOCH,
        }
    }

    #[test]
    fn valid_creation_passes_and_serializes_unchanged() {
        let event = created();
        assert_eq!(event.guard(), Ok(()));

        let payload = to_value(&event).unwrap();
        assert_eq!(payload["title"], json!("Charger"));
        assert_eq!(from_value::<OfferCreatedEvent>(payload).unwrap(), event);
    }

    #[test]
    fn creation_propagates_typed_localization_and_identifier_errors() {
        let mut event = created();
        event.localization.language = Some("en_US".into());
        assert_eq!(
            event.guard(),
            Err(OfferValidationError::Localization(
                LocalizationError::InvalidLanguageTag
            ))
        );

        let mut event = created();
        event.identifiers.sku = Some(Sku {
            value: "a\0b".into(),
        });
        let error = event.guard().unwrap_err();
        assert_eq!(
            error,
            OfferValidationError::Identifiers(IdentifierError::ContainsNul)
        );
        assert_eq!(error.to_string(), "identifiers must not contain NUL");
    }

    #[test]
    fn creation_rejects_a_title_that_differs_from_selected_content() {
        let mut event = created();
        event.title = "Other".into();
        let error = event.guard().unwrap_err();
        assert_eq!(error, OfferValidationError::SelectedTitleMismatch);
        assert_eq!(error.to_string(), "title must match selected content");
    }

    #[test]
    fn images_and_was_price_keep_their_variants_and_messages() {
        let duplicated = vec![
            "https://example.com/a.png".to_owned(),
            "https://example.com/a.png".to_owned(),
        ];
        let error = guard_images(&duplicated).unwrap_err();
        assert_eq!(error, OfferValidationError::InvalidImages);
        assert_eq!(
            error.to_string(),
            "creation images must be valid, unique URLs within position capacity"
        );

        let price = Money::new(1999, Currency::USD);
        let lower = Money::new(999, Currency::USD);
        let other_currency = Money::new(2999, Currency::AUD);
        let higher = Money::new(2999, Currency::USD);
        for was_price in [&lower, &price, &other_currency] {
            assert_eq!(
                guard_was_price(&price, Some(was_price)),
                Err(OfferValidationError::InvalidWasPrice)
            );
        }
        assert_eq!(guard_was_price(&price, Some(&higher)), Ok(()));
        assert_eq!(guard_was_price(&price, None), Ok(()));

        let pricing = Pricing {
            price,
            was_price: Some(lower),
        };
        let error = pricing.guard().unwrap_err();
        let serde_error = SerdeJsonError::custom(&error);
        assert_eq!(
            serde_error.to_string(),
            "was_price must use the current currency and be greater than price"
        );
    }

    #[test]
    fn source_status_and_content_errors_stay_typed_with_their_messages() {
        let facts = OfferFacts {
            availability: Some(Availability::Other(" ".into())),
            ..Default::default()
        };
        let error = facts.guard().unwrap_err();
        assert_eq!(
            error,
            OfferValidationError::SourceStatus(SourceStatusError::BlankOrContainsNul)
        );
        assert_eq!(
            error.to_string(),
            "source status must be nonblank and contain no NUL"
        );

        let event = OfferContentsChangedEvent {
            id: RetailerOfferId::new("offer-1"),
            content: Vec::new(),
            language: None,
        };
        let error = event.guard().unwrap_err();
        assert_eq!(
            error,
            OfferValidationError::OfferContent(OfferContentError::Empty)
        );
        assert_eq!(
            error.to_string(),
            "offer content must contain at least one entry"
        );
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OfferFacts {
    #[serde(default, deserialize_with = "retailer_sauce::prelude::nullable_object")]
    pub was_price: Option<Money>,
    #[serde(default)]
    pub availability: Option<Availability>,
    #[serde(default)]
    pub item_condition: Option<ItemCondition>,
    pub content: Vec<OfferContent>,
}
impl OfferFacts {
    pub fn guard(&self) -> Result<(), OfferValidationError> {
        if let Some(value) = &self.availability {
            value.guard()?;
        }
        if let Some(value) = &self.item_condition {
            value.guard()?;
        }
        for content in &self.content {
            content.guard()?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Pricing {
    #[serde(deserialize_with = "retailer_sauce::prelude::observation::object")]
    pub price: Money,
    #[serde(deserialize_with = "retailer_sauce::prelude::nullable_object")]
    pub was_price: Option<Money>,
}
impl Pricing {
    pub fn guard(&self) -> Result<(), OfferValidationError> {
        guard_was_price(&self.price, self.was_price.as_ref())
    }
}

pub fn guard_was_price(
    price: &Money,
    was_price: Option<&Money>,
) -> Result<(), OfferValidationError> {
    if was_price
        .is_some_and(|was| was.currency() != price.currency() || was.amount() <= price.amount())
    {
        let error = OfferValidationError::InvalidWasPrice;
        return Err(error);
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OfferPricingChangedEvent {
    pub id: RetailerOfferId,
    #[serde(deserialize_with = "retailer_sauce::prelude::observation::object")]
    pub pricing: Pricing,
}
pub const OFFER_PRICING_CHANGED_EVENT: &str = "OfferPricingChanged";
impl ApplicationEvent for OfferPricingChangedEvent {
    fn event_type(&self) -> &'static str {
        OFFER_PRICING_CHANGED_EVENT
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OfferAvailabilityChangedEvent {
    pub id: RetailerOfferId,
    #[serde(deserialize_with = "retailer_sauce::prelude::required_nullable")]
    pub availability: Option<Availability>,
}
pub const OFFER_AVAILABILITY_CHANGED_EVENT: &str = "OfferAvailabilityChanged";
impl ApplicationEvent for OfferAvailabilityChangedEvent {
    fn event_type(&self) -> &'static str {
        OFFER_AVAILABILITY_CHANGED_EVENT
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OfferItemConditionChangedEvent {
    pub id: RetailerOfferId,
    #[serde(deserialize_with = "retailer_sauce::prelude::required_nullable")]
    pub item_condition: Option<ItemCondition>,
}
pub const OFFER_ITEM_CONDITION_CHANGED_EVENT: &str = "OfferItemConditionChanged";
impl ApplicationEvent for OfferItemConditionChangedEvent {
    fn event_type(&self) -> &'static str {
        OFFER_ITEM_CONDITION_CHANGED_EVENT
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OfferContentChangedEvent {
    pub id: RetailerOfferId,
    pub content: StructuralizedContent,
}
pub const OFFER_CONTENT_CHANGED_EVENT: &str = "OfferContentChanged";
impl ApplicationEvent for OfferContentChangedEvent {
    fn event_type(&self) -> &'static str {
        OFFER_CONTENT_CHANGED_EVENT
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OfferContentsChangedEvent {
    pub id: RetailerOfferId,
    pub content: Vec<OfferContent>,
    #[serde(deserialize_with = "retailer_sauce::prelude::required_nullable")]
    pub language: Option<String>,
}
pub const OFFER_CONTENTS_CHANGED_EVENT: &str = "OfferContentsChanged";
impl ApplicationEvent for OfferContentsChangedEvent {
    fn event_type(&self) -> &'static str {
        OFFER_CONTENTS_CHANGED_EVENT
    }
}
impl OfferContentsChangedEvent {
    pub fn guard(&self) -> Result<(), OfferValidationError> {
        retailer_sauce_offer_content_guard(&self.content, &self.language)?;
        Ok(())
    }
}
