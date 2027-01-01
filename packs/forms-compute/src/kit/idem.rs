//! The ids of one attempt, each made from the one before: the offer, the effect, the create, the call. No id is made
//! from a value that holds it.

use crate::rent::ComputeOffer;
use crate::{AttemptKey, encode};
use core_pack_api::Pin;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;

const PIN: Purpose = Purpose::new("compute.provider_pin.v1");
const OFFER: Purpose = Purpose::new("compute.offer.v1");
const RENT: Purpose = Purpose::new("compute.rent.v1");
const UP: Purpose = Purpose::new("compute.up.v1");
const CALL: Purpose = Purpose::new("compute.call.v1");

/// What stands for a provider's exact declaration in an offer and in an account's row.
pub fn provider_pin(pin: &Pin) -> Id {
    Id::of(PIN, &[&encode(pin)])
}

/// The name of one exact offer: any other field is another name.
pub fn offer_digest(offer: &ComputeOffer) -> Id {
    Id::of(OFFER, &[&encode(offer)])
}

/// The effect one round of one attempt is paid under.
pub fn effect_id(key: &AttemptKey, round: u32, offer_digest: &Id) -> Id {
    Id::of(
        RENT,
        &[
            &encode(key),
            &round.to_be_bytes(),
            &offer_digest.to_stored(),
        ],
    )
}

/// The key a provider makes at most one box for.
pub fn create_key(effect: &Id) -> Id {
    Id::of(UP, &[&effect.to_stored()])
}

/// The id of the call that spends: the same act is the same call, however often it is sent.
pub fn call_id(verb: &Name, effect: &Id, canonical_input: &[u8]) -> Id {
    Id::of(
        CALL,
        &[
            verb.as_str().as_bytes(),
            &effect.to_stored(),
            canonical_input,
        ],
    )
}
