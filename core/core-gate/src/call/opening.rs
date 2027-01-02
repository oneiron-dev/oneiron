//! Explicit `checkin.request_opening` and sole-Owner program holds.
//!
//! Decodes legacy `owner_open` key names at the boundary and consumes the power named by the
//! registered target through the single target-to-power adapter (`held::target_power`), never
//! blindly by the requester. Maintains no second pending list or parallel hold commit.

pub(crate) mod answer;
pub(crate) mod resume;

use super::held::{self, HeldAct, PowerHold};
use super::{Flight, FromOuter, Stage, Waits, hands, hooks, owner_access, refuse};
use crate::Gate;
use crate::commit;
use crate::core_body::part_b::opening_request::words as req_words;
use crate::judge::{self, Judged, ProvedActor};
use crate::types::{CallAnswer, CallReq, Origin, ReadState, Times};
use crate::verbs::{VerbBody, VerbRow};
use core_base::fingerprint::{Fingerprinter, Id};
use core_base::register::{Name, Refusal};
use core_checkin::RiskCause;
use core_decls::grant::{Holder, Reach};
use core_decls::setting::Value;
use core_gate_read::opening::{
    OpeningRequest, OpeningSource, PURPOSE_OPENING_FRAME, REQUEST_OPENING, normalize_reach,
};
use core_pack::CORE;
use core_pack_api::ActInput;
use core_people::{PersonId, PersonKind, Presented, ProofKind};
use core_rows::scope::Moment;
use core_rows::store::{Batch, RowKey, View};
use std::collections::BTreeSet;

/// Extra trusted provenance frozen on a sole-Owner caller-program opening hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ProgramHoldMeta {
    pub(crate) owner_key: core_secret::PublicKey,
    pub(crate) direct_only: bool,
}

/// True when every row version bound when this power hold was selected still stands at that exact
/// version in `snapshot`. Shared by card preview (`hands::opening`), answer enforcement
/// (`opening::answer`), and Owner commit (`owner_commit`).
pub(crate) fn bound_selection_stands(snapshot: &dyn View, bound: &[(RowKey, Id)]) -> bool {
    bound
        .iter()
        .all(|(key, version)| snapshot.get(key).map(|row| row.version()) == Some(*version))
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
    if !ask.is_power_ask() {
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
    let (requester, direct_owner_eligible) = match direct_self_person(read, &f) {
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
    if !is_registered_owner_access_key(read, &request.key)
        && held::power::standing_core_power(read, &request.key).is_none()
    {
        let r = Refusal::new(
            req_words::OPENING_KEY_INVALID,
            format!(
                "{} is no power that can be asked for here: name a registered act power (`x.power.y`) or a core write that is given as a standing power (such as pack.install); any other owner-only write is asked for by calling it directly",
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
            direct_owner_eligible,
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
            direct_owner_eligible,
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
    direct_owner_eligible: bool,
    key: Name,
    requester_reason: String,
    place: core_rows::scope::Place,
    times: Times,
) -> CallAnswer {
    let reach = normalize_reach(Reach::At(place));
    let decoded = match held::power::decode_legacy_key_power(read, &key) {
        Ok(tp) => tp,
        Err(r) => return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times),
    };
    if owner_access::is_already_open(read, requester, direct_owner_eligible, &key, &place, &reach) {
        let r = Refusal::new(
            req_words::OPENING_ALREADY_OPEN,
            format!("{key} is already open for this caller at this reach"),
        );
        return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times);
    }
    // Store requester_reason ONLY in gate.opening, never duplicated in HeldAct.input.
    // Normalize the stored key to the new exact act power (`x.power.y`) even from old spellings.
    let scrubbed_req = OpeningRequest {
        key: decoded.power.clone(),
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
    let facts = match super::act_facts(gate, read, &held_flight, &outer_judged) {
        Ok(facts) => facts,
        Err(r) => {
            return refuse(
                gate,
                &held_flight,
                Some(&outer_judged),
                r,
                Stage::Judging,
                times,
            );
        }
    };
    let by_pack = held_flight.from_outer.by_pack.as_ref();
    let hold = PowerHold {
        requester,
        power: decoded.power,
        cause: decoded.cause,
        legacy_key: decoded.legacy_key,
        effective_place: place,
        reach,
        reaches: facts.act.reaches,
        reason: Some(requester_reason),
        source: OpeningSource::Direct,
        program_meta: None,
        attached: false,
        independent_wait: false,
        wrap_opening_outcome: true,
        under: outer_judged.under(),
        seq: outer_judged.seq,
        plan_and_ladder: None,
        caller_view: Some(outer_judged.callers_view(read, by_pack)),
        callee_view: Some(outer_judged.view(read)),
        bound_selection: Vec::new(),
    };
    held::hold_for_power(gate, read, &held_flight, &hold, times)
}

#[allow(clippy::too_many_arguments)]
fn request_attached(
    gate: &mut Gate,
    read: &ReadState,
    f: Flight,
    outer_judged: Judged,
    requester: PersonId,
    direct_owner_eligible: bool,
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
    // Decode old or new key spellings at the boundary to the registered exact act power.
    let decoded_key = match held::power::decode_legacy_key_power(read, &key) {
        Ok(tp) => tp,
        Err(r) => return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times),
    };
    // Consume the power named by the registered target, never blindly by the requester.
    let target_pw = match held::target_power(read, &target_row.entry.decl) {
        Ok(tp) if tp.power == decoded_key.power => tp,
        Ok(_) => {
            let r = Refusal::new(
                req_words::OPENING_INVALID_TARGET,
                format!(
                    "{} does not pair with act power {}",
                    target.verb, decoded_key.power
                ),
            );
            return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times);
        }
        Err(r) => return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times),
    };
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
    if owner_access::is_already_open(
        read,
        requester,
        direct_owner_eligible,
        &key,
        &pre_input.place,
        &pre_reach,
    ) {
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

    let (
        power,
        cause,
        eff_place,
        eff_reach,
        reaches,
        independent_wait,
        under,
        seq,
        caller_view,
        callee_view,
        bound_selection,
    ) = match super::judge_flight_or_shortfall(gate, read, &target_flight, false) {
        Ok(mut target_judged) => {
            let active_cut = match super::run_cut::cut_for(read, &target_flight) {
                Ok(active) => active,
                Err(r) => {
                    return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times);
                }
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
            let eff_place = target_judged.input.place;
            let eff_reach = normalize_reach(Reach::At(eff_place));
            if owner_access::is_already_open(
                read,
                requester,
                direct_owner_eligible,
                &key,
                &eff_place,
                &eff_reach,
            ) {
                let r = Refusal::new(
                    req_words::OPENING_ALREADY_OPEN,
                    format!("{key} is already open for this caller at this reach"),
                );
                return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times);
            }
            let target_facts = match super::act_facts(gate, read, &target_flight, &target_judged) {
                Ok(facts) => facts,
                Err(r) => {
                    return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times);
                }
            };
            let target_wait = match independent_wait_of(gate, read, &target_flight, &target_judged)
            {
                Ok(w) => w,
                Err(r) => {
                    return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times);
                }
            };
            let by_pack = target_flight.from_outer.by_pack.as_ref();
            (
                target_pw.power,
                target_pw.cause,
                eff_place,
                eff_reach,
                target_facts.act.reaches,
                matches!(target_wait, Waits::Ask { .. }),
                target_judged.under(),
                target_judged.seq,
                Some(target_judged.callers_view(read, by_pack)),
                Some(target_judged.view(read)),
                target_judged.power.bound_selection,
            )
        }
        Err(super::required_power::JudgePowerOutcome::Shortfall(sf)) => {
            if let VerbBody::Pack(body) = &target_flight.row.body
                && !body.reads_input(&target_flight.row.entry.decl.name, &target_flight.input)
            {
                let r = Refusal::new(
                    crate::words::INPUT_UNREADABLE,
                    format!(
                        "the pack of {} cannot read this frame as the verb's input form; nothing of it is held",
                        target_flight.row.entry.decl.name
                    ),
                );
                return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times);
            }
            if let Some(r) = super::refused_for_a_packs_input(read, &target_flight) {
                return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times);
            }
            let eff_place = sf.effective_place;
            let eff_reach = normalize_reach(sf.reach);
            if owner_access::is_already_open(
                read,
                requester,
                direct_owner_eligible,
                &key,
                &eff_place,
                &eff_reach,
            ) {
                let r = Refusal::new(
                    req_words::OPENING_ALREADY_OPEN,
                    format!("{key} is already open for this caller at this reach"),
                );
                return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times);
            }
            (
                sf.power,
                sf.cause,
                eff_place,
                eff_reach,
                sf.reaches,
                false,
                Vec::new(),
                read.snapshot.seq(),
                None,
                None,
                sf.bound,
            )
        }
        Err(super::required_power::JudgePowerOutcome::Refused(r)) => {
            return refuse(gate, &f, Some(&outer_judged), r, Stage::Judging, times);
        }
        Err(super::required_power::JudgePowerOutcome::Power(_)) => unreachable!(),
    };
    target_flight.place = eff_place;

    let hold = PowerHold {
        requester,
        power,
        cause,
        legacy_key: None,
        effective_place: eff_place,
        reach: eff_reach,
        reaches,
        reason: Some(requester_reason),
        source: OpeningSource::Direct,
        program_meta: None,
        attached: true,
        independent_wait,
        wrap_opening_outcome: true,
        under,
        seq,
        plan_and_ladder: None,
        caller_view,
        callee_view,
        bound_selection,
    };
    held::hold_for_power(gate, read, &target_flight, &hold, times)
}

/// The direct-only branch is reached only with Gate-verified sole-Owner program provenance.
pub(crate) fn hold_program_opening(
    gate: &mut Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    program: super::nested::opening::ProgramOpeningOrigin,
    independent_wait: bool,
    times: Times,
) -> CallAnswer {
    let facts = match super::act_facts(gate, read, f, judged) {
        Ok(facts) => facts,
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Judging, times),
    };
    let power = match held::target_power(read, &judged.verb) {
        Ok(tp) => tp.power,
        Err(r) => return refuse(gate, f, Some(judged), r, Stage::Judging, times),
    };
    let by_pack = f.from_outer.by_pack.as_ref();
    let power_hold = PowerHold {
        requester: program.owner,
        power,
        cause: RiskCause::ProgramOwnProof,
        legacy_key: None,
        effective_place: judged.input.place,
        reach: normalize_reach(judged.power.reach),
        reaches: facts.act.reaches,
        reason: None,
        source: OpeningSource::Program {
            outer: program.outer,
        },
        program_meta: Some(ProgramHoldMeta {
            owner_key: program.owner_key,
            direct_only: true,
        }),
        attached: true,
        independent_wait,
        wrap_opening_outcome: false,
        under: judged.under(),
        seq: judged.seq,
        plan_and_ladder: None,
        caller_view: Some(judged.callers_view(read, by_pack)),
        callee_view: Some(judged.view(read)),
        bound_selection: judged.power.bound_selection.clone(),
    };
    held::hold_for_power(gate, read, f, &power_hold, times)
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

fn direct_self_person(read: &ReadState, f: &Flight) -> Result<(PersonId, bool), Refusal> {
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
    Ok((proved.person, judge::live_owner_grade(read, proved)))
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
    let verb = core_decls::grant::verb_of_act_power(key).or_else(|| {
        let (pack, tail) = key.as_str().split_once(".owner_open.")?;
        Name::parse(&format!("{pack}.{tail}")).ok()
    });
    verb.is_some_and(|v| read.folded.act_power_descriptor(&read.tables, &v).is_some())
}

pub(crate) fn reask_ms_in_force(read: &ReadState) -> Option<i64> {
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
pub(crate) fn next_ask_moment_after_denial(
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
        if matches!(
            crate::kinds::opening::reserve(view, slot, place, None, Moment(mid), Some(0)),
            Ok(_) | Err(crate::kinds::opening::Error::TooManyWaiting)
        ) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    lo.checked_add(delay).map(Moment)
}
