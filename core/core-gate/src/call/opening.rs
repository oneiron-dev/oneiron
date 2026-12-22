//! Opening request preparation and single-hold commit (`checkin.request_opening`).
//!
//! Exposes [`hold_opening`] for both direct `checkin.request_opening` calls and the follow-on
//! genuine sole-Owner caller-program path (never inferring program status from a generic carried
//! actor).

pub(crate) mod answer;
pub(crate) mod resume;

use super::held::{self, CalleeSight, FrozenActor, FrozenOrigin, HeldAct, held_key};
use super::{Flight, FromOuter, Stage, Waits, hands, hooks, owner_access, refuse};
use crate::Gate;
use crate::commit;
use crate::core_body::part_a::pack::opening_control;
use crate::core_body::part_b::opening_request::words as req_words;
use crate::judge::{self, Judged, ProvedActor};
use crate::kinds::KIND_HELD;
use crate::life::{ActMove, ActState, GATE_LIFE};
use crate::types::{CallAnswer, CallReq, CommitPlan, Origin, ReadState, ReceiptEnd, Times};
use crate::verbs::{VerbBody, VerbRow};
use core_base::fingerprint::{Fingerprinter, Id};
use core_base::register::{Name, Refusal};
use core_checkin::Asker;
use core_decls::grant::{Holder, Reach, owner_open_key};
use core_decls::setting::{SetBy, Value};
use core_gate_read::opening::{
    OpeningRequest, OpeningSource, PURPOSE_OPENING_FRAME, REQUEST_OPENING, normalize_reach,
};
use core_pack::CORE;
use core_pack_api::ActInput;
use core_people::{PersonId, PersonKind, Presented, ProofKind};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Draft, Expected, View};
use std::collections::BTreeSet;

/// Private Check-in reach tag marking a verified sole-Owner caller-program opening ask.
pub(crate) const PROGRAM_TAG: Name = Name::new("checkin.opening_program");

/// Extra trusted provenance frozen on a sole-Owner caller-program opening hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ProgramHoldMeta {
    pub(crate) owner_key: core_secret::PublicKey,
    pub(crate) direct_only: bool,
}

/// Trusted Gate-level parameters for [`hold_opening`].
///
/// `program` MUST ONLY be `true` when constructed by a verified sole-Owner caller-program path;
/// never infer it from a generic carried actor.
pub(crate) struct OpeningHold {
    pub(crate) requester: PersonId,
    pub(crate) key: Name,
    pub(crate) reach: Reach,
    pub(crate) reason: Option<String>,
    pub(crate) source: OpeningSource,
    pub(crate) program: bool,
    pub(crate) attached: bool,
    pub(crate) independent_wait: bool,
    pub(crate) program_meta: Option<ProgramHoldMeta>,
}

/// Computes a deterministic declaration identity digest for `row` (combining owner, verb
/// declaration bytes, and pack pin hash in force when pack-owned).
pub(crate) fn decl_digest(read: &ReadState, row: &VerbRow) -> Id {
    let mut fp = Fingerprinter::new(PURPOSE_OPENING_FRAME);
    fp.part(b"opening.decl.v1");
    fp.part(row.owner.as_str().as_bytes());
    let decl_bytes = postcard::to_allocvec(&row.entry.decl).expect("VerbDecl encodes");
    fp.part(&decl_bytes);
    if row.owner != CORE {
        let pin = read.tables.pins.iter().find(|p| p.name == row.owner);
        fp.flag(pin.is_some());
        if let Some(pin) = pin {
            let pin_bytes = postcard::to_allocvec(&pin.hash).expect("ContentHash encodes");
            fp.part(&pin_bytes);
        }
    }
    fp.finish()
}

/// Derives trusted CK-2 lineage and fork exclusions plus known Run id from Run's `run.spawn`
/// table alone (never from caller arguments). Excludes agent ancestors, agent siblings, and all
/// spawned descendants/forks of `requester`, while never excluding a Human Owner who started an
/// agent.
pub(crate) fn run_lineage_and_forks(
    view: &dyn View,
    people: &core_people::PeoplePart,
    requester: PersonId,
) -> (BTreeSet<Id>, Option<Id>, Option<Id>) {
    let mut lineage = BTreeSet::new();
    let mut run = None;
    let mut fork = None;

    let mut root = requester.0;
    while let Some(spawn) = core_run::read_spawn_parent(view, root) {
        run.get_or_insert(spawn.work.0);
        if people.kind(&PersonId(spawn.parent)) == Some(PersonKind::Agent) {
            fork.get_or_insert(requester.0);
            if spawn.parent == root || !lineage.insert(spawn.parent) {
                break;
            }
            root = spawn.parent;
        } else {
            break;
        }
    }

    let spawns: Vec<core_run::SpawnParent> = view
        .scan(&core_run::TABLE_SPAWN, &[])
        .into_iter()
        .filter_map(|(_, row)| row.read_in_form::<core_run::SpawnParent>().ok())
        .collect();

    let mut seeds = lineage.clone();
    seeds.insert(requester.0);
    seeds.insert(root);
    loop {
        let mut added = false;
        for spawn in &spawns {
            if seeds.contains(&spawn.parent) && seeds.insert(spawn.agent) {
                if spawn.agent != requester.0 {
                    lineage.insert(spawn.agent);
                }
                run.get_or_insert(spawn.work.0);
                added = true;
            }
        }
        if !added {
            break;
        }
    }

    (lineage, run, fork)
}

/// Releases the local `gate.opening` reservation for `held` if one currently matches it.
pub(crate) fn release_if_held(view: &dyn View, held: &HeldAct) -> Batch {
    let Ok((ask, _)) = core_checkin::read_ask(view, held.ask) else {
        return Batch::new();
    };
    if !core_checkin::ask::opening::is_opening(&ask) {
        return Batch::new();
    }
    let Some((_, slot, _)) = hands::opening::local_slot(view, &ask, held) else {
        return Batch::new();
    };
    crate::kinds::opening::release(view, &slot).unwrap_or_default()
}

/// Entry point for direct `checkin.request_opening` calls from `call::to_the_end`.
pub(crate) fn request_opening(
    gate: &mut Gate,
    read: &ReadState,
    f: Flight,
    times: Times,
) -> CallAnswer {
    let requester = match direct_self_person(read, &f) {
        Ok(person) => person,
        Err(r) => return refuse(gate, &f, None, r, Stage::Judging, times),
    };
    if let Err(r) = judge::copy_may_act(read, &f.row.entry.decl) {
        return refuse(gate, &f, None, r, Stage::Judging, times);
    }
    let outer_frame = match decode_canonical_act_input(&f.input) {
        Ok(frame) => frame,
        Err(r) => return refuse(gate, &f, None, r, Stage::Judging, times),
    };
    if !outer_frame.binds.is_empty() {
        let r = Refusal::new(
            core_pack_api::words::INPUT_FRAME,
            "checkin.request_opening binds no rows directly; put binds on the attached target frame",
        );
        return refuse(gate, &f, None, r, Stage::Judging, times);
    }
    let request = match decode_canonical_opening_request(&outer_frame.args) {
        Ok(req) => req,
        Err(r) => return refuse(gate, &f, None, r, Stage::Judging, times),
    };
    if !is_registered_owner_access_key(read, &request.key) {
        let r = Refusal::new(
            req_words::OPENING_KEY_INVALID,
            format!(
                "{} is not a registered vault-level risky Owner-access Setting key",
                request.key
            ),
        );
        return refuse(gate, &f, None, r, Stage::Judging, times);
    }

    let outer_judged = match super::judge_flight(gate, read, &f, false) {
        Ok(j) => j,
        Err(r) => return refuse(gate, &f, None, r, Stage::Judging, times),
    };
    let outer_place = outer_judged.input.place;

    match request.target {
        None => request_key_only(
            gate,
            read,
            f,
            outer_judged,
            requester,
            request.key,
            request.requester_reason,
            outer_place,
            times,
        ),
        Some(target) => request_attached(
            gate,
            read,
            f,
            outer_judged,
            requester,
            request.key,
            request.requester_reason,
            target,
            outer_place,
            times,
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn request_key_only(
    gate: &mut Gate,
    read: &ReadState,
    f: Flight,
    outer_judged: Judged,
    requester: PersonId,
    key: Name,
    requester_reason: String,
    place: core_rows::scope::Place,
    times: Times,
) -> CallAnswer {
    let reach = normalize_reach(Reach::At(place));
    if owner_access::is_already_open(read, requester, &key, &place, &reach) {
        let r = Refusal::new(
            req_words::OPENING_ALREADY_OPEN,
            format!("{key} is already open for this caller at this reach"),
        );
        return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times);
    }
    // Store requester_reason ONLY in gate.opening, never duplicated in HeldAct.input.
    let scrubbed_req = OpeningRequest {
        key: key.clone(),
        requester_reason: String::new(),
        target: None,
    };
    let scrubbed_input = ActInput {
        args: postcard::to_allocvec(&scrubbed_req).expect("OpeningRequest encodes"),
        ..ActInput::default()
    }
    .encode();
    let held_flight = Flight {
        input: scrubbed_input,
        place,
        ..f
    };
    let hold = OpeningHold {
        requester,
        key,
        reach,
        reason: Some(requester_reason),
        source: OpeningSource::Direct,
        program: false,
        attached: false,
        independent_wait: false,
        program_meta: None,
    };
    hold_opening(gate, read, &held_flight, &outer_judged, &hold, times)
}

#[allow(clippy::too_many_arguments)]
fn request_attached(
    gate: &mut Gate,
    read: &ReadState,
    f: Flight,
    outer_judged: Judged,
    requester: PersonId,
    key: Name,
    requester_reason: String,
    target: core_gate_read::opening::OpeningTarget,
    outer_place: core_rows::scope::Place,
    times: Times,
) -> CallAnswer {
    if let Err(r) = decode_canonical_act_input(&target.frame) {
        return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times);
    }
    let Some(target_row) = read.verbs.get(&target.verb).cloned() else {
        let r = Refusal::new(
            req_words::OPENING_INVALID_TARGET,
            format!("the attached target verb {} is not registered", target.verb),
        );
        return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times);
    };
    if target.verb == REQUEST_OPENING
        || !target_row.entry.decl.is_write()
        || matches!(target_row.body, VerbBody::NotHere)
    {
        let r = Refusal::new(
            req_words::OPENING_INVALID_TARGET,
            format!("{} is not an attachable local write verb", target.verb),
        );
        return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times);
    }
    if opening_control(&read.tables, &target_row.entry.decl).as_ref() != Some(&key) {
        let r = Refusal::new(
            req_words::OPENING_INVALID_TARGET,
            format!("{} does not pair with opening key {key}", target.verb),
        );
        return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times);
    }
    if matches!(&target_row.body, VerbBody::Core(_))
        && hands::route_of(&target.verb, read.folded.rooted).is_some_and(hands::carries_a_value)
    {
        let r = Refusal::new(
            super::words::VALUE_NEVER_HELD,
            format!(
                "{} carries a secret value in its input and cannot be held in an opening request",
                target.verb
            ),
        );
        return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times);
    }
    if let Err(r) = super::callers_admit(&target_row.entry.decl, &target_row.owner, &f.origin) {
        return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times);
    }

    let target_req_for_digest = CallReq {
        call: f.call,
        verb: target.verb.clone(),
        input: target.frame.clone(),
        presented: Presented::OneMachine,
        for_whom: f.for_whom,
        place: outer_place,
    };
    let unwrapped_request = commit::request_digest(&target_req_for_digest, &f.actor.holder());

    // Validate target frame place before judging/hooks so already-open keys fail without probing.
    let pre_input = match judge::read_input(&target_row.entry.decl, &target_req_for_digest) {
        Ok(inp) => inp,
        Err(r) => return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times),
    };
    if let Err(r) = judge::parent_chain_of(read, &pre_input.place) {
        return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times);
    }
    let pre_reach = normalize_reach(Reach::At(pre_input.place));
    if owner_access::is_already_open(read, requester, &key, &pre_input.place, &pre_reach) {
        let r = Refusal::new(
            req_words::OPENING_ALREADY_OPEN,
            format!("{key} is already open for this caller at this reach"),
        );
        return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times);
    }

    let mut target_flight = Flight {
        call: f.call,
        row: target_row,
        origin: f.origin.clone(),
        actor: f.actor.clone(),
        request: f.request,
        input: target.frame,
        place: outer_place,
        for_whom: f.for_whom,
        resumed: None,
        hold: None,
        clear: Vec::new(),
        waited: None,
        notes: Vec::new(),
        from_outer: FromOuter {
            unwrapped_request: Some(unwrapped_request),
            ..FromOuter::default()
        },
        heard: None,
        hooks_floor: None,
    };

    let mut target_judged = match super::judge_flight(gate, read, &target_flight, false) {
        Ok(j) => j,
        Err(r) => return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times),
    };

    let active_cut = match super::run_cut::cut_for(read, &target_flight) {
        Ok(active) => active,
        Err(r) => return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times),
    };
    let mut notes = Vec::new();
    let hooked = hooks::before(
        gate,
        read,
        &mut target_flight,
        &mut target_judged,
        active_cut.as_ref(),
        &mut notes,
    );
    target_flight.notes = notes;
    if let Err(r) = hooked {
        return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times);
    }
    if let Err(r) = decode_canonical_act_input(&target_flight.input) {
        return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times);
    }
    if let VerbBody::Pack(body) = &target_flight.row.body
        && !body.reads_input(&target_judged.verb.name, &target_flight.input)
    {
        let r = Refusal::new(
            crate::words::INPUT_UNREADABLE,
            format!(
                "the pack of {} cannot read this frame as the verb's input form; nothing of it is held",
                target_judged.verb.name
            ),
        );
        return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times);
    }
    if let Some(r) = super::refused_for_a_packs_input(read, &target_flight) {
        return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times);
    }

    // Revalidate K and effective place after any hook rewrite.
    let eff_place = target_judged.input.place;
    let eff_reach = normalize_reach(Reach::At(eff_place));
    if opening_control(&read.tables, &target_judged.verb).as_ref() != Some(&key) {
        let r = Refusal::new(
            req_words::OPENING_INVALID_TARGET,
            format!(
                "{} does not pair with opening key {key}",
                target_judged.verb.name
            ),
        );
        return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times);
    }
    if owner_access::is_already_open(read, requester, &key, &eff_place, &eff_reach) {
        let r = Refusal::new(
            req_words::OPENING_ALREADY_OPEN,
            format!("{key} is already open for this caller at this reach"),
        );
        return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times);
    }

    // Evaluate independent Check-in wait facts without running target side effects.
    let target_wait = match independent_wait_of(gate, read, &target_flight, &target_judged) {
        Ok(w) => w,
        Err(r) => return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times),
    };
    target_flight.place = eff_place;

    let hold = OpeningHold {
        requester,
        key,
        reach: eff_reach,
        reason: Some(requester_reason),
        source: OpeningSource::Direct,
        program: false,
        attached: true,
        independent_wait: matches!(target_wait, Waits::Ask { .. }),
        program_meta: None,
    };
    hold_opening(gate, read, &target_flight, &target_judged, &hold, times)
}

/// Joins reservation (`kinds::opening::reserve`), one tagged opening ask shared across eligible
/// Owners (`core_checkin::ask::opening::open`), `HeldAct`, receipt, `KeptCall` at `Held`, and owed
/// notice in ONE atomic commit.
///
/// Exposed for both direct `checkin.request_opening` and the genuine sole-Owner caller-program
/// path in the follow-on row.
pub(crate) fn hold_opening(
    gate: &mut Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    hold: &OpeningHold,
    times: Times,
) -> CallAnswer {
    if let Err(r) = GATE_LIFE.go(ActState::Called, ActMove::ProveAndJudge, ActState::Held) {
        return CallAnswer::Refused {
            refusal: r,
            receipt: None,
        };
    }
    let facts = match super::act_facts(gate, read, f, judged) {
        Ok(facts) => facts,
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Judging, times),
    };
    let by_pack = f.from_outer.by_pack.as_ref();
    let core_verb_by_no_pack = judged.owner == CORE && by_pack.is_none();
    let callees_view = judged.view(read);
    let callee =
        held::callee_of(gate, &judged.owner, by_pack).map(|(pack, nameable, others_refused)| {
            CalleeSight {
                pack,
                nameable,
                others_refused,
                view: &callees_view,
            }
        });
    let program_outer = match hold.source {
        OpeningSource::Direct => None,
        OpeningSource::Program { outer } if hold.program => Some(outer),
        OpeningSource::Program { .. } => {
            let r = Refusal::new(
                core_checkin::words::OWNER_ONLY,
                "program opening source requires verified sole-Owner program provenance",
            );
            return refuse(gate, f, Some(judged), r, Stage::Judging, times);
        }
    };
    let origin = match FrozenOrigin::freeze(&f.origin).calling(by_pack).naming(
        &f.input,
        &judged.callers_view(read, by_pack),
        core_verb_by_no_pack,
        callee,
    ) {
        Ok(origin) => origin.scoped(super::session::kept(gate, f)).with_opening(
            judged.owner.clone(),
            decl_digest(read, &f.row),
            hold.independent_wait,
            program_outer,
        ),
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Judging, times),
    };
    let origin = match (program_outer, hold.program_meta) {
        (Some(outer), Some(meta)) if hold.program => {
            origin.with_program_opening(outer, meta.owner_key, meta.direct_only)
        }
        (None, None) if !hold.program => origin,
        _ => {
            let r = Refusal::new(
                core_checkin::words::OWNER_ONLY,
                "program opening metadata disagrees with program provenance",
            );
            return refuse(gate, f, Some(judged), r, Stage::Judging, times);
        }
    };
    if let Some(r) = super::refused_for_a_packs_input(read, f) {
        return refuse(gate, f, Some(judged), r, Stage::Judging, times);
    }

    let Some(requester_kind) = read.folded.people.kind(&hold.requester) else {
        let r = Refusal::new(
            req_words::OPENING_CALLER_INELIGIBLE,
            "the opening requester is not in the vault",
        );
        return refuse(gate, f, Some(judged), r, Stage::Judging, times);
    };
    let (lineage, run, fork) =
        run_lineage_and_forks(&read.snapshot, &read.folded.people, hold.requester);
    let asker = Asker {
        person: hold.requester,
        kind: requester_kind,
        lineage,
        run,
        fork,
        pack: None,
        slot: None,
        longer_wait_ms: None,
        cutoff: None,
    };
    let owners = core_grant::owners(&read.folded.grant, &read.folded.people);
    let (ask, ask_batch) = match core_checkin::ask::opening::open(
        &read.snapshot,
        &facts.act,
        &asker,
        &owners,
        hold.program,
        &super::here(gate, times),
    ) {
        Ok(opened) => opened,
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Judging, times),
    };

    let reach = normalize_reach(hold.reach);
    let slot = crate::kinds::opening::Binding {
        requester: hold.requester,
        key: hold.key.clone(),
        reach,
        ask: ask.id,
        held: facts.held,
        request: f.request,
        attached: hold.attached,
    };
    let reask_ms = if hold.program {
        Some(0)
    } else {
        reask_ms_in_force(read)
    };
    let reserve_batch = match crate::kinds::opening::reserve(
        &read.snapshot,
        &slot,
        judged.input.place,
        hold.reason.as_deref(),
        times.authority,
        reask_ms,
    ) {
        Ok(batch) => batch,
        Err(crate::kinds::opening::Error::Occupied) => {
            let r = Refusal::new(
                req_words::OPENING_REQUEST_WAITS,
                format!(
                    "an opening request for {} at {:?} is already waiting",
                    hold.key, reach
                ),
            );
            return refuse(gate, f, Some(judged), r, Stage::Judging, times);
        }
        Err(crate::kinds::opening::Error::TooSoon) => {
            let why = match next_ask_moment_after_denial(
                &read.snapshot,
                &slot,
                judged.input.place,
                reask_ms,
            ) {
                Some(next) => format!(
                    "an opening request for {} was recently denied; you may ask again from Moment({})",
                    hold.key, next.0
                ),
                None => format!(
                    "an opening request for {} was recently denied and cannot be asked again while checkin.opening_reask_ms blocks re-asking",
                    hold.key
                ),
            };
            let r = Refusal::new(req_words::OPENING_ASKED_TOO_SOON, why);
            return refuse(gate, f, Some(judged), r, Stage::Judging, times);
        }
        Err(_) => {
            let r = Refusal::new(
                req_words::OPENING_INVALID_TARGET,
                "the opening reservation could not be created",
            );
            return refuse(gate, f, Some(judged), r, Stage::Judging, times);
        }
    };

    let actor = match (program_outer, hold.program_meta) {
        // Never freeze owner_grade on a caller-program opening hold.
        (Some(outer), Some(_)) => FrozenActor::Carried {
            outer,
            chain: vec![Holder::person(hold.requester)],
        },
        _ => FrozenActor::freeze(&f.actor),
    };
    let row = HeldAct {
        id: facts.held,
        call: f.call,
        verb: judged.verb.name.clone(),
        input: f.input.clone(),
        place: judged.input.place,
        actor,
        for_whom: f.for_whom,
        origin,
        request: f.request,
        effect: facts.act.effect,
        ask: ask.id,
        under: judged.under(),
        reaches: ask.act.reaches.iter().cloned().collect(),
        seq: judged.seq,
    };
    let key = held_key(&row.id);
    let batch = super::give_back(gate, f, times)
        .and(reserve_batch)
        .and(ask_batch)
        .expect(key.clone(), Expected::Absent)
        .put(Draft::of(key, KIND_HELD, judged.input.place, &row));
    let plan = CommitPlan {
        header: f.header(judged.input.place, judged.under()),
        end: ReceiptEnd::Held,
        word: None,
        batch,
        arrived: Vec::new(),
        acts: Vec::new(),
        clear: Vec::new(),
        keep_answer: None,
    };
    match crate::commit::commit_made_with_at(
        gate,
        plan,
        times,
        Some(f.request),
        super::made_with::kept(&read.snapshot, f).into(),
    ) {
        Ok(done) => CallAnswer::Held {
            held: row.id,
            receipt: done.receipt,
        },
        Err(r) => CallAnswer::Refused {
            refusal: r,
            receipt: None,
        },
    }
}

pub(crate) fn independent_wait_of(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
) -> Result<Waits, Refusal> {
    let facts = super::act_facts(gate, read, f, judged)?;
    let model = gate
        .ports
        .sure_model
        .as_deref()
        .filter(|_| judge::reads_a_model(read, &facts, &judged.power));
    let answer = model.map(|m| m.answer(&super::sureness_question(&facts.act, &facts.actor)));
    judge::does_it_wait_paying(read, &facts, &judged.power, answer.as_ref(), None)
}

fn direct_self_person(read: &ReadState, f: &Flight) -> Result<PersonId, Refusal> {
    let denied = || {
        Refusal::new(
            req_words::OPENING_CALLER_INELIGIBLE,
            "checkin.request_opening requires a live direct human or agent calling for itself",
        )
    };
    if !matches!(f.origin, Origin::Host) {
        return Err(denied());
    }
    let ProvedActor::Person(proved) = &f.actor else {
        return Err(denied());
    };
    let people = &read.folded.people;
    if !people.is_in(&proved.person)
        || !matches!(
            people.kind(&proved.person),
            Some(PersonKind::Human | PersonKind::Agent)
        )
    {
        return Err(denied());
    }
    if let ProofKind::Key { key, .. } = proved.kind
        && people.person_of_key(&key) != Some(proved.person)
    {
        return Err(denied());
    }
    let holder = Holder::person(proved.person);
    if f.for_whom.is_some_and(|who| who != holder) {
        return Err(denied());
    }
    Ok(proved.person)
}

pub(crate) fn decode_canonical_act_input(bytes: &[u8]) -> Result<ActInput, Refusal> {
    let invalid = || {
        Refusal::new(
            core_gate_read::words::INPUT_UNREADABLE,
            "the opening frame is not a canonical ActInput encoding",
        )
    };
    let (frame, rest) = postcard::take_from_bytes::<ActInput>(bytes).map_err(|_| invalid())?;
    if !rest.is_empty() || frame.encode() != bytes {
        return Err(invalid());
    }
    Ok(frame)
}

fn decode_canonical_opening_request(args: &[u8]) -> Result<OpeningRequest, Refusal> {
    let invalid = || {
        Refusal::new(
            core_gate_read::words::INPUT_UNREADABLE,
            "the opening request arguments are not a canonical OpeningRequest encoding",
        )
    };
    let (request, rest) =
        postcard::take_from_bytes::<OpeningRequest>(args).map_err(|_| invalid())?;
    if !rest.is_empty() || postcard::to_allocvec(&request).ok().as_deref() != Some(args) {
        return Err(invalid());
    }
    Ok(request)
}

pub(crate) fn is_registered_owner_access_key(read: &ReadState, key: &Name) -> bool {
    let Some((first, after)) = key.as_str().split_once('.') else {
        return false;
    };
    let Some(rest) = after.strip_prefix("owner_open.") else {
        return false;
    };
    if first.is_empty()
        || rest.is_empty()
        || owner_open_key(&format!("{first}.{rest}")).as_ref() != Some(key)
        || core_grant::judge::setting_key_power(key).is_none()
    {
        return false;
    }
    let Some(decl) = read.tables.keys.get(key) else {
        return false;
    };
    owner_access::is_valid_owner_open_decl(decl)
        && judge::mark_of_key(read, key).ok() == Some(SetBy::Risky)
}

fn reask_ms_in_force(read: &ReadState) -> Option<i64> {
    let in_force = core_setting::value_in_force(
        &read.snapshot,
        &read.tables.keys,
        &core_checkin::keys::OPENING_REASK_MS,
        &core_setting::ReadAt::vault(),
    )
    .ok()?;
    match in_force.value {
        Value::Int(ms) => Some(ms),
        _ => None,
    }
}

/// Recovers the earliest authority moment from which the requester may ask again after a denial
/// recorded in `gate.opening`, using only the public `kinds::opening::reserve` API.
fn next_ask_moment_after_denial(
    view: &dyn View,
    slot: &crate::kinds::opening::Binding,
    place: core_rows::scope::Place,
    reask_ms: Option<i64>,
) -> Option<Moment> {
    let delay = reask_ms.and_then(|ms| u64::try_from(ms).ok())?;
    let mut lo = 0u64;
    let mut hi = u64::MAX;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if crate::kinds::opening::reserve(view, slot, place, None, Moment(mid), Some(0)).is_ok() {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    lo.checked_add(delay).map(Moment)
}

/// Appends pending sole-Owner caller-program `OwnProof` opening asks to a direct `checkin.open_asks`
/// response for that same sole live Owner (which `hands::opening::seen` omits because `ask.asker == owner`).
pub(crate) fn include_program_open_asks(
    read: &ReadState,
    judged: &Judged,
    f: &Flight,
    out: &mut super::BodyOut,
) {
    use crate::core_body::part_b::checkin::{NamedRowShown, OpenAskSeen};
    use core_checkin::{AskState, AskTo, ProofKind as CheckinProof};
    use core_gate_read::opening::OpeningChoice;

    if !matches!(f.origin, Origin::Host) {
        return;
    }
    let ProvedActor::Person(proved) = &judged.actor else {
        return;
    };
    let owner = proved.person;
    let holder = Holder::person(owner);
    if judged.for_whom != holder
        || judged.power.holders.as_slice() != [holder]
        || !judge::proved_owner(read, &judged.actor)
    {
        return;
    }
    let owners = core_grant::owners(&read.folded.grant, &read.folded.people);
    if owners.as_slice() != [owner] {
        return;
    }
    let Ok(mut seen) = postcard::from_bytes::<Vec<OpenAskSeen>>(&out.output) else {
        return;
    };
    let view = judged.view(read);
    let mut added = false;
    for open in core_checkin::open_asks(&view, owner) {
        if seen.iter().any(|existing| existing.ask == open.id) || open.handover {
            continue;
        }
        let Ok((ask, _)) = core_checkin::read_ask(&read.snapshot, open.id) else {
            continue;
        };
        if !core_checkin::ask::opening::is_opening(&ask)
            || ask.is_handover()
            || !ask.act.reaches.contains(&PROGRAM_TAG)
            || ask.to != AskTo::OwnProof(owner)
            || ask.asker != owner
            || ask.decides_on != read.machine
            || ask.state == AskState::HeldByObjection
            || !ask.reached().contains(&owner)
        {
            continue;
        }
        let held_id = crate::types::HeldId(open.held_act);
        let Some((held, _)) = held::read_held(&read.snapshot, &held_id) else {
            continue;
        };
        let Some(meta) = held.origin.program_opening_meta() else {
            continue;
        };
        let matches = held.id == held_id
            && held.ask == open.id
            && held.effect == open.effect
            && held.place == ask.act.place
            && ask.id == open.id
            && held
                .origin
                .opening_meta()
                .is_some_and(|m| m.program_outer == Some(meta.outer) && !m.reheld_ordinary)
            && matches!(
                &held.actor,
                FrozenActor::Carried { outer, chain }
                    if *outer == meta.outer && chain.as_slice() == [holder]
            )
            && !held.actor.thaw().carries_owner_grade();
        if !matches {
            continue;
        }
        let Some((binding, _)) = hands::opening::binding_with_slot(read, owner, &ask, &held) else {
            continue;
        };
        let Ok(mut preview) = binding.preview() else {
            continue;
        };
        let once = hands::opening::local_write(read, &binding);
        preview.choices.retain(|answer| {
            open.answer_kinds.contains(&answer.proof)
                && answer.proof == CheckinProof::HolderKey
                && match answer.choice {
                    OpeningChoice::ApproveOnce => once,
                    OpeningChoice::ApproveAlways => false,
                    OpeningChoice::Deny => true,
                }
        });
        let mut item = OpenAskSeen::from(open);
        item.verb = Some(held.verb.clone());
        item.place = Some(held.place);
        item.named.extend(
            held.origin
                .named_rows()
                .into_iter()
                .map(|(key, shown)| NamedRowShown {
                    key,
                    shown,
                    through: None,
                }),
        );
        if let Some((pack, rows)) = held.origin.callee_rows() {
            item.named.extend(rows.iter().map(|(key, _)| NamedRowShown {
                key: key.clone(),
                shown: None,
                through: Some(pack.clone()),
            }));
        }
        item.opening = Some(preview);
        seen.push(item);
        added = true;
    }
    if added {
        out.output = postcard::to_allocvec(&seen).expect("OpenAskSeen list encodes");
    }
}
