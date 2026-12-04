//! Accepts a storefront's initial-fill request and publishes it as an event.

use crate::platform::bus::{Bus, Command, Event, Handle};
use retailer_data_extractor::load_retailer_config;
use retailer_sauce::retailers::config::offer_details::SourcingStrategy;
use serde::{Deserialize, Serialize};
use shared::retailer::RetailerCode;
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct RequestInitialFill {
    pub(crate) saga_id: Uuid,
    #[serde(rename = "retailer_code")]
    pub(crate) rc: RetailerCode,
}

impl Command for RequestInitialFill {
    const NAME: &'static str = "RequestInitialFill";
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct InitialFillRequested {
    saga_id: Uuid,
    #[serde(rename = "retailer_code")]
    rc: RetailerCode,
    strategy: SourcingStrategy,
}

impl InitialFillRequested {
    pub fn saga_id(&self) -> Uuid {
        self.saga_id
    }

    pub fn rc(&self) -> RetailerCode {
        self.rc
    }

    pub fn strategy(&self) -> SourcingStrategy {
        self.strategy.clone()
    }
}

impl Event for InitialFillRequested {
    const NAME: &'static str = "InitialFillRequested";
}

struct Handler;

impl Handle for Handler {
    type Command = RequestInitialFill;
    type Event = InitialFillRequested;
    type Error = std::convert::Infallible;

    fn handle(
        &self,
        command: RequestInitialFill,
    ) -> Result<Vec<InitialFillRequested>, std::convert::Infallible> {
        let cfg = load_retailer_config(command.rc).unwrap();

        let strategy = cfg.strategy().clone();

        let cmd = InitialFillRequested {
            saga_id: command.saga_id,
            rc: command.rc,
            strategy,
        };

        let items = vec![cmd];

        Ok(items)
    }
}

pub(crate) fn register(bus: &mut Bus) {
    bus.handle(Handler);
}
