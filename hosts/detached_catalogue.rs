//! The job CLI and native lead consume the same detached_facts snapshot.
//! The order of this tuple is the postcard wire format produced by the seat door.

use core_pack_api::base::{Id, hex};
use core_pack_api::rows::scope::Moment;
use pack_model_routing::forms::{Bind, OffersAsked, OffersShownOnRoutes};
use pack_model_routing::job_offer::{AccountTime, Catalogue, LiveFacts, OfferFacts, PlanRefusal};
use serde::de::DeserializeOwned;
use serde_json::Value;

pub(crate) type OfferWire = (
    String,
    String,
    Id,
    bool,
    Vec<String>,
    u64,
    u32,
    String,
    Option<String>,
    Option<(u64, u32, u32)>,
    u64,
);

fn offer(wire: OfferWire) -> (String, OfferFacts) {
    let (
        key,
        account,
        revision,
        gate_open,
        allowed_needs,
        quota_left,
        model_room,
        family,
        reviewer,
        time,
        cost_micro_usd,
    ) = wire;
    let subscription = time.map(|(seconds_left, in_use, concurrent_cap)| AccountTime {
        seconds_left,
        in_use,
        concurrent_cap,
    });
    let facts = OfferFacts {
        account,
        revision,
        gate_open,
        allowed_needs,
        quota_left,
        model_room,
        family,
        reviewer,
        subscription,
        cost_micro_usd,
    };
    (key, facts)
}

pub(crate) struct DoorCatalogue {
    pub(crate) facts: LiveFacts,
    shown: OffersShownOnRoutes,
}

impl DoorCatalogue {
    pub(crate) fn decode(snapshot: &Value) -> Option<Self> {
        fn id(field: &Value) -> Option<Id> {
            Id::from_stored(&hex::decode::<33>(field.as_str()?)?)
        }
        fn exact<T: DeserializeOwned>(field: &Value) -> Option<T> {
            let bytes = hex::decode_vec(field.as_str()?)?;
            let (value, []) = postcard::take_from_bytes(&bytes).ok()? else {
                return None;
            };
            Some(value)
        }

        let at = Moment(snapshot["at"].as_u64()?);
        let person = id(&snapshot["person"])?;
        let rule_revision = id(&snapshot["rule_revision"])?;
        let roles = exact(&snapshot["roles_raw"])?;
        let shown = exact(&snapshot["shown_raw"])?;
        let offers: Vec<OfferWire> = exact(&snapshot["offers_raw"])?;
        let facts = LiveFacts {
            at,
            person,
            roles,
            rule_revision,
            total_room: 16,
            reviewers: Default::default(),
            offers: offers.into_iter().map(offer).collect(),
        };
        Some(Self { facts, shown })
    }
}

impl Catalogue for DoorCatalogue {
    fn facts(&self) -> Result<LiveFacts, PlanRefusal> {
        Ok(self.facts.clone())
    }

    fn offers(&self, asked: &OffersAsked) -> Result<OffersShownOnRoutes, PlanRefusal> {
        match &asked.bind {
            Bind::Role(role) if *role == self.shown.offers.role => Ok(self.shown.clone()),
            _ => Err(PlanRefusal::NoAnswer),
        }
    }
}
