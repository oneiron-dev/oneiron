//! The one ask a changed file of a forked text comes to (`core_pack::files::text`): the documents' own accept of the
//! staged sibling, held for an Owner's confirm of its exact effect like every other act of his that waits on his own
//! proof.
//!
//! Nobody called that verb. The Gate makes the call here, as the first Owner's, on no proof of his; so it is held
//! whatever his mode says of such an act, and it is never run on this word. His yes, by hand or by his key, resumes the
//! frozen call down the common path, where the power, the rows and the text are judged again; his no ends it.

use super::{hold_act, read_held};
use crate::Gate;
use crate::call::{Flight, FromOuter, drop_held_clearing, judge_flight};
use crate::judge::{self, ProvedActor};
use crate::types::{CallAnswer, CallId, CallReq, HeldId, Origin, Times};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_checkin::{AskPlan, AskTo, Ladder, Mode, ProofWanted, Rung, RungKind, Silence};
use core_pack_api::ActInput;
use core_people::{Presented, Proved, Strength};
use core_rows::document::DocumentId;

/// The call that asks about the sibling `line`. Made from the line alone: the same change is asked about once, also
/// after a crash between the ask and the mark that it was put.
fn call_about(line: DocumentId) -> CallId {
    let branch = line.fork.map(|op| op.id().to_stored());
    let of = [
        &b"text update"[..],
        &line.entity.0.to_stored(),
        branch.as_ref().map_or(&[], |b| &b[..]),
    ];
    CallId(Id::of(crate::tick::PURPOSE_TICK, &of))
}

/// Holds `verb` with `args`, the settling of the staged sibling `line`, for an Owner's own confirm. `false`: it cannot
/// be asked here and now (nobody owns this vault yet, or the pack that settles it is not in force on this machine), and
/// it stays owed.
pub(crate) fn ask_an_owner(
    gate: &mut Gate,
    line: DocumentId,
    (verb, args): (Name, Vec<u8>),
    times: Times,
) -> Result<bool, Refusal> {
    let read = gate.read_state(times);
    let owner = read.folded.owners().first().copied();
    let (Some(owner), Some(row)) = (owner, read.verbs.get(&verb).cloned()) else {
        return Ok(false);
    };
    let kind = read.folded.people.kind(&owner);
    let Some(kind) = kind else { return Ok(false) };
    let call = call_about(line);
    if crate::commit::find_call(&read.snapshot, &call).is_some() {
        return Ok(true);
    }
    let place = core_vault::log::log_place();
    let frame = ActInput {
        args,
        ..ActInput::default()
    };
    let req = CallReq {
        call,
        verb,
        input: frame.encode(),
        presented: Presented::OneMachine,
        for_whom: None,
        place,
    };
    // No key of his and no sign-in stands behind this: it is the host's word alone, at no owner's grade.
    let actor = ProvedActor::Person(Proved {
        person: owner,
        kind: core_people::ProofKind::OneMachine,
        strength: Strength::HostWord,
        owner_grade: false,
    });
    let flight = Flight {
        call,
        row,
        origin: Origin::Host,
        request: crate::commit::request_digest(&req, &actor.holder()),
        actor,
        input: req.input,
        place,
        for_whom: None,
        resumed: None,
        hold: None,
        clear: Vec::new(),
        waited: None,
        notes: Vec::new(),
        from_outer: FromOuter::default(),
        heard: None,
        hooks_floor: None,
    };
    let judged = judge_flight(gate, &read, &flight, true)?;
    let plan = AskPlan {
        to: AskTo::OwnProof(owner),
        proof: ProofWanted {
            answer: Some(core_checkin::own_proofs(kind)),
            quorum: None,
            window_ms: None,
        },
        silence: Silence::Hold,
        mode: Mode::AlwaysAsk,
        bypassed_by: Vec::new(),
    };
    let ladder = Ladder {
        rungs: vec![Rung {
            kind: RungKind::Owners,
            people: vec![owner],
            waits_ms: None,
        }],
        skipped: Vec::new(),
    };
    match hold_act(gate, &read, &flight, &judged, &plan, ladder, times) {
        CallAnswer::Refused { refusal, .. } => Err(refusal),
        CallAnswer::Held { .. } | CallAnswer::Done { .. } => Ok(true),
    }
}

/// Withdraws the ask about the sibling `line` where it still waits: what it would settle was taken over by a later file.
pub(crate) fn no_longer_asked(
    gate: &mut Gate,
    line: DocumentId,
    times: Times,
) -> Result<bool, Refusal> {
    let held: HeldId = judge::held_of(call_about(line));
    if read_held(&gate.store.snapshot(), &held).is_none() {
        return Ok(false);
    }
    drop_held_clearing(gate, held, core_checkin::words::REPLACED, Vec::new(), times).map(|_| true)
}
