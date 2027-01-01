//! The managed codec of the port `gpu.rent`, version 1: a quote that is exact and all in, and a create that hands
//! exactly that quote back. A box for an order a lead authorised is asked for in no other way: the maximum covers
//! everything the box may bill until its disk is let go, so one reservation stands for all of it before any of it
//! can cost. Each frame starts with [`HEADER`], then the canonical postcard of its form; the state a provider
//! answers a create with is the port's ordinary one.

use crate::purposes;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
pub use forms_gpu::{Ask, Offer};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// The first bytes of every frame of this codec: the ordinary forms never start with them, and a provider that is
/// asked only so refuses the ordinary ones.
pub const HEADER: [u8; 7] = *b"all-in\x01";

/// The create: the box's key, and the offer exactly as it was given.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Up {
    pub key: Id,
    pub offer: Offer,
}

/// The frame of `value`.
pub fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    [&HEADER[..], &crate::body::encode(value)].concat()
}

/// The value of a frame; `None` for another codec, for bytes that are left over and for a form that is not canonical.
pub fn decode<T: Serialize + DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    let value: T = postcard::from_bytes(bytes.strip_prefix(&HEADER)?).ok()?;
    (encode(&value) == bytes).then_some(value)
}

/// The id of the paid create of one round, which the issuer reserves money under: made of the attempt, the round,
/// the operation and the account. It is not the attempt's key, and no two paid operations share one.
pub fn create_effect(order: Id, n: u16, round: u32, provider: &Name, account: Id) -> Id {
    let (n, round) = (n.to_be_bytes(), round.to_be_bytes());
    let parts = [
        order.as_bytes(),
        &n[..],
        &round[..],
        b"create",
        provider.as_str().as_bytes(),
        account.as_bytes(),
    ];
    Id::of(purposes::ATTEMPT_KEY, &parts)
}

/// The box of one round, by which its provider knows it: the same in every call about it, whoever asks.
pub fn box_of(order: Id, n: u16, round: u32) -> Id {
    Id::of(
        purposes::BOX,
        &[order.as_bytes(), &n.to_be_bytes(), &round.to_be_bytes()],
    )
}
