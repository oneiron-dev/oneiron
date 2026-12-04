//! What the pack hears of another pack: the deliveries of `channels`. A delivery row names the address that spoke
//! (the id `identity.select` answered) and the state its platform's answer proves: evidence for one signal.
//!
//! The row's form is the publisher's (`channels`, its names: "Kinds others hear"), spelt here a second time: a
//! stored form is read whole or not at all, so every field stands, and only three are used.

use crate::forms::SignalSort;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The kind of `channels` this pack hears: a plain table read by the readers of its sources (its turn, its thread).
pub const DELIVERY: Name = Name::new("channels.delivery");

/// The one reason of a failed delivery that is no evidence about the address: the service holds nothing under the
/// send's key, so nothing was sent and nobody turned it away.
const REASON_NOT_THERE: &str = "not_there";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeliveryState {
    Sending,
    Delivered,
    Failed,
    Unknown,
    Cancelled,
    Held,
    Suppressed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Route {
    pub binding: Id,
    pub outside: String,
    pub from: String,
}

/// The body of a `channels.delivery` row, as `channels` publishes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delivery {
    pub turn: RowKey,
    pub thread: RowKey,
    /// The address that spoke: the id `identity.select` answered for the send.
    pub identity: Id,
    pub platform: Name,
    pub word: String,
    pub state: DeliveryState,
    pub service_id: Option<String>,
    pub reason: Option<String>,
    pub route: Route,
    pub made_at: Moment,
    pub changed_at: Moment,
    pub about: Option<RowKey>,
    pub created_a_message: bool,
}

impl Delivery {
    /// The signal a delivery in this state is evidence of. A delivery the platform took is a delivery; one it
    /// turned away is a bounce; a state that proves nothing yet (leaving, unknown, held) is no signal.
    // CHOICE[chid-heard-failed]: a platform's refusal counts as a bounce of the address that spoke (the old code
    // counted a mail service's bounce; `channels` publishes one failed state and a one-word reason).
    pub fn signal(&self) -> Option<SignalSort> {
        match self.state {
            DeliveryState::Delivered => Some(SignalSort::Delivery),
            DeliveryState::Failed if self.reason.as_deref() != Some(REASON_NOT_THERE) => Some(SignalSort::Bounce),
            _ => None,
        }
    }
}
