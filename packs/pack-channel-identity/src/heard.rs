//! What the pack hears of another pack: the deliveries of `channels`. A delivery row names the address that spoke
//! (the id `identity.select` answered) and the state its platform's answer proves: evidence for one signal.
//!
//! The kind's name and the row's form are the publisher's, from the crate `forms-channels`: a stored form is read
//! whole or not at all, and only three of its fields are used.

use crate::forms::SignalSort;
/// The kind of `channels` this pack hears: a plain table read by the readers of its sources (its turn, its thread).
pub use forms_channels::kinds::DELIVERY;
pub use forms_channels::{Delivery, DeliveryState, Route};

/// The one reason of a failed delivery that is no evidence about the address: the service holds nothing under the
/// send's key, so nothing was sent and nobody turned it away.
const REASON_NOT_THERE: &str = "not_there";

/// The signal a delivery in this state is evidence of. A delivery the platform took is a delivery; one it turned away
/// is a bounce; a state that proves nothing yet (leaving, unknown, held) is no signal.
// CHOICE[chid-heard-failed]: a platform's refusal counts as a bounce of the address that spoke (the old code counted a
// mail service's bounce; `channels` publishes one failed state and a one-word reason).
pub fn signal_of(delivery: &Delivery) -> Option<SignalSort> {
    match delivery.state {
        DeliveryState::Delivered => Some(SignalSort::Delivery),
        DeliveryState::Failed if delivery.reason.as_deref() != Some(REASON_NOT_THERE) => Some(SignalSort::Bounce),
        _ => None,
    }
}
