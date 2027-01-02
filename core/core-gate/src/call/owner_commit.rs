//! An act the log counts under an Owner's own signature alone, asked for by somebody who is no Owner: the call is held
//! (`RiskCause::OwnerCommits`), an Owner is shown its exact operands, and the one yes commits the frozen call as that
//! Owner's own act. Nothing is given to the requester, and no fold is asked to take a requester's signature for an
//! Owner's.
//!
//! The approving Owner's proof is kept on this machine beside the held act, written in the commit of the answer and
//! deleted in the commit that ends the act. The resume checks it again: the Owner is still an Owner, with the same live
//! key, the frozen input is still the effect that was shown, and an independent wait of the Owner's own act (a veto
//! window, another Owner's yes) is never taken as settled by this answer unless Check-in says it settles it.

use super::held::HeldAct;
use super::{Flight, FromOuter, Stage, Waits, judge_flight, refuse, sign};
use crate::Gate;
use crate::judge::{self, Judged, ProvedActor};
use crate::life::{ActMove, ActState, GATE_LIFE};
use crate::types::{CallAnswer, HeldId, Origin, ReadState, Times};
use crate::verbs::VerbRow;
use core_base::register::Refusal;
use core_checkin::{AskRow, Reply, Settlement};
use core_gate_read::opening::normalize_reach;
use core_people::{KeyState, PersonId, ProofKind, Proved};
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, Expected, Marker, RowKey, View};
use serde::{Deserialize, Serialize};

const PREFIX: &[u8] = b"owner_commit/";

/// The Owner who said yes, by the proof the answer was made with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ApprovingOwner {
    held: HeldId,
    approved: Proved,
}

fn record_key(id: &HeldId) -> RowKey {
    let stored = id.0.to_stored();
    let mut key = Vec::with_capacity(PREFIX.len() + stored.len());
    key.extend_from_slice(PREFIX);
    key.extend_from_slice(&stored);
    RowKey::new(crate::kinds::TABLE_LOCAL, key)
}

/// Keeps the approving Owner's proof beside the held act, in the commit of the answer.
pub(crate) fn keep_approval(
    view: &dyn View,
    held: HeldId,
    place: Place,
    approved: Proved,
) -> Batch {
    let key = record_key(&held);
    let record = ApprovingOwner { held, approved };
    crate::budget::pin(view, key.clone()).put(Draft::of(
        key,
        crate::kinds::KIND_LOCAL,
        place,
        &record,
    ))
}

/// Deletes the kept proof with the act it was for; nothing when none is kept.
pub(crate) fn clear_record(view: &dyn View, held: &HeldId) -> Batch {
    let key = record_key(held);
    match view.get(&key) {
        Some(row) => Batch::new()
            .expect(key.clone(), Expected::Version(row.version()))
            .delete(key),
        None => Batch::new(),
    }
}

/// The held call as the approving Owner's own: his actor, called directly and for himself, on the frozen input.
fn as_owner(
    row: &HeldAct,
    version: core_base::fingerprint::Id,
    verb: &VerbRow,
    owner: Proved,
    clear: Vec<Marker>,
) -> Flight {
    Flight {
        call: row.call,
        row: verb.clone(),
        origin: Origin::Host,
        actor: ProvedActor::Person(owner),
        request: row.request,
        input: row.input.clone(),
        place: row.place,
        for_whom: None,
        resumed: Some((row.clone(), version)),
        hold: None,
        clear,
        waited: None,
        notes: Vec::new(),
        from_outer: FromOuter {
            owner_commit: true,
            ..FromOuter::default()
        },
        heard: None,
        hooks_floor: None,
    }
}

fn changed(why: &str) -> Refusal {
    Refusal::new(super::words::OWNER_ACCESS_CHANGED, why)
}

/// The approving person is an Owner now, by the same live key he answered with.
fn still_owner(read: &ReadState, proved: &Proved) -> Result<(), Refusal> {
    let people = &read.folded.people;
    if !judge::live_owner_grade(read, proved) || !people.is_in(&proved.person) {
        return Err(changed(
            "the approving Owner no longer holds live Owner standing",
        ));
    }
    if let ProofKind::Key { key, class } = proved.kind {
        let live = people.key_record(&key).is_some_and(|rec| {
            rec.person == proved.person
                && rec.state == KeyState::With
                && rec.class == class
                && rec.owner_grade
        });
        if !live || people.person_of_key(&key) != Some(proved.person) {
            return Err(changed(
                "the approving Owner's key is no longer live at owner grade",
            ));
        }
    }
    Ok(())
}

/// The Gate's judgement of the call as the Owner's own act, before he is let say yes to it and again before it runs.
fn judged_as_owner(
    gate: &Gate,
    read: &ReadState,
    flight: &Flight,
    row: &HeldAct,
    ask: &AskRow,
) -> Result<Judged, Refusal> {
    let judged = judge_flight(gate, read, flight, true)?;
    if judged.input.place != row.place
        || normalize_reach(judged.power.reach) != normalize_reach(ask.act.reach)
    {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the held act's effective place no longer matches the ask",
        ));
    }
    let effect = judge::effect_of(row.call, &row.verb, &flight.input, &judged.input.place);
    if effect != row.effect || effect != ask.act.effect {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the held act's frozen input is not the effect that was asked about",
        ));
    }
    let shown_rows_stand = row.origin.power_hold_meta().is_some_and(|meta| {
        super::opening::bound_selection_stands(&read.snapshot, &meta.bound_selection)
    });
    if !shown_rows_stand {
        return Err(changed(
            "a row this act names changed after it was asked about: ask for it again",
        ));
    }
    if crate::core_body::held_operands::held_operands(read, &row.verb, &row.input).is_none() {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the act that was asked about can no longer be made: what it names is gone",
        ));
    }
    if row.verb == core_people::person::SET_OWN_FACE {
        // Use the same set_own_face_with_files path as go_on: the Owner must also
        // see the file and its edition, and the commit pins both versions.
        super::body_would_answer(gate, read, flight, &judged)?;
    }
    if read.folded.rooted && sign::signer_for(gate, &read.folded, &flight.actor).is_none() {
        return Err(Refusal::new(
            crate::words::NO_KEY_HERE,
            "this act is signed by the Owner who approves it, and no key of his is kept on this machine",
        ));
    }
    Ok(judged)
}

/// Refuses an Owner's Approve once that could not run: said to him at once, with the ask still open.
pub(crate) fn preflight(
    gate: &Gate,
    read: &ReadState,
    row: &HeldAct,
    ask: &AskRow,
    owner: &Proved,
    proof: core_checkin::ProofKind,
) -> Result<(), Refusal> {
    still_owner(read, owner)?;
    let verb = read.verbs.get(&row.verb).ok_or_else(|| {
        Refusal::new(
            crate::words::NO_SUCH_VERB,
            format!("the held verb {} is no longer registered", row.verb),
        )
    })?;
    let version = super::read_held(&read.snapshot, &row.id)
        .map(|(_, version)| version)
        .ok_or_else(|| {
            Refusal::new(
                crate::words::HELD_ACT_GONE,
                "the held act for this ask is gone",
            )
        })?;
    let flight = as_owner(row, version, verb, *owner, Vec::new());
    let judged = judged_as_owner(gate, read, &flight, row, ask)?;
    // The answer he is giving, as Check-in will keep it.
    let settlement = Settlement {
        reply: Reply::ApproveOnce,
        by: vec![owner.person],
        proof: Some(proof),
        how: core_checkin::SettledBy::Answer,
        effect: row.effect,
        at: read.times.recording,
    };
    own_wait_is_settled(read, &judged, owner.person, ask, &settlement)
}

/// Runs the approved call as the approving Owner's act. The caller (`opening::resume`) has checked the settlement, the
/// reservation, the requester's standing and the declaration.
#[allow(clippy::too_many_arguments)]
pub(crate) fn resume(
    gate: &mut Gate,
    read: &ReadState,
    requester_flight: Flight,
    row: &HeldAct,
    verb: &VerbRow,
    ask: &AskRow,
    settlement: &Settlement,
    times: Times,
    asked: &mut Vec<super::AskedToRead>,
) -> CallAnswer {
    let checked = (|| {
        let record: ApprovingOwner = read
            .snapshot
            .get(&record_key(&row.id))
            .and_then(|kept| kept.read())
            .filter(|kept: &ApprovingOwner| kept.held == row.id)
            .ok_or_else(|| changed("the approving Owner's proof is not kept for this act"))?;
        let owner = record.approved;
        if settlement.reply != Reply::ApproveOnce
            || settlement.by.as_slice() != [owner.person]
            || !may_commit_for(ask, owner.person)
        {
            return Err(changed(
                "the yes to this act is not one Owner's Approve once",
            ));
        }
        still_owner(read, &owner)?;
        let version = requester_flight
            .resumed
            .as_ref()
            .map(|(_, version)| *version)
            .ok_or_else(|| changed("the held act is not being resumed"))?;
        let flight = as_owner(row, version, verb, owner, requester_flight.clear.clone());
        let judged = judged_as_owner(gate, read, &flight, row, ask)?;
        own_wait_is_settled(read, &judged, owner.person, ask, settlement)?;
        Ok(flight)
    })();
    let flight = match checked {
        Ok(flight) => flight,
        Err(r) => return refuse(gate, &requester_flight, None, r, Stage::Write, times),
    };
    if let Err(r) = GATE_LIFE.go(ActState::Held, ActMove::Resume, ActState::Go) {
        return super::unstored(r);
    }
    super::go_on(gate, flight, times, asked)
}

/// CK-2: neither the requester nor its lineage or forks commits what it asked for.
fn may_commit_for(ask: &AskRow, owner: PersonId) -> bool {
    owner != ask.asker && !ask.never_answers.contains(&owner.0)
}

/// The Owner's own act may wait by itself (a veto window, another Owner's yes): this answer never stands for that wait
/// unless Check-in says it settles it.
fn own_wait_is_settled(
    read: &ReadState,
    judged: &Judged,
    owner: PersonId,
    ask: &AskRow,
    settlement: &Settlement,
) -> Result<(), Refusal> {
    let Waits::Ask { plan, ladder } = &judged.wait else {
        return Ok(());
    };
    let owners = core_grant::owners(&read.folded.grant, &read.folded.people);
    if settles_owners_wait(plan, ladder, owner, ask, settlement, &owners) {
        return Ok(());
    }
    Err(Refusal::new(
        core_checkin::words::OTHER_ACT,
        "this act has a wait of its own that one Owner's yes does not settle: an Owner makes it directly",
    ))
}

fn settles_owners_wait(
    plan: &core_checkin::AskPlan,
    ladder: &core_checkin::Ladder,
    owner: PersonId,
    ask: &AskRow,
    settlement: &Settlement,
    owners: &[PersonId],
) -> bool {
    // The Owner's own proof of his own act: the answer he just gave is that proof, when its kind is the one asked.
    if let core_checkin::AskTo::OwnProof(who) = plan.to {
        return settlement.by.as_slice() == [who]
            && plan.proof.window_ms.is_none()
            && plan.proof.quorum.is_none_or(|q| q <= 1)
            && settlement.proof.is_some_and(|proof| {
                plan.proof
                    .answer
                    .as_ref()
                    .is_none_or(|kinds| kinds.contains(&proof))
            });
    }
    let mut never_answers = ask.never_answers.clone();
    never_answers.insert(owner.0);
    core_checkin::ask::settlement_would_settle_reached_ordinary_go(
        plan,
        ladder,
        owner,
        &never_answers,
        settlement,
        &owners.iter().copied().collect(),
    )
}
