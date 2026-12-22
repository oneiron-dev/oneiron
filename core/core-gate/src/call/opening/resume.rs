//! Resume path for approved opening holds (`ApproveAlways` key-only, `ApproveAlways` attached
//! write, and single-machine local `ApproveOnce` attached write).
//!
//! Rechecks exact caller, place, declaration identity, `K` against the effective target
//! (including `frame.place`), ordinary powers, named/bound versions, reaches, independent
//! Check-in prerequisites, and live opening standing at resume and at commit.

use super::{PROGRAM_TAG, decl_digest, is_registered_owner_access_key};
use crate::Gate;
use crate::call::hands::opening as hands_opening;
use crate::call::held::{FrozenActor, HeldAct, ProgramOpeningMeta, held_key};
use crate::call::nested::opening as nested_opening;
use crate::call::{
    AskedToRead, Flight, FromOuter, Stage, Waits, go_on, here, judge_flight, owner_access, pins,
    refuse, seed_spent, spent_proof, unstored,
};
use crate::core_body::part_a::pack::opening_control;
use crate::core_body::part_b::opening_request::OpeningOutcome;
use crate::judge::{self, Judged, ProvedActor};
use crate::life::{ActMove, ActState, GATE_LIFE};
use crate::types::{CallAnswer, CommitPlan, Origin, ReadState, ReceiptEnd, Times};
use crate::verbs::{VerbBody, VerbRow};
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_checkin::{AskId, AskRow, AskTo, ProofKind as CheckinProof, Reply};
use core_decls::grant::{GrantId, Holder, OwnerAccess, OwnerAccessBound};
use core_gate_read::opening::{REQUEST_OPENING, normalize_reach};
use core_people::ProofKind;
use core_rows::store::{Batch, Expected, Marker, RowKey, View};

/// Returns `Some(approved_grant)` if `held` is a resumed opening attached write whose output
/// should be wrapped into [`OpeningOutcome::TargetDone`], along with whether it was approved via
/// `ApproveOnce` (so its kept answer is withheld on repeats).
pub(crate) fn attached_opening_outcome_meta(
    read: &ReadState,
    held: &HeldAct,
) -> Option<(Option<GrantId>, bool)> {
    if held.verb == REQUEST_OPENING || held.origin.program_opening_meta().is_some() {
        return None;
    }
    let (ask, _) = core_checkin::read_ask(&read.snapshot, held.ask).ok()?;
    if !core_checkin::ask::opening::is_opening(&ask) {
        return None;
    }
    let settlement = ask.settlement.as_ref()?;
    let is_once = settlement.reply == Reply::ApproveOnce;
    let grant = hands_opening::local_slot(&read.snapshot, &ask, held)
        .and_then(|(_, _, joined)| joined.approval)
        .and_then(|(_, grant)| grant);
    Some((grant, is_once))
}

/// Returns `Some(meta)` when `held` is a resumed sole-Owner caller-program `ApproveOnce` opening
/// hold (not wrapped as `OpeningOutcome::TargetDone`).
pub(crate) fn program_opening_meta(read: &ReadState, held: &HeldAct) -> Option<ProgramOpeningMeta> {
    if held.verb == REQUEST_OPENING
        || held
            .origin
            .opening_meta()
            .is_some_and(|m| m.reheld_ordinary)
    {
        return None;
    }
    let meta = held.origin.program_opening_meta()?;
    let (ask, _) = core_checkin::read_ask(&read.snapshot, held.ask).ok()?;
    if !core_checkin::ask::opening::is_opening(&ask)
        || !ask.act.reaches.contains(&PROGRAM_TAG)
        || ask.to != AskTo::OwnProof(ask.asker)
    {
        return None;
    }
    let settlement = ask.settlement.as_ref()?;
    (settlement.reply == Reply::ApproveOnce).then_some(meta)
}

/// Bound Owner-access decision covering both regular calls (`owner_access::decide_bound`) and
/// resumed sole-Owner caller-program `ApproveOnce` holds.
pub(crate) fn decide_bound(
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
) -> OwnerAccessBound<AskId> {
    if let Some((held, _)) = &f.resumed
        && let Some(meta) = program_opening_meta(read, held)
    {
        return decide_resumed_program_opening(read, f, judged, held, meta);
    }
    owner_access::decide_bound(read, f, judged)
}

/// Commit-time GA-2 and Owner-access revalidation covering both regular calls and resumed
/// sole-Owner caller-program `ApproveOnce` holds.
pub(crate) fn judge_again_for_commit_bound(
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    used: Option<OwnerAccess>,
    used_once: Option<AskId>,
) -> Result<(core_grant::Allowed, Vec<Id>, Batch, Option<Batch>), Refusal> {
    if let Some((held, _)) = &f.resumed
        && program_opening_meta(read, held).is_some()
        && let Some(ask_id) = used_once
    {
        let allowed = crate::judge::judge_again(read, judged)?;
        let under: Vec<Id> = allowed
            .under
            .iter()
            .filter_map(|u| u.basis.grant())
            .map(|g| g.0)
            .collect();
        let fresh = decide_bound(read, f, judged);
        if fresh.once() != Some(ask_id) {
            return Err(Refusal::new(
                crate::call::words::OWNER_ACCESS_CHANGED,
                "the approved sole-Owner program opening no longer stands at commit",
            ));
        }
        let mut pins = Batch::new();
        if let Ok((ask, _)) = core_checkin::read_ask(&read.snapshot, ask_id)
            && let Some(settlement) = &ask.settlement
        {
            for owner in &settlement.by {
                if let Some(own) = read
                    .folded
                    .grant
                    .standing_of(&Holder::person(*owner))
                    .into_iter()
                    .find(|g| core_grant::judge::is_owner_grant(g))
                {
                    let key = RowKey::by_id(core_grant::rows::TABLE_GRANT, own.id.0);
                    if let Some(row) = read.snapshot.get(&key) {
                        pins = pins.expect(key, Expected::Version(row.version()));
                    }
                }
            }
        }
        let spend = fresh.into_spend();
        if spend.is_empty() {
            return Err(Refusal::new(
                crate::call::words::OWNER_ACCESS_CHANGED,
                "the approved sole-Owner program opening could not be spent at commit",
            ));
        }
        return Ok((allowed, under, pins, Some(spend)));
    }
    owner_access::judge_again_for_commit_bound(read, f, judged, used, used_once)
}

fn decide_resumed_program_opening(
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    held: &HeldAct,
    meta: ProgramOpeningMeta,
) -> OwnerAccessBound<AskId> {
    let Ok((ask, _)) = core_checkin::read_ask(&read.snapshot, held.ask) else {
        return OwnerAccessBound::closed();
    };
    let Some((_, slot, joined)) = hands_opening::local_slot(&read.snapshot, &ask, held) else {
        return OwnerAccessBound::closed();
    };
    let Some((_, None)) = joined.approval else {
        return OwnerAccessBound::closed();
    };
    if !slot.attached {
        return OwnerAccessBound::closed();
    }
    let Some(settlement) = &ask.settlement else {
        return OwnerAccessBound::closed();
    };
    if settlement.reply != Reply::ApproveOnce
        || settlement.by.as_slice() != [ask.asker]
        || settlement.proof != Some(CheckinProof::HolderKey)
    {
        return OwnerAccessBound::closed();
    }
    if nested_opening::verify_sole_live_owner(read, ask.asker, meta.owner_key).is_err() {
        return OwnerAccessBound::closed();
    }
    let holder = Holder::person(ask.asker);
    if judged.for_whom != holder || judged.power.holders.as_slice() != [holder] {
        return OwnerAccessBound::closed();
    }
    let shape_ok = if meta.direct_only {
        matches!(f.origin, Origin::Host)
            && matches!(
                &f.actor,
                ProvedActor::Person(p)
                    if p.person == ask.asker
                        && nested_opening::extract_proved_owner_key(p) == Some(meta.owner_key)
            )
    } else {
        matches!(
            &f.origin,
            Origin::Nested {
                outer,
                carried: None,
                ..
            } if *outer == meta.outer
        ) && matches!(
            &f.actor,
            ProvedActor::Carried {
                outer,
                first,
                chain,
                owner_grade: false,
                ..
            } if *outer == meta.outer && *first == holder && chain.as_slice() == [holder]
        )
    };
    if !shape_ok {
        return OwnerAccessBound::closed();
    }
    let reach = normalize_reach(judged.power.reach);
    if reach != normalize_reach(slot.reach) {
        return OwnerAccessBound::closed();
    }
    if !judged.verb.is_write()
        || matches!(f.row.body, VerbBody::NotHere)
        || opening_control(&read.tables, &judged.verb).as_ref() != Some(&slot.key)
        || !is_registered_owner_access_key(read, &slot.key)
        || read.folded.machine.everyone_in() != [core_machine::MachineId(read.machine)]
    {
        return OwnerAccessBound::closed();
    }
    let Ok(chain) = crate::judge::parent_chain_of(read, &judged.power.place) else {
        return OwnerAccessBound::closed();
    };
    let pause_after = pause_after_in_force(read, &chain);
    let input = core_grant::judge::OwnerAccessIn {
        caller: Some(ask.asker),
        direct_eligible: false,
        verb: &judged.verb.name,
        at: &reach,
        grants: &read.folded.grant,
        people: &read.folded.people,
        chain: &chain,
        authority_now: read.times.authority,
        recording_now: read.times.recording,
        pause_after: &pause_after,
        setting_open: false,
    };
    let here = core_checkin::Here {
        machine: read.machine,
        copy: read.copy.storage,
        now: read.times.recording,
    };
    let bound = input.owner_access_bound(
        |id| core_grant::access::last_use_of(&read.snapshot, id),
        Some((held.ask, held.id.0, held.effect)),
        Some((
            slot.ask,
            slot.requester,
            slot.key.clone(),
            reach,
            slot.held.0,
            held.effect,
        )),
        |ask_id, held_id, effect| {
            core_checkin::spend(&read.snapshot, ask_id, held_id, effect, &here).ok()
        },
    );
    if bound.once() == Some(held.ask) {
        bound
    } else {
        OwnerAccessBound::closed()
    }
}

fn pause_after_in_force(
    read: &ReadState,
    chain: &core_scope::ParentChain,
) -> core_decls::setting::Value {
    let key = core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS;
    if read.tables.keys.get(&key).is_none() {
        return core_decls::setting::Value::Absent;
    }
    let at = core_setting::ReadAt {
        chain: chain.clone(),
        person: None,
        machine: None,
        item: None,
        row: None,
    };
    match core_setting::value_in_force(&read.snapshot, &read.tables.keys, &key, &at) {
        Ok(in_force) => in_force.value,
        Err(_) => core_decls::setting::Value::Int(0),
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn resume_opening(
    gate: &mut Gate,
    read: &ReadState,
    row: HeldAct,
    version: Id,
    verb: VerbRow,
    ask: AskRow,
    clear: Vec<Marker>,
    times: Times,
    asked: &mut Vec<AskedToRead>,
) -> CallAnswer {
    let from_outer = FromOuter::of_row(&row.origin);
    let actor = row.actor.thaw();
    let mut flight = Flight {
        call: row.call,
        row: verb.clone(),
        origin: row.origin.thaw(),
        actor,
        request: row.request,
        input: row.input.clone(),
        place: row.place,
        for_whom: row.for_whom,
        resumed: Some((row.clone(), version)),
        hold: None,
        clear: clear.clone(),
        waited: None,
        notes: Vec::new(),
        from_outer,
        heard: None,
        hooks_floor: None,
    };

    let Some(settlement) = &ask.settlement else {
        let r = Refusal::new(
            core_checkin::words::NOT_A_GO,
            "the opening ask has no affirmative settlement",
        );
        return refuse(gate, &flight, None, r, Stage::Write, times);
    };
    if !matches!(settlement.reply, Reply::ApproveOnce | Reply::ApproveAlways) {
        let r = Refusal::new(
            core_checkin::words::NOT_A_GO,
            "the opening ask did not settle with an approval",
        );
        return refuse(gate, &flight, None, r, Stage::Write, times);
    }

    let Some((_, slot, joined)) = hands_opening::local_slot(&read.snapshot, &ask, &row) else {
        let r = Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the local opening reservation does not match this held act",
        );
        return refuse(gate, &flight, None, r, Stage::Write, times);
    };
    let Some((_, approved_grant)) = joined.approval else {
        let r = Refusal::new(
            core_checkin::words::NOT_A_GO,
            "the local opening reservation is not approved",
        );
        return refuse(gate, &flight, None, r, Stage::Write, times);
    };

    let ask_is_program =
        ask.act.reaches.contains(&PROGRAM_TAG) || matches!(ask.to, AskTo::OwnProof(_));
    let program_meta = row.origin.program_opening_meta();
    if program_meta.is_some() != ask_is_program {
        let r = Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the opening ask program provenance disagrees with its held act",
        );
        return refuse(gate, &flight, None, r, Stage::Write, times);
    }
    if let Some(meta) = program_meta {
        let live_proved = match recheck_program_opening(
            read,
            &row,
            &verb,
            &ask,
            &slot,
            settlement,
            approved_grant,
            meta,
        ) {
            Ok(proved) => proved,
            Err(r) => return refuse(gate, &flight, None, r, Stage::Write, times),
        };
        if meta.direct_only {
            flight.origin = Origin::Host;
            flight.actor = ProvedActor::Person(live_proved);
        }
    } else if let Err(r) = recheck_caller_place_and_decl(read, &row, &verb, &ask) {
        return refuse(gate, &flight, None, r, Stage::Write, times);
    }

    if row.verb == REQUEST_OPENING {
        return resume_key_only(
            gate,
            read,
            flight,
            &row,
            version,
            &slot,
            settlement.reply,
            approved_grant,
            clear,
            times,
        );
    }

    resume_attached(
        gate,
        read,
        flight,
        &row,
        &verb,
        &ask,
        &slot,
        settlement,
        approved_grant,
        times,
        asked,
    )
}

fn recheck_caller_place_and_decl(
    read: &ReadState,
    row: &HeldAct,
    verb: &VerbRow,
    ask: &AskRow,
) -> Result<(), Refusal> {
    let FrozenActor::Person(proved) = &row.actor else {
        return Err(Refusal::new(
            core_checkin::words::OTHER_ACT,
            "an opening held act requires a proved person caller",
        ));
    };
    if proved.person != ask.asker || !read.folded.people.is_in(&proved.person) {
        return Err(Refusal::new(
            core_grant::words::NOT_STANDING,
            "the opening requester is no longer standing in the vault",
        ));
    }
    if let ProofKind::Key { key, .. } = proved.kind
        && read.folded.people.person_of_key(&key) != Some(proved.person)
    {
        return Err(Refusal::new(
            core_people::words::KEY_NOT_BOUND,
            "the opening requester's key is no longer bound",
        ));
    }
    let holder = Holder::person(proved.person);
    if row.for_whom.is_some_and(|who| who != holder) {
        return Err(Refusal::new(
            core_checkin::words::OTHER_ACT,
            "the opening held act must act for the requester alone",
        ));
    }
    if !matches!(row.origin.thaw(), Origin::Host) {
        return Err(Refusal::new(
            core_checkin::words::OTHER_ACT,
            "the opening held act requires a direct caller origin",
        ));
    }
    if row.place != ask.act.place {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the opening held act place disagrees with its ask",
        ));
    }
    judge::parent_chain_of(read, &row.place)?;
    if let Some(meta) = row.origin.opening_meta()
        && (verb.owner != meta.owner || decl_digest(read, verb) != meta.decl_digest)
    {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the verb declaration changed while the opening act was held",
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn resume_key_only(
    gate: &mut Gate,
    read: &ReadState,
    flight: Flight,
    row: &HeldAct,
    version: Id,
    slot: &crate::kinds::opening::Binding,
    reply: Reply,
    approved_grant: Option<GrantId>,
    clear: Vec<Marker>,
    times: Times,
) -> CallAnswer {
    if reply != Reply::ApproveAlways || slot.attached {
        let r = Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "a key-only opening completes only under ApproveAlways",
        );
        return refuse(gate, &flight, None, r, Stage::Write, times);
    }
    let Some(grant_id) = approved_grant else {
        let r = Refusal::new(
            core_grant::words::UNKNOWN_GRANT,
            "key-only ApproveAlways is missing its recorded GrantId",
        );
        return refuse(gate, &flight, None, r, Stage::Write, times);
    };
    if !is_registered_owner_access_key(read, &slot.key) {
        let r = Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the requested opening key is no longer registered",
        );
        return refuse(gate, &flight, None, r, Stage::Write, times);
    }
    let key_grant_ok = read.folded.grant.standing_of(&Holder::person(slot.requester)).into_iter().any(|g| g.id == grant_id)
        && read.folded.grant.grant(&grant_id).is_some_and(|(g, _)| {
            g.holder == Holder::person(slot.requester)
                && matches!(
                    g.giver,
                    core_grant::Giver::Person(giver)
                        if core_grant::judge::is_owner(giver, &read.folded.grant, &read.folded.people)
                )
        });
    if !key_grant_ok {
        let r = Refusal::new(
            crate::call::words::OWNER_ACCESS_CHANGED,
            "the Grant recorded for this key-only opening no longer stands",
        );
        return refuse(gate, &flight, None, r, Stage::Write, times);
    }

    let judged = match judge_flight(gate, read, &flight, false) {
        Ok(j) => j,
        Err(r) => return refuse(gate, &flight, None, r, Stage::Write, times),
    };
    let effect = judge::effect_of(
        flight.call,
        &judged.verb.name,
        &flight.input,
        &judged.input.place,
    );
    if effect != row.effect {
        let r = Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the key-only opening frame no longer matches the asked effect",
        );
        return refuse(gate, &flight, Some(&judged), r, Stage::Write, times);
    }
    let allowed = match judge::judge_again(read, &judged) {
        Ok(a) => a,
        Err(r) => return refuse(gate, &flight, Some(&judged), r, Stage::Write, times),
    };
    if let Err(r) = GATE_LIFE
        .go(ActState::Held, ActMove::Resume, ActState::Go)
        .and_then(|_| GATE_LIFE.go(ActState::Go, ActMove::ApplyBatch, ActState::Applied))
    {
        return unstored(r);
    }

    let spend = match core_checkin::spend(
        &read.snapshot,
        row.ask,
        row.id.0,
        row.effect,
        &here(gate, times),
    ) {
        Ok(b) => b,
        Err(r) => return refuse(gate, &flight, Some(&judged), r, Stage::Write, times),
    };
    let release = match crate::kinds::opening::release(&read.snapshot, slot) {
        Ok(b) => b,
        Err(_) => {
            let r = Refusal::new(
                core_checkin::words::OTHER_EFFECT,
                "the opening reservation changed before key-only completion",
            );
            return refuse(gate, &flight, Some(&judged), r, Stage::Write, times);
        }
    };
    let nonce = match spent_proof(gate, read, &flight, &judged, judged.input.place) {
        Ok(b) => b,
        Err(r) => return refuse(gate, &flight, Some(&judged), r, Stage::Write, times),
    };
    let held_row_key = held_key(&row.id);
    let batch = spend
        .and(release)
        .and(nonce)
        .and(pins(read, &allowed))
        .and(seed_spent(&read.snapshot, &row.call))
        .expect(held_row_key.clone(), Expected::Version(version))
        .delete(held_row_key);

    let outcome = OpeningOutcome::KeyOpened {
        key: slot.key.clone(),
        reach: normalize_reach(slot.reach),
        grant: grant_id,
    };
    let output = postcard::to_allocvec(&outcome).expect("OpeningOutcome encodes");
    let under: Vec<Id> = allowed
        .under
        .iter()
        .filter_map(|u| u.basis.grant())
        .map(|g| g.0)
        .collect();
    let plan = CommitPlan {
        header: flight.header(judged.input.place, under),
        end: ReceiptEnd::Applied,
        word: None,
        batch,
        arrived: Vec::new(),
        acts: Vec::new(),
        clear,
        keep_answer: Some(output.clone()),
    };
    match crate::commit::commit_call_at(gate, plan, times, row.request) {
        Ok(done) => CallAnswer::Done {
            output,
            receipt: done.receipt,
        },
        Err(r) => refuse(gate, &flight, Some(&judged), r, Stage::Write, times),
    }
}

#[allow(clippy::too_many_arguments)]
fn resume_attached(
    gate: &mut Gate,
    read: &ReadState,
    flight: Flight,
    row: &HeldAct,
    verb: &VerbRow,
    ask: &AskRow,
    slot: &crate::kinds::opening::Binding,
    settlement: &core_checkin::ask::Settlement,
    approved_grant: Option<GrantId>,
    times: Times,
    asked: &mut Vec<AskedToRead>,
) -> CallAnswer {
    if !verb.entry.decl.is_write()
        || matches!(verb.body, VerbBody::NotHere)
        || (settlement.reply == Reply::ApproveOnce
            && row.origin.program_opening_meta().is_none()
            && !matches!(verb.body, VerbBody::Pack(_)))
        || opening_control(&read.tables, &verb.entry.decl).as_ref() != Some(&slot.key)
    {
        let r = Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the attached target verb no longer pairs with the approved opening key",
        );
        return refuse(gate, &flight, None, r, Stage::Write, times);
    }

    // Revalidate ordinary powers, effective place (including frame.place), audience, money, AND
    // ordinary Check-in wait rules.
    let judged = match judge_flight(gate, read, &flight, true) {
        Ok(j) => j,
        Err(r) => return refuse(gate, &flight, None, r, Stage::Write, times),
    };
    if judged.input.place != row.place
        || normalize_reach(judged.power.reach) != normalize_reach(slot.reach)
    {
        let r = Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the attached target effective place no longer matches the approved opening",
        );
        return refuse(gate, &flight, Some(&judged), r, Stage::Write, times);
    }
    let effect = judge::effect_of(
        flight.call,
        &judged.verb.name,
        &flight.input,
        &judged.input.place,
    );
    if effect != row.effect {
        let r = Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the held act's frozen input is not the effect that was asked about",
        );
        return refuse(gate, &flight, Some(&judged), r, Stage::Write, times);
    }

    // Verify live opening standing before executing anything (no fallback from ApproveAlways to Once).
    let bound = decide_bound(read, &flight, &judged);
    let standing_ok = match settlement.reply {
        Reply::ApproveAlways => approved_grant.is_some() && bound.grant() == approved_grant,
        Reply::ApproveOnce => approved_grant.is_none() && bound.once() == Some(row.ask),
        _ => false,
    };
    if !standing_ok || !bound.is_open() {
        let r = Refusal::new(
            crate::call::words::OWNER_ACCESS_CHANGED,
            "the approved Owner opening no longer stands at resume",
        );
        return refuse(gate, &flight, Some(&judged), r, Stage::Write, times);
    }

    // An Owner's opening yes covers this held act's ordinary Check-in wait ONLY when Check-in
    // itself judges that the exact opening settlement (treated as a one-time go, never
    // `StopAsking`) would have settled that ordinary ask as an immediate Go.
    if let Waits::Ask { plan, ladder } = &judged.wait {
        let live_holders: std::collections::BTreeSet<core_people::PersonId> =
            core_grant::owners(&read.folded.grant, &read.folded.people)
                .into_iter()
                .collect();
        if !core_checkin::ask::settlement_would_settle_ordinary_go(
            plan,
            ladder,
            ask.asker,
            &ask.never_answers,
            settlement,
            &live_holders,
        ) {
            let r = Refusal::new(
                core_checkin::words::OTHER_ACT,
                "an opening approval does not satisfy an independent Check-in wait",
            );
            return refuse(gate, &flight, Some(&judged), r, Stage::Write, times);
        }
    }

    if let Err(r) = GATE_LIFE.go(ActState::Held, ActMove::Resume, ActState::Go) {
        return unstored(r);
    }
    go_on(gate, flight, times, asked)
}

#[allow(dead_code)]
fn _check_imports(_: &Judged, _: &ProvedActor) {}

#[allow(clippy::too_many_arguments)]
fn recheck_program_opening(
    read: &ReadState,
    row: &HeldAct,
    verb: &VerbRow,
    ask: &AskRow,
    slot: &crate::kinds::opening::Binding,
    settlement: &core_checkin::ask::Settlement,
    approved_grant: Option<GrantId>,
    meta: ProgramOpeningMeta,
) -> Result<core_people::Proved, Refusal> {
    if row.verb == REQUEST_OPENING || !slot.attached {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "a sole-Owner program opening requires an attached write",
        ));
    }
    if !ask.act.reaches.contains(&PROGRAM_TAG) || ask.to != AskTo::OwnProof(ask.asker) {
        return Err(Refusal::new(
            core_checkin::words::PROOF_NOT_ACCEPTED,
            "the opening ask is not a valid sole-Owner program OwnProof ask",
        ));
    }
    if settlement.reply != Reply::ApproveOnce
        || approved_grant.is_some()
        || settlement.by.as_slice() != [ask.asker]
        || settlement.proof != Some(CheckinProof::HolderKey)
    {
        return Err(Refusal::new(
            core_checkin::words::PROOF_NOT_ACCEPTED,
            "a sole-Owner program opening requires ApproveOnce settled by HolderKey without a Grant",
        ));
    }
    let live_proved = nested_opening::verify_sole_live_owner(read, ask.asker, meta.owner_key)?;
    let holder = Holder::person(ask.asker);
    let actor_ok = matches!(
        &row.actor,
        FrozenActor::Carried { outer, chain }
            if *outer == meta.outer && chain.as_slice() == [holder]
    ) && !row.actor.thaw().carries_owner_grade();
    if !actor_ok {
        return Err(Refusal::new(
            core_checkin::words::OTHER_ACT,
            "the program held act actor no longer matches its sole-Owner program provenance",
        ));
    }
    if row.for_whom.is_some_and(|who| who != holder) {
        return Err(Refusal::new(
            core_checkin::words::OTHER_ACT,
            "the program held act must act for the sole live Owner alone",
        ));
    }
    if row.place != ask.act.place {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the program held act place disagrees with its ask",
        ));
    }
    judge::parent_chain_of(read, &row.place)?;
    let Some(open_meta) = row.origin.opening_meta() else {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the program held act is missing its frozen opening metadata",
        ));
    };
    if open_meta.program_outer != Some(meta.outer)
        || open_meta.reheld_ordinary
        || verb.owner != open_meta.owner
        || decl_digest(read, verb) != open_meta.decl_digest
    {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the verb declaration or program identity changed while the opening act was held",
        ));
    }
    if !row.origin.rows_stand(&read.snapshot) {
        return Err(Refusal::new(
            crate::effect::words::ENVELOPE_CHANGED,
            "a row bound or read by the program act changed while it was held",
        ));
    }
    if !is_registered_owner_access_key(read, &slot.key) {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the opening key is no longer a registered vault-level risky Owner-access key",
        ));
    }
    let thawed_origin = row.origin.thaw();
    if meta.direct_only {
        if !matches!(thawed_origin, Origin::Host) || !verb.entry.decl.callers.is_holders_of_power()
        {
            return Err(Refusal::new(
                core_checkin::words::OTHER_EFFECT,
                "direct-only program target origin or callers constraint no longer holds",
            ));
        }
        crate::call::callers_admit(&verb.entry.decl, &verb.owner, &Origin::Host)?;
    } else {
        if !matches!(
            thawed_origin,
            Origin::Nested {
                outer,
                carried: None,
                ..
            } if outer == meta.outer
        ) || read
            .tables
            .verbs
            .get(&row.verb)
            .is_some_and(|entry| entry.direct_only_in_program)
        {
            return Err(Refusal::new(
                core_checkin::words::OTHER_EFFECT,
                "nested program target origin or direct-only constraint changed while held",
            ));
        }
    }
    Ok(live_proved)
}
