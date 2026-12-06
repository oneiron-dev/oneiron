//! Carried calls (need G34, ruling G34-DECIDED-B; the design "Carried calls", parts a to e): a BRIDGE pack forwards a
//! call of the PROVED person who started its run, over a CARRY SESSION the Gate alone opens and ends. The forwarded
//! act is judged as that person's own direct call (their power, their holds and asks, their payer line); the bridge
//! adds no power and can only narrow. "Carried" in these names always means such a forward over a session.
//!
//! What a pack sees of it: the bridge declares [`CarryDecl`] (`Declaration::carries`); a step of its run calls
//! [`crate::CoreCalls::forward`] with a [`Narrowing`] and reads [`crate::CoreCalls::carry_session`]. A verb may mark
//! itself direct-only (`Declaration::direct_only`, read with [`crate::Declaration::is_direct_only`]): no forward and
//! no call nested inside a forward reaches it.

use crate::declaration::VerbPattern;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::scope::Place;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// One carry a bridge declares: the entry whose run or try forwards, the verbs it may forward, and in what kind of
/// life its session lives. The Gate opens a session for it ONLY in the commit of a call of `entry` whose proved actor
/// is a person, and binds that person, the bridge's pin, the run, the place and the targets in the session's row.
/// It can NOT name a caller, a key, a signer, a power, a payer or a place: it says only what the bridge may carry. A
/// target pattern never means "every verb" (`VerbPattern::Under` names one pack's verbs), never a direct-only verb
/// (refused at install and again at every forward), never another bridge's entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarryDecl {
    /// The bridge's own verb whose call opens the session (the verb a person calls to start the run).
    pub entry: Name,
    /// The verbs it may forward: exact verbs, or one pack's verbs (`VerbPattern::Under(pack)`).
    pub targets: Vec<VerbPattern>,
    /// Only reads are carried (LENS-N1): admitted only over read verbs, refused at a forward
    /// (`gate.carry_not_a_read`) when a target became a write by an upgrade.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    pub reads_only: bool,
    /// The life the session lives and ends with.
    pub live: CarryLive,
}

/// The life a carry session lives in: it ends, in the same commit, when that life ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CarryLive {
    /// The run of work the entry's call enqueued (need G4): the session ends when the run ends or is stopped.
    Run,
    /// One try of that work.
    Try,
    /// A seat's attachment (seat-attach, SEAT-1): built by the second run of the carried call; refused until then.
    Attachment,
}

/// The id of a carry session: minted by the Gate from the opening call's id, never taken from a body or an input.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CarrySessionId(pub Id);

/// What a step narrows a forward to. The Gate INTERSECTS it with its session (a verb set with the session's targets;
/// a place must lie inside the session's place), so it can only narrow: an empty intersection is refused
/// `gate.carry_not_this_target`, a place outside `gate.carry_outside_place`.
/// It can NOT widen the targets or the place, name a caller, a payer or a session.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Narrowing {
    /// The verbs this forward may be one of; `None`: the session's targets.
    pub verbs: Option<BTreeSet<Name>>,
    /// The place the forward must lie inside; `None`: the session's place.
    pub place: Option<Place>,
}
