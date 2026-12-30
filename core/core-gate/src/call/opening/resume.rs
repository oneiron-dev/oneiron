//! Unified resume and commit revalidation for approved missing-power holds:
//! - keyless `ApproveAlways` standing requests (`OpeningOutcome::KeyOpened`),
//! - attached `checkin.request_opening` writes (`OpeningOutcome::TargetDone`),
//! - sole-Owner caller-program signed `ApproveOnce` confirmations, and
//! - direct `held::hold_for_power` targets (signed `ApproveOnce` single-use basis or
//!   `ApproveAlways` standing Grant, returning raw target output).
//!
//! Rechecks exact caller, place, run ceiling, declaration/pack pins, target power/key, ordinary
//! powers, named/bound versions, reaches, independent Check-in waits, issuer standing, and exact
//! basis at resume and commit. Never falls back from stale `ApproveAlways` to `Once`.

use super::{decl_digest, is_registered_owner_access_key};
use crate::Gate;
use crate::call::hands::opening as hands_opening;
use crate::call::held::{
    self, FrozenActor, HeldAct, ProgramOpeningMeta, ResolvedPowerHold, held_key,
};
use crate::call::nested::opening as nested_opening;
use crate::call::{
    AskedToRead, Flight, FromOuter, Stage, Waits, go_on, here, judge_flight, nested, pins, refuse,
    run_cut, seed_spent, session, spent_proof, unstored,
};
use crate::core_body::part_b::opening_request::OpeningOutcome;
use crate::judge::{self, Judged, ProvedActor};
use crate::life::{ActMove, ActState, GATE_LIFE};
use crate::types::{CallAnswer, CommitPlan, Origin, ReadState, ReceiptEnd, Times};
use crate::verbs::{VerbBody, VerbRow};
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_checkin::{AskId, AskRow, AskTo, ProofKind as CheckinProof, Reply};
use core_decls::grant::{GrantId, Holder};
use core_gate_read::opening::{REQUEST_OPENING, normalize_reach};
use core_people::ProofKind;
use core_rows::store::{Batch, Expected, Marker, RowKey, View};

/// Returns `Some((approved_grant, is_once))` if `held` is a resumed `checkin.request_opening`
/// attached write whose output should be wrapped into [`OpeningOutcome::TargetDone`].
/// Direct `held::hold_for_power` targets (`wrap_opening_outcome == false`) and sole-Owner program
/// holds return `None` so they keep raw target output.
pub(crate) fn attached_opening_outcome_meta(
    read: &ReadState,
    held: &HeldAct,
) -> Option<(Option<GrantId>, bool)> {
    if held.verb == REQUEST_OPENING || held.origin.program_opening_meta().is_some() {
        return None;
    }
    let (ask, _) = core_checkin::read_ask(&read.snapshot, held.ask).ok()?;
    let meta = held::resolve_power_hold(held, &ask)?;
    if !meta.attached || !meta.wrap_opening_outcome || meta.reheld_ordinary {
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
    if !ask.is_power_ask() || !ask.is_program_power_ask() || ask.to != AskTo::OwnProof(ask.asker) {
        return None;
    }
    let settlement = ask.settlement.as_ref()?;
    (settlement.reply == Reply::ApproveOnce).then_some(meta)
}

/// Commit-time GA-2 revalidation for a resumed sole-Owner caller-program `ApproveOnce` hold.
pub(crate) fn verify_program_once_commit(
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    held: &HeldAct,
    ask_id: AskId,
) -> Result<(core_grant::Allowed, Vec<Id>, Batch, Option<Batch>), Refusal> {
    let Some(meta) = program_opening_meta(read, held) else {
        return Err(Refusal::new(
            crate::call::words::OWNER_ACCESS_CHANGED,
            "missing sole-Owner program metadata at commit",
        ));
    };
    if ask_id != held.ask {
        return Err(Refusal::new(
            crate::call::words::OWNER_ACCESS_CHANGED,
            "mismatched sole-Owner program ask id at commit",
        ));
    }
    let (ask, _) = core_checkin::read_ask(&read.snapshot, held.ask)?;
    let Some((_, slot, joined)) = hands_opening::local_slot(&read.snapshot, &ask, held) else {
        return Err(Refusal::new(
            crate::call::words::OWNER_ACCESS_CHANGED,
            "the local program reservation no longer matches",
        ));
    };
    let Some((_, None)) = joined.approval else {
        return Err(Refusal::new(
            crate::call::words::OWNER_ACCESS_CHANGED,
            "the program reservation is not approved once",
        ));
    };
    if !slot.attached {
        return Err(Refusal::new(
            crate::call::words::OWNER_ACCESS_CHANGED,
            "sole-Owner program ApproveOnce requires an attached target",
        ));
    }
    let Some(settlement) = &ask.settlement else {
        return Err(Refusal::new(
            crate::call::words::OWNER_ACCESS_CHANGED,
            "missing program settlement",
        ));
    };
    if settlement.reply != Reply::ApproveOnce
        || settlement.by.as_slice() != [ask.asker]
        || settlement.proof != Some(CheckinProof::HolderKey)
    {
        return Err(Refusal::new(
            crate::call::words::OWNER_ACCESS_CHANGED,
            "invalid program ApproveOnce settlement",
        ));
    }
    nested_opening::verify_sole_live_owner(read, ask.asker, meta.owner_key)?;
    let holder = Holder::person(ask.asker);
    if judged.for_whom != holder || judged.power.holders.as_slice() != [holder] {
        return Err(Refusal::new(
            crate::call::words::OWNER_ACCESS_CHANGED,
            "program holder mismatch at commit",
        ));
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
    let reach = normalize_reach(judged.power.reach);
    let act_power_matches = read
        .folded
        .act_power_descriptor(&read.tables, &judged.verb.name)
        .is_some_and(|d| *d.branch_power() == slot.key || d.legacy_key() == Some(&slot.key));
    if !shape_ok
        || reach != normalize_reach(slot.reach)
        || read.folded.machine.everyone_in() != [core_machine::MachineId(read.machine)]
        || !judged.verb.is_write()
        || matches!(f.row.body, VerbBody::NotHere)
        || !act_power_matches
        || !signed_program_once_yes_stands(read, &ask, held, &judged.verb.name, &slot.key, reach)
    {
        return Err(Refusal::new(
            crate::call::words::OWNER_ACCESS_CHANGED,
            "program reach or machine count changed before commit",
        ));
    }
    if let Some(hold_meta) = held::resolve_power_hold(held, &ask) {
        for (bound_key, bound_ver) in &hold_meta.bound_selection {
            if read.snapshot.get(bound_key).map(|r| r.version()) != Some(*bound_ver) {
                return Err(Refusal::new(
                    crate::call::words::OWNER_ACCESS_CHANGED,
                    "a row bound to the power selection changed while held",
                ));
            }
        }
    }
    let allowed = if matches!(judged.power.grant_basis, core_decls::grant::GrantBasis::Once { ask } if ask == held.ask.0)
    {
        if read.snapshot.seq() < judged.seq {
            return Err(Refusal::new(
                crate::judge::words::READ_STATE_OLDER,
                "the read state is older than the one the act was judged on",
            ));
        }
        crate::judge::copy_may_act(read, &judged.verb)?;
        for (key, version) in &judged.power.bound_selection {
            if read.snapshot.get(key).map(|r| r.version()) != Some(*version) {
                return Err(Refusal::new(
                    crate::words::POWER_ENDED,
                    "a row that selected this act's branch changed before commit",
                ));
            }
        }
        judged.power.allowed.clone()
    } else {
        crate::judge::judge_again(read, judged)?
    };
    let under: Vec<Id> = allowed
        .under
        .iter()
        .filter_map(|u| u.basis.grant())
        .map(|g| g.0)
        .collect();
    let here = core_checkin::Here {
        machine: read.machine,
        copy: read.copy.storage,
        now: read.times.recording,
    };
    let spend = core_checkin::spend(&read.snapshot, held.ask, held.id.0, held.effect, &here)?;
    let mut pins = Batch::new();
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
    for (key, version) in &judged.power.bound_selection {
        pins = pins.expect(key.clone(), Expected::Version(*version));
    }
    Ok((allowed, under, pins, Some(spend)))
}

pub(crate) fn signed_program_once_yes_stands(
    read: &ReadState,
    ask: &AskRow,
    held: &HeldAct,
    verb: &core_base::register::Name,
    key: &core_base::register::Name,
    reach: core_decls::grant::Reach,
) -> bool {
    if !read.folded.rooted {
        return true;
    }
    let Ok(target_digest) = core_gate_bodies::core_body::opening::once_target_digest(
        read,
        &read.snapshot,
        verb,
        held.place,
        &held.input,
    ) else {
        return false;
    };
    let legacy_power = core_grant::judge::setting_key_power(key);
    read.folded
        .once_yes
        .for_ask(&held.ask)
        .is_some_and(|entry| {
            let power_matches = (entry.yes.opening_key.is_none() && entry.yes.power == *key)
                || (entry.yes.opening_key.as_ref() == Some(key)
                    && legacy_power.as_ref() == Some(&entry.yes.power));
            entry.spent_by.is_none()
                && !read.folded.has_batch_pack_once_spent(&entry.act)
                && entry.approver_is_owner
                && entry.approver_step_up
                && entry.approver == ask.asker
                && entry.yes.program
                && entry.yes.held_act == held.id.0
                && entry.yes.effect == held.effect
                && entry.yes.requester == ask.asker
                && entry.yes.verb == *verb
                && power_matches
                && entry.yes.reach == reach
                && entry.yes.target_digest == target_digest
        })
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
    let mut from_outer = FromOuter::of_row(&row.origin);
    let actor = row.actor.thaw();
    let pending_cut = run_cut::read_pending_launch(
        &read.snapshot,
        row.call,
        row.request,
        &row.verb,
        actor.holder(),
    );
    let scoped_cut_lost = matches!(
        from_outer.scope,
        Some(session::RunScope::Work { work, .. })
            if run_cut::prior_cut_for_work(&read.snapshot, core_run::WorkId(work))
                .map_or(true, |p| p.is_some())
    );
    let resume_cut_err = match pending_cut {
        Ok(Some(pending)) => {
            from_outer.launch_cut = Some(pending.cut);
            from_outer.launch_hold_ceiling = Some(pending.hold_ceiling);
            from_outer.original_launch_place = Some(pending.launch_place);
            None
        }
        Ok(None) if scoped_cut_lost => Some(run_cut::run_narrowed()),
        Ok(None) => None,
        Err(r) => Some(r),
    };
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
    if let Some(r) = resume_cut_err {
        return refuse(gate, &flight, None, r, Stage::Judging, times);
    }

    let Some(meta) = held::resolve_power_hold(&row, &ask) else {
        let r = Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "missing power-hold metadata on resumed held act",
        );
        return refuse(gate, &flight, None, r, Stage::Write, times);
    };

    let Some(settlement) = &ask.settlement else {
        let r = Refusal::new(
            core_checkin::words::NOT_A_GO,
            "the ask has no affirmative settlement",
        );
        return refuse(gate, &flight, None, r, Stage::Write, times);
    };
    if !matches!(settlement.reply, Reply::ApproveOnce | Reply::ApproveAlways) {
        let r = Refusal::new(
            core_checkin::words::NOT_A_GO,
            "the ask did not settle with an approval",
        );
        return refuse(gate, &flight, None, r, Stage::Write, times);
    }

    let Some((_, slot, joined)) = hands_opening::local_slot(&read.snapshot, &ask, &row) else {
        let r = Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the local reservation does not match this held act",
        );
        return refuse(gate, &flight, None, r, Stage::Write, times);
    };
    let Some((_, approved_grant)) = joined.approval else {
        let r = Refusal::new(
            core_checkin::words::NOT_A_GO,
            "the local reservation is not approved",
        );
        return refuse(gate, &flight, None, r, Stage::Write, times);
    };

    let ask_is_program = ask.is_program_power_ask() || matches!(ask.to, AskTo::OwnProof(_));
    let program_meta = row.origin.program_opening_meta();
    if program_meta.is_some() != ask_is_program {
        let r = Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the ask program provenance disagrees with its held act",
        );
        return refuse(gate, &flight, None, r, Stage::Write, times);
    }
    if let Some(pmeta) = program_meta {
        let live_proved = match recheck_program_opening(
            read,
            &row,
            &verb,
            &ask,
            &slot,
            settlement,
            approved_grant,
            pmeta,
        ) {
            Ok(proved) => proved,
            Err(r) => return refuse(gate, &flight, None, r, Stage::Write, times),
        };
        if pmeta.direct_only {
            flight.origin = Origin::Host;
            flight.actor = ProvedActor::Person(live_proved);
        }
    } else if let Err(r) = recheck_caller_place_and_decl(read, &row, &verb, &ask) {
        return refuse(gate, &flight, None, r, Stage::Write, times);
    }

    if !meta.attached || row.verb == REQUEST_OPENING {
        if !meta.wrap_opening_outcome && row.verb != REQUEST_OPENING && !verb.entry.decl.is_write()
        {
            return resume_direct_read(
                gate,
                read,
                flight,
                &row,
                &verb,
                &slot,
                &meta,
                settlement.reply,
                approved_grant,
                times,
                asked,
            );
        }
        return resume_key_only(
            gate,
            read,
            flight,
            &row,
            version,
            &slot,
            &meta,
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
        &meta,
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
            "a missing-power held act requires a proved person caller",
        ));
    };
    if proved.person != ask.asker || !read.folded.people.is_in(&proved.person) {
        return Err(Refusal::new(
            core_grant::words::NOT_STANDING,
            "the requester is no longer standing in the vault",
        ));
    }
    if let ProofKind::Key { key, .. } = proved.kind
        && read.folded.people.person_of_key(&key) != Some(proved.person)
    {
        return Err(Refusal::new(
            core_people::words::KEY_NOT_BOUND,
            "the requester's key is no longer bound",
        ));
    }
    let holder = Holder::person(proved.person);
    if row.for_whom.is_some_and(|who| who != holder) {
        return Err(Refusal::new(
            core_checkin::words::OTHER_ACT,
            "the held act must act for the requester alone",
        ));
    }
    if !matches!(row.origin.thaw(), Origin::Host) {
        return Err(Refusal::new(
            core_checkin::words::OTHER_ACT,
            "the held act requires a direct caller origin",
        ));
    }
    if row.place != ask.act.place {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the held act place disagrees with its ask",
        ));
    }
    judge::parent_chain_of(read, &row.place)?;
    if let Some(meta) = row.origin.opening_meta()
        && (verb.owner != meta.owner || decl_digest(read, verb) != meta.decl_digest)
    {
        return Err(Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the verb declaration changed while the act was held",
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
    meta: &ResolvedPowerHold,
    reply: Reply,
    approved_grant: Option<GrantId>,
    clear: Vec<Marker>,
    times: Times,
) -> CallAnswer {
    if reply != Reply::ApproveAlways || slot.attached {
        let r = Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "a keyless standing request completes only under ApproveAlways",
        );
        return refuse(gate, &flight, None, r, Stage::Write, times);
    }
    let Some(grant_id) = approved_grant else {
        let r = Refusal::new(
            core_grant::words::UNKNOWN_GRANT,
            "keyless ApproveAlways is missing its recorded GrantId",
        );
        return refuse(gate, &flight, None, r, Stage::Write, times);
    };
    if meta.legacy_key.is_some() && !is_registered_owner_access_key(read, &slot.key) {
        let r = Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the requested opening key is no longer registered",
        );
        return refuse(gate, &flight, None, r, Stage::Write, times);
    }
    let key_grant_ok = read
        .folded
        .grant
        .standing_of(&Holder::person(slot.requester))
        .into_iter()
        .any(|g| g.id == grant_id)
        && (read.folded.grant.grant(&grant_id).is_some_and(|(g, _)| {
            g.holder == Holder::person(slot.requester)
                && !g.kind.is_delegate()
                && g.powers.contains(&meta.power)
                && matches!(
                    g.giver,
                    core_grant::Giver::Person(giver)
                        if !meta.requires_owner()
                            || core_grant::judge::is_owner(
                                giver,
                                &read.folded.grant,
                                &read.folded.people
                            )
                )
        }) || read
            .folded
            .active_act_power_descriptors(&read.tables)
            .find(|d| *d.branch_power() == meta.power)
            .is_some_and(|desc| {
                let place = row.place;
                let reach = normalize_reach(slot.reach);
                judge::parent_chain_of(read, &place).is_ok_and(|chain| {
                    let query = core_grant::ActPowerQuery {
                        descriptor: &desc,
                        holder: Holder::person(slot.requester),
                        reach: &reach,
                        chain: &chain,
                        route: core_grant::ActPowerRoute::Direct {
                            direct_owner_eligible: false,
                            machine_reach: core_grant::AgentReach::Acts,
                            run_grants: None,
                        },
                        context: core_grant::ActPowerContext::Live {
                            authority_now: read.times.authority,
                            recording_now: read.times.recording,
                            pause_after: &core_decls::setting::Value::Absent,
                            last_use_of: &|id| core_grant::access::last_use_of(&read.snapshot, id),
                        },
                        role_presets: Some(read.verbs.role_presets()),
                    };
                    judge::judge_act_power_with_max_hops(read, &chain, &query)
                        .allowed()
                        .is_some_and(|a| {
                            !a.proposal_only && a.sources.iter().any(|s| s.grant_id() == grant_id)
                        })
                })
            }));
    if !key_grant_ok {
        let r = Refusal::new(
            crate::call::words::OWNER_ACCESS_CHANGED,
            "the Grant recorded for this standing request no longer stands",
        );
        return refuse(gate, &flight, None, r, Stage::Write, times);
    }

    let judged = match judge_flight(gate, read, &flight, false) {
        Ok(j) => j,
        Err(r) => return refuse(gate, &flight, None, r, Stage::Write, times),
    };
    if !bound_rows_stand(read, &flight, row, &judged) {
        return drop_changed_bound_rows(gate, row, times);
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
            "the standing request frame no longer matches the asked effect",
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
                "the reservation changed before standing request completion",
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
    let mut resume_ctx = crate::commit::run_measure::CallContext::for_request(row.request);
    resume_ctx.output_digest = Some(crate::commit::run_measure::output_digest(&output));
    resume_ctx.held_id = Some(row.id);
    resume_ctx.ask_id = Some(row.ask);
    match crate::commit::commit_measured_at(
        gate,
        plan,
        times,
        Some(row.request),
        crate::commit::Said::default(),
        resume_ctx,
    ) {
        Ok(done) => CallAnswer::Done {
            output,
            receipt: done.receipt,
        },
        Err(r) => refuse(gate, &flight, Some(&judged), r, Stage::Write, times),
    }
}

#[allow(clippy::too_many_arguments)]
fn resume_direct_read(
    gate: &mut Gate,
    read: &ReadState,
    flight: Flight,
    row: &HeldAct,
    verb: &VerbRow,
    slot: &crate::kinds::opening::Binding,
    meta: &ResolvedPowerHold,
    reply: Reply,
    approved_grant: Option<GrantId>,
    times: Times,
    asked: &mut Vec<AskedToRead>,
) -> CallAnswer {
    if reply != Reply::ApproveAlways || slot.attached {
        let r = Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "a standing read permission hold completes only under ApproveAlways",
        );
        return refuse(gate, &flight, None, r, Stage::Write, times);
    }
    let target_matches = verb.entry.decl.power == meta.power
        || read
            .folded
            .act_power_descriptor(&read.tables, &verb.entry.decl.name)
            .is_some_and(|d| *d.branch_power() == meta.power);
    if !target_matches || matches!(verb.body, VerbBody::NotHere) {
        let r = Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the held read verb no longer pairs with the approved power",
        );
        return refuse(gate, &flight, None, r, Stage::Write, times);
    }
    for (bound_key, bound_ver) in &meta.bound_selection {
        if read.snapshot.get(bound_key).map(|r| r.version()) != Some(*bound_ver) {
            let r = Refusal::new(
                crate::call::words::OWNER_ACCESS_CHANGED,
                "a row bound to the power selection changed while held",
            );
            return refuse(gate, &flight, None, r, Stage::Write, times);
        }
    }
    let judged = match judge_flight(gate, read, &flight, false) {
        Ok(j) => j,
        Err(r) => {
            let r = if r.word == core_grant::words::MISSING_POWER {
                Refusal::new(
                    crate::call::words::OWNER_ACCESS_CHANGED,
                    "the Grant approved by ApproveAlways no longer stands",
                )
            } else {
                r
            };
            return refuse(gate, &flight, None, r, Stage::Write, times);
        }
    };
    if let Err(r) = held::power::verify_direct_always_grant(read, &judged, approved_grant) {
        return refuse(gate, &flight, Some(&judged), r, Stage::Write, times);
    }
    if let Err(r) = GATE_LIFE.go(ActState::Held, ActMove::Resume, ActState::Go) {
        return unstored(r);
    }
    go_on(gate, flight, times, asked)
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
    meta: &ResolvedPowerHold,
    settlement: &core_checkin::ask::Settlement,
    approved_grant: Option<GrantId>,
    times: Times,
    asked: &mut Vec<AskedToRead>,
) -> CallAnswer {
    let target_matches = verb.entry.decl.power == meta.power
        || read
            .folded
            .act_power_descriptor(&read.tables, &verb.entry.decl.name)
            .is_some_and(|d| {
                *d.branch_power() == meta.power
                    || meta
                        .legacy_key
                        .as_ref()
                        .is_some_and(|k| d.legacy_key() == Some(k))
            });
    if !verb.entry.decl.is_write() || matches!(verb.body, VerbBody::NotHere) || !target_matches {
        let r = Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the attached target verb no longer pairs with the approved power",
        );
        return refuse(gate, &flight, None, r, Stage::Write, times);
    }

    // Reject stale selection branches whose bound rows changed while held.
    for (bound_key, bound_ver) in &meta.bound_selection {
        if read.snapshot.get(bound_key).map(|r| r.version()) != Some(*bound_ver) {
            let r = Refusal::new(
                crate::call::words::OWNER_ACCESS_CHANGED,
                "a row bound to the power selection changed while held",
            );
            return refuse(gate, &flight, None, r, Stage::Write, times);
        }
    }

    // Revalidate ordinary powers (or verified direct Once basis), effective place, audience,
    // money, AND ordinary Check-in wait rules.
    let judged = match judge_flight(gate, read, &flight, true) {
        Ok(j) => j,
        Err(r) => {
            let r = if settlement.reply == Reply::ApproveAlways
                && r.word == core_grant::words::MISSING_POWER
            {
                Refusal::new(
                    crate::call::words::OWNER_ACCESS_CHANGED,
                    "the Grant approved by ApproveAlways no longer stands",
                )
            } else {
                r
            };
            return refuse(gate, &flight, None, r, Stage::Write, times);
        }
    };
    if !bound_rows_stand(read, &flight, row, &judged) {
        return drop_changed_bound_rows(gate, row, times);
    }
    if judged.input.place != row.place
        || normalize_reach(judged.power.reach) != normalize_reach(slot.reach)
    {
        let r = Refusal::new(
            core_checkin::words::OTHER_EFFECT,
            "the attached target effective place no longer matches the approved ask",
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

    // Verify exact live standing basis before executing anything (no stale always-to-once fallback!).
    if row.origin.program_opening_meta().is_some() {
        if settlement.reply != Reply::ApproveOnce || approved_grant.is_some() {
            let r = Refusal::new(
                crate::call::words::OWNER_ACCESS_CHANGED,
                "program opening resume requires ApproveOnce without a Grant",
            );
            return refuse(gate, &flight, Some(&judged), r, Stage::Write, times);
        }
    } else {
        match settlement.reply {
            Reply::ApproveAlways => {
                if let Err(r) =
                    held::power::verify_direct_always_grant(read, &judged, approved_grant)
                {
                    return refuse(gate, &flight, Some(&judged), r, Stage::Write, times);
                }
            }
            Reply::ApproveOnce => {
                if approved_grant.is_some() {
                    let r = Refusal::new(
                        crate::call::words::OWNER_ACCESS_CHANGED,
                        "ApproveOnce cannot carry a standing GrantId",
                    );
                    return refuse(gate, &flight, Some(&judged), r, Stage::Write, times);
                }
            }
            _ => {
                let r = Refusal::new(
                    core_checkin::words::NOT_A_GO,
                    "the ask did not settle with an approval",
                );
                return refuse(gate, &flight, Some(&judged), r, Stage::Write, times);
            }
        }
    }

    // An approval covers this held act's independent ordinary Check-in wait ONLY when Check-in
    // judges that the exact settlement (treated as a one-time go, never `StopAsking`) settles
    // that ordinary wait on a rung 0 that already reaches the answerer (no early Owner bypass of
    // an independent guard on resume).
    if let Waits::Ask { plan, ladder } = &judged.wait {
        let mut live_holders: std::collections::BTreeSet<core_people::PersonId> =
            core_grant::owners(&read.folded.grant, &read.folded.people)
                .into_iter()
                .collect();
        if !meta.requires_owner() {
            for &auth in &settlement.by {
                if read.folded.people.is_in(&auth) {
                    live_holders.insert(auth);
                }
            }
        }
        if !core_checkin::ask::settlement_would_settle_reached_ordinary_go(
            plan,
            ladder,
            ask.asker,
            &ask.never_answers,
            settlement,
            &live_holders,
        ) {
            let r = Refusal::new(
                core_checkin::words::OTHER_ACT,
                "a missing-power approval does not satisfy an independent Check-in wait",
            );
            return refuse(gate, &flight, Some(&judged), r, Stage::Write, times);
        }
    }

    if let Err(r) = nested::port_door_again(gate, read, &flight.origin, &flight.row.owner) {
        return refuse(gate, &flight, Some(&judged), r, Stage::Judging, times);
    }

    if let Err(r) = GATE_LIFE.go(ActState::Held, ActMove::Resume, ActState::Go) {
        return unstored(r);
    }
    go_on(gate, flight, times, asked)
}

fn bound_rows_stand(read: &ReadState, flight: &Flight, row: &HeldAct, judged: &Judged) -> bool {
    if !row.origin.rows_stand(&read.snapshot) {
        return false;
    }
    let active_cut = run_cut::cut_for(read, flight).ok().flatten();
    let caller_view = run_cut::apply_sight(
        judged.callers_view(read, flight.from_outer.by_pack.as_ref()),
        active_cut.as_ref(),
    );
    let callee_view = run_cut::apply_sight(judged.view(read), active_cut.as_ref());
    row.origin.named_rows_stand(&caller_view, &callee_view)
}

fn drop_changed_bound_rows(gate: &mut Gate, row: &HeldAct, times: Times) -> CallAnswer {
    let refusal = nested::bound_row_changed();
    match crate::call::drop_held_clearing(gate, row.id, refusal.word.clone(), Vec::new(), times) {
        Ok(receipt) => CallAnswer::Refused {
            refusal,
            receipt: Some(receipt),
        },
        Err(r) => unstored(r),
    }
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
    if !ask.is_program_power_ask() || ask.to != AskTo::OwnProof(ask.asker) {
        return Err(Refusal::new(
            core_checkin::words::PROOF_NOT_ACCEPTED,
            "the ask is not a valid sole-Owner program OwnProof ask",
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
    } else if !matches!(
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
    Ok(live_proved)
}
