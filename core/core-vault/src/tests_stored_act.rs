//! The act's row and the lead's rule 2 (card T23): the frame gained `actor`; a row written before it could name one
//! reads back, and an act that names no actor is stored byte for byte as it always was.

use crate::log;
use crate::*;
use core_rows::store::{Row, Stamp};

/// The frame and the act as their row held them before the frame could name an actor.
#[derive(Serialize)]
struct BodyBefore {
    vault: Option<VaultId>,
    kind: Name,
    #[serde(with = "core_rows::form::bytes")]
    payload: Vec<u8>,
    signer: PublicKey,
    seq: u64,
    parents: Vec<ActId>,
    at: Moment,
}
#[derive(Serialize)]
struct ActBefore {
    body: BodyBefore,
    signature: Signature,
}
