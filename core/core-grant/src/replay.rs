//! The replay window of one presented proof (GR11, GR28; brief 11, row "replay windows for slip
//! requests"). A request that carries a proof names a nonce; the Gate spends that nonce, bound to the
//! named proof, once, in the same batch as the effect the request admits. The row is expected absent,
//! so of two spends of one nonce at most one lands, after a restart too: the row is in the Store.
//! Freshness of one presented proof is not the standing of a Grant: a spent nonce ends nothing.
//!
//! A spent nonce stays on the machine that admitted the request: one machine spends, so a hand-off
//! never leaves two live spenders.
// PORTED FROM crates/oneiron/src/authority/slip_replay.rs and crates/oneiron/src/authority/slip_replay/spent_nonces.rs (a nonce bound to the named proof and request is spent once, with the effect; the old window's expiry is not brought).

use crate::rows;
use crate::words;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_rows::scope::Place;
use core_rows::store::{Batch, Expected, RowKey, View};
use serde::{Deserialize, Serialize};

pub const TABLE_NONCE: Name = Name::new("grant.nonce");
pub const KIND_NONCE: Name = Name::new("grant.nonce");

/// Why `grant.nonce` stays on one machine.
pub const NONCE_ROWS_STAY: &str = "a nonce is spent by the one machine that admits the request, in the batch of its effect; \
     a copy on another machine would make a second spender";

const PURPOSE_NONCE: Purpose = Purpose::new("grant.nonce");

/// The body of a row of [`TABLE_NONCE`]: the nonce of one presented proof, and the request and the
/// machine it was spent for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpentNonce {
    /// The id of the proof presented (a pass, a signed instrument).
    pub proof: Id,
    pub nonce: Id,
    /// The request the proof was presented with.
    pub request: Id,
    /// The machine that admitted it.
    pub machine: Id,
}

/// The row of one nonce of one proof.
pub fn nonce_key(proof: Id, nonce: Id) -> RowKey {
    RowKey::by_id(TABLE_NONCE, Id::of(PURPOSE_NONCE, &[&proof.to_stored(), &nonce.to_stored()]))
}

/// Spends the nonce of a presented proof, once. Refused when it was spent before
/// (`grant.nonce_spent`). The batch expects the row absent: the Gate joins it with the effect's batch,
/// so the spend and the effect land together or not at all.
pub fn spend_nonce(view: &dyn View, spent: &SpentNonce, place: Place) -> Result<Batch, Refusal> {
    let key = nonce_key(spent.proof, spent.nonce);
    if view.get(&key).is_some() {
        return Err(Refusal::new(words::NONCE_SPENT, "this nonce of the proof was spent before: the request is a replay"));
    }
    Ok(Batch::new().expect(key.clone(), Expected::Absent).put(rows::draft(key, KIND_NONCE, place, spent)))
}
