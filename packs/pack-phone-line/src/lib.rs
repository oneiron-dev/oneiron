//! The phone line (`phone`): an agent has a number; someone outside rings it and the agent answers. This pack is what
//! such a call is in the vault: one row per call (`phone.call`) with its state, when the line answers, what a caller
//! may be told (the reach, read in ONE place: [`reach`]) and the review of every call. The wire to the telephone
//! network is the hosted service's bridge, not a pack; the live exchange is `voice`'s; a call out is a send of
//! `channels` (the brief, section 1).
//!
//! It fills two ports: `channels.platform` for the medium "call" (`describe`) and `identity.provider` for a number.
//! Names: every name the pack declares is a constant here.

pub mod body;
pub mod call;
pub mod declaration;
pub mod forms;
pub mod reach;

#[cfg(test)]
mod tests;

pub use body::{PhoneLine, body};
pub use declaration::{VERSION, declaration};

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::RowKey;

/// The pack's name.
pub const PACK: Name = Name::new("phone");

/// The verbs; each is also the power a caller's Grant names.
pub mod verbs {
    use super::Name;
    /// The bridge reports a call that rings, or ends: one row per call of a line. The entry of `port::ARRIVED`.
    pub const ARRIVE: Name = Name::new("phone.arrive");
    /// The line's agent answers a call that rings: `voice.session` starts with the caller as the run's audience.
    pub const ANSWER: Name = Name::new("phone.answer");
    /// A holder marks a call reviewed, or not reviewed again.
    pub const REVIEW: Name = Name::new("phone.review");
    /// The calls of a line, answered or not, and which are not reviewed.
    pub const READ: Name = Name::new("phone.read");
}

/// The entries that fill the two ports of other packs: one per operation filled (only the core calls them).
pub mod entries {
    use super::Name;
    pub const PLATFORM_DESCRIBE: Name = Name::new("phone.platform.describe");
    pub const PROVIDER_DESCRIBE: Name = Name::new("phone.provider.describe");
    pub const PROVIDER_PROVISION: Name = Name::new("phone.provider.provision");
    pub const PROVIDER_PROVE: Name = Name::new("phone.provider.prove");
    pub const PROVIDER_RELEASE: Name = Name::new("phone.provider.release");
    pub const PROVIDER_SIGNALS: Name = Name::new("phone.provider.signals");
}

/// The pack's own port: the line's bridge tells what happened to a call. It is answered inside the vault, by this
/// pack's own entry `phone.arrive` (the form of `identity`'s own signal entry): a provider's own act reaches it as a
/// fill, with no ask; no person's call reaches it.
pub mod port {
    use super::Name;
    pub const BRIDGE: Name = Name::new("phone.bridge");
    /// The bridge reports a call that rings, or ends (the form `phone.form.report`, answered `phone.form.call_changed`).
    pub const ARRIVED: Name = Name::new("phone.bridge.arrived");
}

/// The kind of row: one per call of a line, in a table of the pack's own.
pub mod kinds {
    use super::Name;
    pub const CALL: Name = Name::new("phone.call");
}

/// The Setting keys (the brief, section 2).
pub mod keys {
    use super::Name;
    /// Off: a call to the number is not answered (`missed`, `phone.line_off`). RISKY.
    pub const LINE_ON: Name = Name::new("phone.line.on");
    /// What a caller may be told: `caller_history` (default), `whole_vault`, or the name of a custom scope. RISKY.
    pub const REACH: Name = Name::new("phone.reach");
    /// Document references the Owner picked for a line's caller history. RISKY.
    pub const REACH_DOCUMENTS: Name = Name::new("phone.reach.documents");
    /// A recording is announced to the caller. NORMAL.
    pub const RECORDING: Name = Name::new("phone.recording");
}

/// The effect every write of the pack declares: the rows of its calls.
pub mod effects {
    use super::Name;
    pub const CALL_ROWS: Name = Name::new("phone.call_rows");
}

/// The words of the pack.
pub mod words {
    use super::Name;
    /// Why a call was missed: the line is off. Also the refusal of an answer on a line that is off.
    pub const LINE_OFF: Name = Name::new("phone.line_off");
    /// The arguments do not read as the form, or bytes follow it.
    pub const UNREADABLE: Name = Name::new("phone.unreadable");
    /// A report of a call already kept with other content (old `phone_line/mod.rs` `replay_in_txn`).
    pub const ARRIVAL_DIFFERS: Name = Name::new("phone.arrival_differs");
    /// No call stands under the key for this reader at this place.
    pub const NO_SUCH_CALL: Name = Name::new("phone.no_such_call");
    /// The number is no live line of this pack's (old `invalid()`: absent, mismatched or not a voice address).
    pub const NO_SUCH_LINE: Name = Name::new("phone.no_such_line");
    /// The call is not ringing: it was answered, missed or ended before.
    pub const NOT_RINGING: Name = Name::new("phone.not_ringing");
    /// The answer's start of the session was refused by `voice` (the text names its word).
    pub const SESSION_REFUSED: Name = Name::new("phone.session_refused");
    /// A number is rented, and the core cannot make the hold for the rent: nothing is asked of the bridge.
    pub const RENT_HAS_NO_HOLD: Name = Name::new("phone.rent_has_no_hold");
    /// An entry name the body does not have.
    pub const NO_SUCH_ENTRY: Name = Name::new("phone.no_such_entry");
    pub const ERRORS: &[Name] = &[LINE_OFF, UNREADABLE, ARRIVAL_DIFFERS, NO_SUCH_CALL, NO_SUCH_LINE, NOT_RINGING, SESSION_REFUSED, RENT_HAS_NO_HOLD, NO_SUCH_ENTRY];
    pub const RANG: Name = Name::new("phone.rang");
    pub const ANSWERED: Name = Name::new("phone.answered");
    pub const MISSED: Name = Name::new("phone.missed");
    pub const ENDED: Name = Name::new("phone.ended");
    pub const REVIEWED: Name = Name::new("phone.reviewed");
    /// A review met a call whose line no longer stands (its number was erased): the call's row is deleted.
    pub const DROPPED: Name = Name::new("phone.dropped");
    pub const RECEIPTS: &[Name] = &[RANG, ANSWERED, MISSED, ENDED, REVIEWED, DROPPED];
}

/// Purposes of the ids this pack makes.
pub mod purposes {
    use super::Purpose;
    /// The key of a call: the line that was rung and the bridge's id of the call (old `arrival_key`).
    pub const CALL_KEY: Purpose = Purpose::new("phone.call_key");
    /// The digest a report of a call is compared by on a replay (old `input_digest`).
    pub const REPORT_DIGEST: Purpose = Purpose::new("phone.report_digest");
    /// The id the caller is named by as the run's audience until the core makes the caller a contact (G87).
    pub const CALLER: Purpose = Purpose::new("phone.caller");
    pub const ALL: &[Purpose] = &[CALL_KEY, REPORT_DIGEST, CALLER];
}

/// The id of one call: the line rung and the bridge's own id of the call, its length first (old `arrival_key`:
/// `identity_ref`, then the length of `call_id`, then its bytes). Made from who named the call and by what.
pub fn call_id(line: Id, bridge_call: &str) -> Id {
    Id::of(purposes::CALL_KEY, &[line.as_bytes(), &(bridge_call.len() as u64).to_be_bytes(), bridge_call.as_bytes()])
}

/// The row of a call: keyed by the line's agent (the row goes with that agent's erase), then `/call/`, then the call.
pub fn call_key(agent: Id, call: Id) -> RowKey {
    RowKey::new(kinds::CALL, [agent.to_stored().as_slice(), b"/call/", call.to_stored().as_slice()].concat())
}
