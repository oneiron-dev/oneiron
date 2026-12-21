//! Sole-Owner caller-program opening provenance, direct-only proposal staging, and closed-write
//! hold routing (`InnerCaller::Program` only).
//!
//! Trusted provenance is constructed strictly by the Gate from an outer `Origin::Host` call with
//! a proved live owner-grade `ProvedActor::Person` on a `runs_caller_program` verb, and handed
//! down solely through `InnerCaller::Program` (never inferred from a one-element
//! `InnerCaller::Chain`, a forward, a claimed source, or caller-supplied data).

use super::GateCalls;
use crate::Gate;
use crate::call::opening::{self, OpeningHold, ProgramHoldMeta};
use crate::call::{
    Flight, FromOuter, Stage, Waits, closed_write, hands, hooks, owner_access, refuse, run_cut,
    sign, waiting,
};
use crate::commit;
use crate::core_body::part_a::pack::opening_control;
use crate::core_body::part_b::opening_request::words as req_words;
use crate::judge::{self, Judged, ProvedActor};
use crate::types::{CallAnswer, CallId, CallReq, CoreFacts, Origin, ReadState, ReceiptEnd, Times};
use crate::verbs::VerbBody;
use core_base::register::{Name, Refusal};
use core_decls::grant::{Holder, OwnerAccess};
use core_gate_read::carry;
use core_gate_read::opening::{OpeningSource, REQUEST_OPENING, normalize_reach};
use core_pack_api::{AnswerNotAtHand, InnerCall};
use core_people::{
    KeyClass, KeyState, PersonId, PersonKind, Presented, ProofKind, Proved, Strength,
};
use core_rows::store::View;
use core_secret::PublicKey;

/// Trusted Gate-constructed provenance for an outer `runs_caller_program` call made directly by a
/// sole live Owner authenticated with a live owner-grade holder key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OuterProgramOwner {
    outer: CallId,
    owner: PersonId,
    owner_key: PublicKey,
}

/// Trusted provenance propagated into `FromOuter::program_opening` strictly for
/// `InnerCaller::Program` (never for `InnerCaller::Chain`, fills, or forwards).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ProgramOpeningOrigin {
    pub(crate) outer: CallId,
    pub(crate) owner: PersonId,
    pub(crate) owner_key: PublicKey,
}

impl OuterProgramOwner {
    /// Captures trusted sole-Owner caller-program provenance from an outer host call, or `None`
    /// whenever any direct-host, sole-Owner, self-acting, or owner-grade key precondition fails.
    pub(crate) fn from_outer(read: &ReadState, f: &Flight, judged: &Judged) -> Option<Self> {
        if !f.row.entry.runs_caller_program || !matches!(f.origin, Origin::Host) {
            return None;
        }
        let ProvedActor::Person(proved) = &f.actor else {
            return None;
        };
        let holder = Holder::person(proved.person);
        if judged.for_whom != holder || judged.power.holders != [holder] {
            return None;
        }
        let owner_key = extract_proved_owner_key(proved)?;
        verify_sole_live_owner(read, proved.person, owner_key).ok()?;
        Some(Self {
            outer: f.call,
            owner: proved.person,
            owner_key,
        })
    }

    pub(crate) fn to_program_opening(self) -> ProgramOpeningOrigin {
        ProgramOpeningOrigin {
            outer: self.outer,
            owner: self.owner,
            owner_key: self.owner_key,
        }
    }
}

/// Extracts a genuine owner-grade holder `PublicKey` (`Device` or `RecoveryRoot`) from a proved
/// direct actor, rejecting sign-ins, one-machine proofs, passkeys, and limited keys.
pub(crate) fn extract_proved_owner_key(proved: &Proved) -> Option<PublicKey> {
    let ProofKind::Key {
        key,
        class: KeyClass::Device | KeyClass::RecoveryRoot,
    } = proved.kind
    else {
        return None;
    };
    let strong_enough = proved.owner_grade
        && proved.strength >= Strength::Key
        && proved.how().more_than_a_sign_in();
    strong_enough.then_some(key)
}

/// Verifies that `key` is currently a live, bound, owner-grade `Device` or `RecoveryRoot` key of
/// `person` in `people`, returning a fresh [`Proved`] credential for that key.
pub(crate) fn verify_live_owner_key(
    people: &core_people::PeoplePart,
    person: PersonId,
    key: PublicKey,
) -> Result<Proved, Refusal> {
    if !people.is_in(&person)
        || !matches!(
            people.kind(&person),
            Some(PersonKind::Human | PersonKind::Agent)
        )
    {
        return Err(Refusal::new(
            core_checkin::words::NOT_AN_OWNER,
            "the sole-Owner program actor is no longer in the vault",
        ));
    }
    let Some(rec) = people.key_record(&key) else {
        return Err(Refusal::new(
            core_people::words::KEY_NOT_BOUND,
            "the sole-Owner program key is no longer bound in People",
        ));
    };
    let live_record = rec.person == person
        && rec.state == KeyState::With
        && rec.owner_grade
        && matches!(rec.class, KeyClass::Device | KeyClass::RecoveryRoot);
    if !live_record {
        return Err(Refusal::new(
            core_people::words::NOT_OWNER_GRADE,
            "the sole-Owner program key is no longer a live owner-grade holder key",
        ));
    }
    match rec.class {
        KeyClass::Device => {
            let live = core_people::proof::resolve_key(people, &key)?;
            if live.person != person
                || !live.owner_grade
                || live.strength < Strength::Key
                || !live.how().more_than_a_sign_in()
            {
                return Err(Refusal::new(
                    core_people::words::NOT_OWNER_GRADE,
                    "the sole-Owner program key no longer holds owner-grade strength",
                ));
            }
            Ok(live)
        }
        KeyClass::RecoveryRoot => {
            let kit_live = people.recovery_root_holder(&key) == Some(person)
                && people.person_of_key(&key) == Some(person)
                && people.kit_anchor_of(&person).is_some()
                && !rec.limited;
            if !kit_live {
                return Err(Refusal::new(
                    core_people::words::NOT_OWNER_GRADE,
                    "the sole-Owner program recovery root no longer holds live kit standing",
                ));
            }
            Ok(Proved {
                person,
                kind: ProofKind::Key {
                    key,
                    class: KeyClass::RecoveryRoot,
                },
                strength: Strength::Key,
                owner_grade: true,
            })
        }
        KeyClass::Passkey => Err(Refusal::new(
            core_people::words::NOT_OWNER_GRADE,
            "a passkey is not an owner-grade holder key for sole-Owner program confirmation",
        )),
    }
}

/// Verifies that `owner` is currently the **sole** live Owner in `read` (exactly 1 live Owner)
/// and that `key` is still a live owner-grade holder key bound to `owner`.
pub(crate) fn verify_sole_live_owner(
    read: &ReadState,
    owner: PersonId,
    key: PublicKey,
) -> Result<Proved, Refusal> {
    let owners = core_grant::owners(&read.folded.grant, &read.folded.people);
    if owners.as_slice() != [owner] {
        return Err(Refusal::new(
            core_checkin::words::OWNER_ONLY,
            "caller-program own-proof confirmation requires the sole live Owner",
        ));
    }
    verify_live_owner_key(&read.folded.people, owner, key)
}

/// True when `outer` already has an outstanding held or waiting inner act.
pub(crate) fn has_outstanding_hold(view: &dyn View, outer: CallId) -> bool {
    let has_held = view
        .scan(&crate::kinds::TABLE_HELD, &[])
        .into_iter()
        .filter_map(|(_, row)| row.read::<crate::call::HeldAct>())
        .any(|act| act.origin.outer() == Some(outer));
    has_held || waiting::has_waiting_under(view, outer)
}

/// Refusal returned when a second import arrives while an earlier confirmation act for the same
/// program run is still pending.
pub(crate) fn concurrent_hold_refusal() -> Refusal {
    Refusal::new(
        req_words::OPENING_REQUEST_WAITS,
        "another confirmation act is already pending for this program run",
    )
}

/// True when the next inner call for `(verb, placed_input)` is replaying an already-dropped or
/// already-kept call from an earlier run of this outer act.
pub(super) fn is_replaying_inner(calls: &GateCalls<'_>, verb: &Name, placed_input: &[u8]) -> bool {
    let next_call = calls.next_inner_call(verb, placed_input);
    let inner_held = judge::held_of(next_call);
    if calls
        .dropped
        .as_ref()
        .is_some_and(|(held, _)| *held == inner_held)
    {
        return true;
    }
    let Ok(gate) = calls.gate.try_borrow() else {
        return false;
    };
    commit::find_call(&gate.store.snapshot(), &next_call).is_some()
}

/// Handles a `direct_only_in_program` target called via `CoreCalls::call_as_caller`:
/// - Replays any already-decided or already-held direct-only proposal cleanly with zero private
///   output bytes (`InnerCall::DoneNotAtHand(AnswerNotAtHand::NotKept)` on applied).
/// - For a sole live Owner whose fresh direct call would otherwise be lawful and hits a closed
///   `owner_open` write barrier, parks ONE frozen proposed direct act for fresh `K` confirmation.
/// - Refuses every unrelated direct-only entry, non-holder entry, private pack entry, multi-Owner
///   vault, non-Owner, or already-open key with the exact existing `carry.direct_only` refusal.
pub(super) fn call_direct_only(calls: &GateCalls<'_>, verb: &Name, input: &[u8]) -> InnerCall {
    let direct_only_err = || {
        Refusal::new(
            carry::words::DIRECT_ONLY,
            format!("call {verb} yourself, not through {}", calls.pack),
        )
    };
    let placed = calls.placed(verb, input);

    // 1. Check replay of an already-dropped or already-kept direct-only proposal first so rerun or
    //    crash-after-commit never re-executes or re-asks.
    if let Ok((ref placed_input, at)) = placed {
        let next_call = calls.next_inner_call(verb, placed_input);
        let inner_held = judge::held_of(next_call);
        if let Some((held, refusal)) = &calls.dropped
            && *held == inner_held
        {
            let _ = calls.inner_call(verb, placed_input);
            return calls.inner_refused(refusal.clone());
        }
        let Ok(mut gate) = calls.gate.try_borrow_mut() else {
            return InnerCall::Refused(Refusal::new(
                crate::call::words::NESTED_TOO_DEEP,
                "the Gate is already lent to a call of this body",
            ));
        };
        let snapshot = gate.store.snapshot();
        if let Some(kept) = commit::find_call(&snapshot, &next_call) {
            let call = calls.inner_call(verb, placed_input);
            let holder = calls
                .caller_program
                .and_then(|holders| holders.first().copied())
                .or_else(|| calls.chain.first().copied())
                .unwrap_or_else(|| judge::pack_holder(&calls.pack));
            let req = CallReq {
                call,
                verb: verb.clone(),
                input: placed_input.clone(),
                presented: Presented::OneMachine,
                for_whom: calls.for_whom,
                place: at.unwrap_or(calls.place),
            };
            let request = commit::request_digest(&req, &holder);
            if kept.request != request {
                return InnerCall::Refused(Refusal::new(
                    crate::words::CALL_ID_REUSED,
                    "the call id was used for another request",
                ));
            }
            return match kept.end {
                ReceiptEnd::Held => {
                    gate.told_held.insert(calls.outer);
                    InnerCall::Held(core_pack_api::HeldAct(inner_held.0))
                }
                ReceiptEnd::Refused | ReceiptEnd::Dropped => {
                    let word = commit::read_receipt(&snapshot, &kept.receipt)
                        .and_then(|r| r.word)
                        .unwrap_or(crate::call::words::KEPT_RECEIPT_MISSING);
                    let why = format!(
                        "this call's act was held and ended without being done ({word}); the same \
                         request told again is told that end (call it under a new id to ask again)"
                    );
                    let refusal = closed_write::retold(verb, Refusal::new(word, why));
                    calls.inner_refused(refusal)
                }
                _ => InnerCall::DoneNotAtHand(AnswerNotAtHand::NotKept),
            };
        }
    }

    // 2. Verify sole live Owner caller-program provenance and direct-only Owner-open barrier.
    let Some(outer_owner) = calls.outer_program_owner else {
        return InnerCall::Refused(direct_only_err());
    };
    let Ok(mut gate) = calls.gate.try_borrow_mut() else {
        return InnerCall::Refused(Refusal::new(
            crate::call::words::NESTED_TOO_DEEP,
            "the Gate is already lent to a call of this body",
        ));
    };
    let read = gate.read_state(calls.times);
    let Ok(live_proved) = verify_sole_live_owner(&read, outer_owner.owner, outer_owner.owner_key)
    else {
        return InnerCall::Refused(direct_only_err());
    };
    let Some(verb_row) = read.verbs.get(verb).cloned() else {
        return InnerCall::Refused(direct_only_err());
    };
    if *verb == REQUEST_OPENING
        || !verb_row.entry.decl.is_write()
        || matches!(verb_row.body, VerbBody::NotHere)
        || !verb_row.entry.decl.callers.is_holders_of_power()
    {
        return InnerCall::Refused(direct_only_err());
    }
    let Some(key) = opening_control(&read.tables, &verb_row.entry.decl) else {
        return InnerCall::Refused(direct_only_err());
    };
    if !opening::is_registered_owner_access_key(&read, &key)
        || owner_access::setting_is_open(&read, &key)
    {
        return InnerCall::Refused(direct_only_err());
    }
    if matches!(&verb_row.body, VerbBody::Core(_))
        && hands::route_of(verb, read.folded.rooted).is_some_and(hands::carries_a_value)
    {
        return InnerCall::Refused(Refusal::new(
            crate::call::words::VALUE_NEVER_HELD,
            format!("{verb} carries a secret value in its input and cannot be held"),
        ));
    }
    if has_outstanding_hold(&read.snapshot, calls.outer) {
        return InnerCall::Refused(concurrent_hold_refusal());
    }

    let (placed_input, at) = match placed {
        Ok(pair) => pair,
        Err(refusal) => return InnerCall::Refused(refusal),
    };
    if let Err(refusal) = opening::decode_canonical_act_input(&placed_input) {
        return InnerCall::Refused(refusal);
    }
    if let Err(refusal) =
        crate::call::callers_admit(&verb_row.entry.decl, &verb_row.owner, &Origin::Host)
    {
        return InnerCall::Refused(refusal);
    }
    if let Err(refusal) = judge::copy_may_act(&read, &verb_row.entry.decl) {
        return InnerCall::Refused(refusal);
    }

    // 3. Validate that a fresh direct call by the sole live Owner would otherwise be lawful.
    let call = calls.next_inner_call(verb, &placed_input);
    let place = at.unwrap_or(calls.place);
    let direct_req = CallReq {
        call,
        verb: verb.clone(),
        input: placed_input.clone(),
        presented: Presented::OneMachine,
        for_whom: calls.for_whom,
        place,
    };
    let request = commit::request_digest(&direct_req, &Holder::person(outer_owner.owner));
    let mut direct_flight = Flight {
        call,
        row: verb_row,
        origin: Origin::Host,
        actor: ProvedActor::Person(live_proved),
        request,
        input: placed_input,
        place,
        for_whom: calls.for_whom,
        resumed: None,
        hold: None,
        clear: Vec::new(),
        waited: None,
        notes: Vec::new(),
        from_outer: FromOuter {
            scope: calls.scope,
            ..FromOuter::default()
        },
        heard: None,
        hooks_floor: None,
    };
    let mut direct_judged = match crate::call::judge_flight(&gate, &read, &direct_flight, false) {
        Ok(j) => j,
        Err(refusal) => return InnerCall::Refused(refusal),
    };
    let active_cut = match run_cut::cut_for(&read, &direct_flight) {
        Ok(cut) => cut,
        Err(refusal) => return InnerCall::Refused(refusal),
    };
    let mut notes = Vec::new();
    let hooked = hooks::before(
        &gate,
        &read,
        &mut direct_flight,
        &mut direct_judged,
        active_cut.as_ref(),
        &mut notes,
    );
    direct_flight.notes = notes;
    if let Err(refusal) = hooked {
        return InnerCall::Refused(refusal);
    }
    if let Err(refusal) = opening::decode_canonical_act_input(&direct_flight.input) {
        return InnerCall::Refused(refusal);
    }
    if let VerbBody::Pack(body) = &direct_flight.row.body
        && !body.reads_input(&direct_judged.verb.name, &direct_flight.input)
    {
        return InnerCall::Refused(Refusal::new(
            crate::words::INPUT_UNREADABLE,
            format!(
                "the pack of {} cannot read this frame as the verb's input form; nothing of it is held",
                direct_judged.verb.name
            ),
        ));
    }
    if let Some(refusal) = crate::call::refused_for_a_packs_input(&read, &direct_flight) {
        return InnerCall::Refused(refusal);
    }
    if opening_control(&read.tables, &direct_judged.verb).as_ref() != Some(&key)
        || owner_access::setting_is_open(&read, &key)
    {
        return InnerCall::Refused(direct_only_err());
    }
    if let VerbBody::Core(body) = &direct_flight.row.body
        && hands::route_of(&direct_judged.verb.name, read.folded.rooted).is_none()
        && let Err(refusal) = probe_direct_only_core_body(
            &gate,
            &read,
            &direct_flight,
            &direct_judged,
            *body,
            active_cut.as_ref(),
            &direct_only_err,
        )
    {
        return InnerCall::Refused(refusal);
    }
    let target_wait =
        match opening::independent_wait_of(&gate, &read, &direct_flight, &direct_judged) {
            Ok(wait) => wait,
            Err(refusal) => return InnerCall::Refused(refusal),
        };
    direct_flight.place = direct_judged.input.place;

    // 4. Advance the inner call counter and park ONE frozen proposed direct act for fresh K confirm.
    let committed_call = calls.inner_call(verb, &direct_req.input);
    debug_assert_eq!(committed_call, call);
    let hold = OpeningHold {
        requester: outer_owner.owner,
        key,
        reach: normalize_reach(direct_judged.power.reach),
        reason: None,
        source: OpeningSource::Program { outer: calls.outer },
        program: true,
        attached: true,
        independent_wait: matches!(target_wait, Waits::Ask { .. }),
        program_meta: Some(ProgramHoldMeta {
            owner_key: outer_owner.owner_key,
            direct_only: true,
        }),
    };
    match opening::hold_opening(
        &mut gate,
        &read,
        &direct_flight,
        &direct_judged,
        &hold,
        calls.times,
    ) {
        CallAnswer::Held { held, .. } => {
            gate.told_held.insert(calls.outer);
            InnerCall::Held(core_pack_api::HeldAct(held.0))
        }
        CallAnswer::Refused { refusal, .. } => InnerCall::Refused(refusal),
        CallAnswer::Done { .. } => InnerCall::Refused(direct_only_err()),
    }
}

/// Probes a pure core `direct_only_in_program` body on disposable narrowed views to verify BOTH
/// that a fresh direct call by the Owner succeeds (`OwnerAccess::Direct`) AND that the Owner-open
/// branch is decisive (`OwnerAccess::Closed` refuses).
#[allow(clippy::too_many_arguments)]
fn probe_direct_only_core_body(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    body: crate::types::CoreVerbFn,
    active_cut: Option<&run_cut::ActiveCut>,
    direct_only_err: &dyn Fn() -> Refusal,
) -> Result<(), Refusal> {
    let signer = sign::acting_key(gate, read, &judged.actor);
    let parent_fields = crate::tables::parent_fields(gate, &read.tables);
    let run_probe = |access: OwnerAccess| {
        let tracker = owner_access::Tracker::new(access);
        let core = CoreFacts {
            folded: &read.folded,
            tables: &read.tables,
            machine: read.machine,
            copy: read.copy,
            times: read.times,
            signer,
            large_bytes_of: &|key| read.snapshot.blobs_of_row(key),
            children_in_vault: &|key, field| core_memory::children_of(&read.snapshot, key, field),
            called_by: None,
            parent_fields: &parent_fields,
            owner_access_of: &tracker,
        };
        let view = run_cut::apply_sight(judged.view(read), active_cut);
        let exit = closed_write::Exit::open(read, &judged.verb);
        let res = body(&judged.context(), &view, &f.input, &core);
        drop(view);
        exit.of(res.map(|_| ()))
    };
    run_probe(OwnerAccess::Direct)?;
    if run_probe(OwnerAccess::Closed).is_ok() {
        return Err(direct_only_err());
    }
    Ok(())
}

/// Intercepts a bound `gate.opening_required` refusal on a regular (`!direct_only_in_program`)
/// `InnerCaller::Program` write for the sole live Owner, parking ONE frozen target through
/// `opening::hold_opening` with `AskTo::OwnProof`.
///
/// Returns `None` whenever the call does not carry verified sole-Owner caller-program provenance
/// or no longer satisfies sole-Owner standing, letting the exact `gate.opening_required` refusal
/// propagate unchanged.
pub(crate) fn try_hold_closed_program_write(
    gate: &mut Gate,
    f: &Flight,
    judged: &Judged,
    refusal: &Refusal,
    times: Times,
) -> Option<CallAnswer> {
    if f.went_on_before() || !judged.verb.is_write() || matches!(f.row.body, VerbBody::NotHere) {
        return None;
    }
    let po = f.from_outer.program_opening?;
    let key = closed_write::opening_key(refusal, &judged.verb.name)?;

    let Origin::Nested {
        outer,
        carried: None,
        ..
    } = &f.origin
    else {
        return None;
    };
    if *outer != po.outer {
        return None;
    }
    let owner_holder = Holder::person(po.owner);
    let ProvedActor::Carried {
        outer: actor_outer,
        first,
        chain,
        owner_grade: false,
        ..
    } = &f.actor
    else {
        return None;
    };
    if *actor_outer != po.outer
        || *first != owner_holder
        || chain.as_slice() != [owner_holder]
        || judged.for_whom != owner_holder
        || judged.power.holders.as_slice() != [owner_holder]
    {
        return None;
    }

    let read = gate.read_state(times);
    if opening_control(&read.tables, &judged.verb).as_ref() != Some(&key)
        || !opening::is_registered_owner_access_key(&read, &key)
        || owner_access::setting_is_open(&read, &key)
    {
        return None;
    }
    if matches!(&f.row.body, VerbBody::Core(_))
        && hands::route_of(&judged.verb.name, read.folded.rooted)
            .is_some_and(hands::carries_a_value)
    {
        return None;
    }
    if verify_sole_live_owner(&read, po.owner, po.owner_key).is_err() {
        return None;
    }
    if opening::decode_canonical_act_input(&f.input).is_err() {
        return None;
    }
    if let VerbBody::Pack(body) = &f.row.body
        && !body.reads_input(&judged.verb.name, &f.input)
    {
        return None;
    }
    if crate::call::refused_for_a_packs_input(&read, f).is_some() {
        return None;
    }

    if gate.told_held.remove(&f.call) {
        crate::call::end_inner_acts_of(gate, f.call, times);
    }

    let read = gate.read_state(times);
    if has_outstanding_hold(&read.snapshot, po.outer) {
        return Some(refuse(
            gate,
            f,
            Some(judged),
            concurrent_hold_refusal(),
            Stage::Judging,
            times,
        ));
    }

    let held_flight = Flight {
        call: f.call,
        row: f.row.clone(),
        origin: f.origin.clone(),
        actor: f.actor.clone(),
        request: f.request,
        input: f.input.clone(),
        place: judged.input.place,
        for_whom: f.for_whom,
        resumed: None,
        hold: f.hold,
        clear: Vec::new(),
        waited: None,
        notes: f.notes.clone(),
        from_outer: f.from_outer.clone(),
        heard: None,
        hooks_floor: f.hooks_floor.clone(),
    };
    let hold = OpeningHold {
        requester: po.owner,
        key,
        reach: normalize_reach(judged.power.reach),
        reason: None,
        source: OpeningSource::Program { outer: po.outer },
        program: true,
        attached: true,
        independent_wait: false,
        program_meta: Some(ProgramHoldMeta {
            owner_key: po.owner_key,
            direct_only: false,
        }),
    };
    Some(opening::hold_opening(
        gate,
        &read,
        &held_flight,
        judged,
        &hold,
        times,
    ))
}
