//! Private Gate module for scoped run proposals (`RunCut::propose_writes`, `RunCut::propose_only`,
//! immutable frozen held/waiting run-cut binding, and post-completion single-use approval).

use super::Flight;
use super::held::{self, FrozenOrigin};
use super::run_cut::{self, ActiveCut, RunCutRecord, RunCutRef, run_narrowed};
use crate::judge::{self, Judged, ProvedActor};
use crate::kinds::TABLE_RUN_CUT;
use crate::types::{CallId, CarriedBy, Origin, ReadState};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
use core_gate_read::carry::{self, CarrySession};
use core_pack_api::carry::RunCut;
use core_pack_api::{InputRead, VerbDecl};
use core_people::{PersonId, PersonKind};
use core_rows::store::{RowKey, View};
use core_run::{CAUSE_TRY_AGAIN, TryState, WorkId, WorkOutcome};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Immutable narrowed-run / run-proposal metadata frozen inside [`FrozenOrigin::RunBound`] and
/// carried across `gate.held`, `gate.waiting`, and in-memory nested execution of a single resumed
/// approval.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RunBoundMeta {
    /// Immutable reference to the `RunCutRecord` `(work, opening_act, binding)`.
    pub(crate) run_cut: RunCutRef,
    /// Recorded `Origin::Nested::carried` carriage when the held/waiting act was forwarded or
    /// nested under a forward. Thawed back into `Origin::Nested::carried` so a resumed act never
    /// thaws to an unbound host or ordinary nested call.
    pub(crate) carried: Option<CarriedBy>,
    /// Frozen `AgentRun` identity (`run_id` and immediate `parent`).
    pub(crate) run_id: Id,
    pub(crate) parent: Option<Id>,
    /// True when `RunCut::proposals` forced this act to wait as a proposal.
    pub(crate) forced_proposal: bool,
    /// Frozen canonical subject row and its act-view version at hold time for a `propose_only`
    /// verb (such as `memory.archive`).
    pub(crate) subject: Option<(RowKey, Option<Id>)>,
}

impl RunBoundMeta {
    /// Projection carried into nested calls started by a resumed/waited act's body: retains the
    /// immutable run/session reference while clearing the outer act's own per-act subject and
    /// forced-proposal flag so each nested verb is judged under its own rules in `active.record.cut`.
    pub(crate) fn for_nested(&self) -> Self {
        Self {
            run_cut: self.run_cut,
            carried: self.carried.clone(),
            run_id: self.run_id,
            parent: self.parent,
            forced_proposal: false,
            subject: None,
        }
    }
}

/// True when `verb` is a supported canonical row-key write target for `RunCut::propose_only`
/// (currently `memory.archive` owned by `core`).
pub(crate) fn is_supported_propose_only_verb(read: &ReadState, verb: &Name) -> bool {
    *verb == crate::core_body::part_a::memory::ARCHIVE
        && read
            .verbs
            .get(verb)
            .is_some_and(|row| row.owner == core_pack::CORE && row.entry.decl.is_write())
}

/// Rejects any unsupported `RunCut::propose_only` verb shapes at launch or cut opening.
pub(crate) fn validate_cut_shapes(read: &ReadState, cut: &RunCut) -> Result<(), Refusal> {
    for verb in cut.proposals.verbs.keys() {
        if !is_supported_propose_only_verb(read, verb) {
            return Err(Refusal::new(
                core_pack_api::words::INPUT_FRAME,
                format!(
                    "run cut propose_only does not support {verb}; only canonical memory.archive is supported"
                ),
            ));
        }
    }
    Ok(())
}

/// Decodes the true canonical target [`RowKey`] from judged `input.args` (never from `ActInput::binds`),
/// rejecting trailing bytes.
pub(crate) fn extract_target_row(
    verb: &VerbDecl,
    owner: &Name,
    input: &InputRead,
) -> Result<RowKey, Refusal> {
    if verb.name != crate::core_body::part_a::memory::ARCHIVE
        || *owner != core_pack::CORE
        || !verb.is_write()
    {
        return Err(run_narrowed());
    }
    let (key, rest) = postcard::take_from_bytes::<RowKey>(&input.args).map_err(|_| {
        Refusal::new(
            crate::words::INPUT_UNREADABLE,
            format!("the input of {} is not a canonical row key", verb.name),
        )
    })?;
    if !rest.is_empty() {
        return Err(Refusal::new(
            crate::words::INPUT_UNREADABLE,
            format!(
                "the input of {} has trailing bytes after its row key",
                verb.name
            ),
        ));
    }
    Ok(key)
}

/// Enforces `RunCut::propose_only` target row constraints in `admit_cut` (BEFORE ordinary power,
/// hooks, asks, reserves, or effects).
pub(crate) fn admit_cut_proposals(
    active: &ActiveCut,
    f: &Flight,
    input: &InputRead,
) -> Result<(), Refusal> {
    if active.is_carrier_work_try(f) || active.is_dispatch_seat_fill(f) {
        return Ok(());
    }
    let verb = &f.row.entry.decl;
    let Some(target) = active.record.cut.proposals.target_for(&verb.name) else {
        return Ok(());
    };
    if target.row().is_none() {
        return Err(run_narrowed());
    }
    let actual = extract_target_row(verb, &f.row.owner, input)?;
    if !target.allows_row(&actual) {
        return Err(run_narrowed());
    }
    Ok(())
}

/// True when `active`'s `RunCut::proposals` forces this write to wait as a run proposal.
pub(crate) fn is_forced_proposal(active: &ActiveCut, f: &Flight, judged: &Judged) -> bool {
    if !judged.verb.is_write() || active.is_carrier_work_try(f) || active.is_dispatch_seat_fill(f) {
        return false;
    }
    active
        .record
        .cut
        .proposals
        .forces_proposal(&judged.verb.name)
}

/// Captures the frozen canonical subject row and its act-view version at hold time when
/// `propose_only` constrains `judged.verb`.
pub(crate) fn freeze_subject(
    active: &ActiveCut,
    f: &Flight,
    judged: &Judged,
    callee_view: &dyn View,
) -> Result<Option<(RowKey, Option<Id>)>, Refusal> {
    if !judged.verb.is_write() || active.is_carrier_work_try(f) || active.is_dispatch_seat_fill(f) {
        return Ok(None);
    }
    let Some(target) = active.record.cut.proposals.target_for(&judged.verb.name) else {
        return Ok(None);
    };
    let actual = extract_target_row(&judged.verb, &judged.owner, &judged.input)?;
    if !target.allows_row(&actual) {
        return Err(run_narrowed());
    }
    let version = callee_view.get(&actual).map(|row| row.version());
    Ok(Some((actual, version)))
}

/// Fresh pre-commit verification that a resumed or waited `propose_only` act still targets the
/// exact frozen subject row at its frozen version (through both raw snapshot and narrowed view).
pub(crate) fn check_pre_commit_subject(
    read: &ReadState,
    active: &ActiveCut,
    f: &Flight,
    judged: &Judged,
) -> Result<(), Refusal> {
    let bound = if let Some((held, _)) = &f.resumed {
        held.origin.run_bound()
    } else if f.waited.is_some() {
        f.from_outer.frozen_run_bound.as_ref()
    } else {
        None
    };
    let Some((row, frozen_ver)) = bound.and_then(|b| b.subject.as_ref()) else {
        return Ok(());
    };
    let actual = extract_target_row(&judged.verb, &judged.owner, &judged.input)?;
    if actual != *row {
        return Err(run_narrowed());
    }
    let view = run_cut::apply_sight(judged.view(read), Some(active));
    let stands = match frozen_ver {
        Some(rev) => {
            held::stands_at(&read.snapshot, row, rev)
                && held::read_stands(&read.snapshot, row, rev)
                && view.get(row).is_some_and(|r| r.version() == *rev)
        }
        None => view.get(row).is_none(),
    };
    if !stands {
        return Err(super::nested::bound_row_changed());
    }
    Ok(())
}

/// Computes `(asker.run, asker.lineage)` for Check-in from the active run's immutable ancestry:
/// includes the real run id, every ancestor run id, and every ancestor person whose kind is
/// `PersonKind::Agent` — never a human merely because they commissioned work.
pub(crate) fn asker_run_and_lineage(
    read: &ReadState,
    active: &ActiveCut,
) -> (Option<Id>, BTreeSet<Id>) {
    let mut lineage = BTreeSet::new();
    let mut candidate_people = BTreeSet::new();
    collect_record_candidates(&active.record, &mut candidate_people);

    let mut seen_runs = BTreeSet::from([active.record.run_id]);
    let mut parent_run = active.record.parent;
    if parent_run.is_some() {
        let all_records: Vec<RunCutRecord> = read
            .snapshot
            .scan(&TABLE_RUN_CUT, &[])
            .into_iter()
            .filter_map(|(_, row)| row.read_in_form::<RunCutRecord>().ok())
            .collect();
        while let Some(pid) = parent_run {
            if !seen_runs.insert(pid) {
                break;
            }
            lineage.insert(pid);
            let mut next_parent = None;
            for rec in &all_records {
                if rec.run_id == pid {
                    collect_record_candidates(rec, &mut candidate_people);
                    if next_parent.is_none() {
                        next_parent = rec.parent;
                    }
                }
            }
            parent_run = next_parent;
        }
    }

    // Also include agent spawn-parent ancestors recorded in Run (never human commissioners).
    let mut agent_queue: Vec<Id> = candidate_people
        .iter()
        .copied()
        .filter(|id| is_agent(read, *id))
        .collect();
    let mut seen_agents: BTreeSet<Id> = agent_queue.iter().copied().collect();
    while let Some(agent_id) = agent_queue.pop() {
        lineage.insert(agent_id);
        if let Some(sp) = core_run::read_spawn_parent(&read.snapshot, agent_id)
            && is_agent(read, sp.parent)
            && seen_agents.insert(sp.parent)
        {
            agent_queue.push(sp.parent);
        }
    }

    (Some(active.record.run_id), lineage)
}

/// Complete CK-2 self-answer exclusion set handed to `judge::WaitFacts::never_answers` for ladder
/// construction.
pub(crate) fn never_answers(read: &ReadState, active: &ActiveCut) -> BTreeSet<Id> {
    let (run, mut lineage) = asker_run_and_lineage(read, active);
    lineage.extend(run);
    lineage
}

fn collect_record_candidates(rec: &RunCutRecord, out: &mut BTreeSet<Id>) {
    out.insert(rec.agent);
    if let Some(id) = rec.starter.person_id() {
        out.insert(id);
    }
    for ceiling in &rec.ceilings {
        for hc in &ceiling.holders {
            if let Some(id) = hc.holder.person_id() {
                out.insert(id);
            }
        }
    }
}

fn is_agent(read: &ReadState, person_id: Id) -> bool {
    read.folded.people.kind(&PersonId(person_id)) == Some(PersonKind::Agent)
}

/// Wraps `origin` in [`FrozenOrigin::RunBound`] preserving the active run cut, recorded carriage,
/// run/parent identities, forced-proposal disposition, and optional frozen subject version.
pub(crate) fn wrap_origin(
    origin: FrozenOrigin,
    f: &Flight,
    active: &ActiveCut,
    forced_proposal: bool,
    subject: Option<(RowKey, Option<Id>)>,
) -> FrozenOrigin {
    let carried = match &f.origin {
        Origin::Nested { carried, .. } => carried.clone(),
        _ => None,
    };
    origin.with_run_bound(RunBoundMeta {
        run_cut: active.reference(),
        carried,
        run_id: active.record.run_id,
        parent: active.record.parent,
        forced_proposal,
        subject,
    })
}

fn live_bound_agent(read: &ReadState, caller: &Holder) -> bool {
    caller.person_id().is_some_and(|id| {
        let person = PersonId(id);
        read.folded.people.is_in(&person)
            && read.folded.people.kind(&person) == Some(PersonKind::Agent)
    })
}

fn read_stored_session(read: &ReadState, work: WorkId) -> Result<CarrySession, Refusal> {
    let Some(session) = read
        .snapshot
        .get(&carry::session_key(work))
        .and_then(|row| row.read_in_form::<CarrySession>().ok())
    else {
        return Err(run_narrowed());
    };
    if !read.tables.pins.contains(&session.pin) {
        return Err(run_narrowed());
    }
    if let Some(seat_pin) = &session.seat
        && (!read.tables.pins.contains(seat_pin) || !live_bound_agent(read, &session.caller))
    {
        return Err(run_narrowed());
    }
    Ok(session)
}

fn verify_active_pack_work(
    view: &dyn View,
    work: WorkId,
    expected: Id,
    rec: &RunCutRecord,
) -> Result<(), Refusal> {
    let Some(pw) = core_run::read_pack_work(view, work) else {
        return Err(run_narrowed());
    };
    if pw.erased()
        || pw.run_cut != Some(expected)
        || pw.pack != rec.pack
        || pw.kind != rec.work_kind
    {
        return Err(run_narrowed());
    }
    Ok(())
}

fn verify_open_try_fence(
    view: &dyn View,
    work: WorkId,
    work_row: &core_run::WorkRow,
    required: bool,
) -> Result<(), Refusal> {
    let Some(open_try) = core_run::open_try_of(view, work) else {
        return if required {
            Err(run_narrowed())
        } else {
            Ok(())
        };
    };
    let Some(executor) = work_row.executor() else {
        return Err(run_narrowed());
    };
    if !matches!(
        open_try.state(),
        TryState::Claimed | TryState::Running | TryState::Parked
    ) || open_try.work() != work
        || open_try.fence() != executor.fence
    {
        return Err(run_narrowed());
    }
    Ok(())
}

/// Verifies an immutable [`RunBoundMeta`] against the store snapshot for a pending held/waiting
/// approval. Only live tries, multi-step tries parked with `CAUSE_TRY_AGAIN`, or normally
/// completed (`WorkOutcome::Done`) work under the exact same `opening_act` survive; cancelled,
/// failed, written-off, superseded, corrupt, or unpinned runs fail closed.
pub(crate) fn resolve_frozen_cut(
    read: &ReadState,
    bound: &RunBoundMeta,
) -> Result<(ActiveCut, Option<CarrySession>), Refusal> {
    let view = &read.snapshot;
    let work = WorkId(bound.run_cut.work);
    let expected = run_cut::binding_id(work, bound.run_cut.opening_act);
    if bound.run_cut.binding != expected {
        return Err(run_narrowed());
    }
    let Some(row) = view.get(&run_cut::record_key(work, bound.run_cut.opening_act)) else {
        return Err(run_narrowed());
    };
    let rec: RunCutRecord = row.read_in_form().map_err(|_| run_narrowed())?;
    if rec.binding != expected
        || rec.work != bound.run_cut.work
        || rec.opening_act != bound.run_cut.opening_act
        || rec.run_id != bound.run_id
        || rec.parent != bound.parent
        || rec.ceilings.is_empty()
    {
        return Err(run_narrowed());
    }
    let Some(work_row) = core_run::read_work(view, work) else {
        return Err(run_narrowed());
    };
    if work_row.started_under().act != rec.opening_act {
        return Err(run_narrowed());
    }
    match work_row.outcome() {
        Some(WorkOutcome::Done) => {}
        Some(WorkOutcome::Failed { cause }) if *cause == CAUSE_TRY_AGAIN => {
            verify_active_pack_work(view, work, expected, &rec)?;
            verify_open_try_fence(view, work, &work_row, false)?;
        }
        None => {
            verify_active_pack_work(view, work, expected, &rec)?;
            verify_open_try_fence(view, work, &work_row, true)?;
        }
        Some(WorkOutcome::Cancelled | WorkOutcome::WrittenOff | WorkOutcome::Failed { .. }) => {
            return Err(run_narrowed());
        }
    }
    if !read.tables.pins.contains(&rec.pin) {
        return Err(run_narrowed());
    }
    if let Some(seat_pin) = &rec.seat
        && !read.tables.pins.contains(seat_pin)
    {
        return Err(run_narrowed());
    }
    let session = if let Some(sid) = rec.session {
        let session = read_stored_session(read, work)?;
        let expected_caller = Holder::person(PersonId(rec.agent));
        let matches = session.id == sid
            && session.work == rec.work
            && session.opened_by == rec.opening_act
            && session.bridge == rec.pack
            && session.pin == rec.pin
            && session.caller == expected_caller
            && session.seat == rec.seat
            && session.place == rec.launch_place;
        if !matches {
            return Err(run_narrowed());
        }
        if let Some(cb) = &bound.carried {
            let carrier_matches = match &rec.seat {
                Some(seat_pin) => cb.bridge == seat_pin.name && cb.pin == *seat_pin,
                None => cb.bridge == rec.pack && cb.pin == rec.pin,
            };
            if cb.work != rec.work || cb.session != sid || !carrier_matches {
                return Err(run_narrowed());
            }
        }
        Some(session)
    } else {
        if bound.carried.is_some() {
            return Err(run_narrowed());
        }
        None
    };
    Ok((super::run_cut::active_cut(read, rec), session))
}

/// Resolves and strictly validates a frozen [`RunBoundMeta`] for a resumed held/waiting flight or
/// a nested act running inside that single resumed approval. Never allows thawing to an unbound
/// `Origin::Host` or losing recorded carriage/grade.
pub(crate) fn resolve_frozen_cut_for_flight(
    read: &ReadState,
    f: &Flight,
    bound: &RunBoundMeta,
) -> Result<ActiveCut, Refusal> {
    let Origin::Nested { outer, carried, .. } = &f.origin else {
        return Err(run_narrowed());
    };
    if f.from_outer.run_cut != Some(bound.run_cut) {
        return Err(run_narrowed());
    }
    let (active, session) = resolve_frozen_cut(read, bound)?;
    match (&bound.carried, carried) {
        (Some(frozen_cb), Some(flight_cb)) => {
            if flight_cb != frozen_cb {
                return Err(run_narrowed());
            }
            let Some(session) = &session else {
                return Err(run_narrowed());
            };
            if *outer == flight_cb.step {
                carry::target_admitted(read, session, &f.row.entry.decl.name)?;
            } else {
                carry::direct_only_refused(read, &f.row.entry.decl.name, &flight_cb.bridge)?;
                carry::reads_only_refused(read, session, &f.row.entry.decl.name)?;
            }
            match &f.actor {
                ProvedActor::Carried {
                    first,
                    chain,
                    owner_grade: false,
                    sign_in_alone,
                    ..
                } if *first == session.caller
                    && chain.first() == Some(&session.caller)
                    && *sign_in_alone == session.sign_in_alone
                    && (*outer != flight_cb.step || chain.as_slice() == [session.caller]) => {}
                _ => return Err(run_narrowed()),
            }
        }
        (None, None) => {
            if !matches!(f.actor, ProvedActor::Carried { .. }) {
                return Err(run_narrowed());
            }
        }
        _ => return Err(run_narrowed()),
    }
    Ok(active)
}

/// Proves a nested call invoked inside a single resumed carried approval (never a fresh forward,
/// which always requires a live try via `carry::prove_forwarded`).
pub(crate) fn prove_nested_under_resumed(
    read: &ReadState,
    bound: &RunBoundMeta,
    carried: &CarriedBy,
    outer: CallId,
    chain: &[Holder],
    verb: &Name,
) -> Result<ProvedActor, Refusal> {
    if outer == carried.step {
        return Err(Refusal::new(
            carry::words::CARRY_SESSION_ENDED,
            "a new forward requires a live try",
        ));
    }
    let (_, session) = resolve_frozen_cut(read, bound)?;
    let Some(session) = session else {
        return Err(run_narrowed());
    };
    if bound.carried.as_ref() != Some(carried) || session.id != carried.session {
        return Err(Refusal::new(
            carry::words::CARRY_SESSION_ENDED,
            "the forward this act is under does not match its frozen run binding",
        ));
    }
    carry::direct_only_refused(read, verb, &carried.bridge)?;
    carry::reads_only_refused(read, &session, verb)?;
    match chain.first() {
        Some(first) if *first == session.caller => Ok(ProvedActor::Carried {
            outer,
            first: session.caller,
            chain: chain.to_vec(),
            owner_grade: false,
            sign_in_alone: session.sign_in_alone,
        }),
        _ => Err(Refusal::new(
            carry::words::CARRY_SESSION_ENDED,
            "an act under a forward names a first holder other than its session's caller",
        )),
    }
}

/// Equivalent of `core_gate_read::carry::input_bound` for a resumed frozen carried act (or nested
/// call inside one) after normal step completion.
pub(crate) fn input_bound(
    read: &ReadState,
    carried: &CarriedBy,
    bound: &RunBoundMeta,
    input: &InputRead,
) -> Result<(), Refusal> {
    let (_, session) = resolve_frozen_cut(read, bound)?;
    let Some(session) = session else {
        return Err(run_narrowed());
    };
    if bound.carried.as_ref() != Some(carried) || session.id != carried.session {
        return Err(Refusal::new(
            carry::words::CARRY_SESSION_ENDED,
            "the forward names a session that does not match its frozen run binding",
        ));
    }
    if !input.place.is_inside(&session.place) {
        return Err(Refusal::new(
            carry::words::CARRY_OUTSIDE_PLACE,
            format!(
                "the forward acts outside the place the session of {} was opened at",
                session.bridge
            ),
        ));
    }
    if input.money.as_ref().is_some_and(|money| {
        matches!(money.line, core_pack_api::LineRead::Line(_))
            || matches!(money.amount, core_pack_api::Amount::Given(_))
    }) {
        return Err(Refusal::new(
            carry::words::CARRY_PAYER_NOT_BOUND,
            format!(
                "a forward through {} names no payer line and no amount: it pays only from the line of the session's place, at the price a Setting sets",
                session.bridge
            ),
        ));
    }
    Ok(())
}

/// Equivalent of `core_gate_read::carry::line_bound` for a resumed frozen carried act (or nested
/// call inside one) after normal step completion.
pub(crate) fn line_bound(
    read: &ReadState,
    carried: &CarriedBy,
    bound: &RunBoundMeta,
    money: &judge::Money,
) -> Result<(), Refusal> {
    let judge::Money::Hold { line, unit, .. } = money else {
        return Ok(());
    };
    let (_, session) = resolve_frozen_cut(read, bound)?;
    let Some(session) = session else {
        return Err(run_narrowed());
    };
    if bound.carried.as_ref() != Some(carried) || session.id != carried.session {
        return Err(Refusal::new(
            carry::words::CARRY_SESSION_ENDED,
            "the forward names a session that does not match its frozen run binding",
        ));
    }
    let above = judge::parent_chain_of(read, &session.place)?;
    match core_line::line_of_place(&read.snapshot, &session.place, &above.ancestors, unit)? {
        Some(bound_line) if bound_line.line == line.line => Ok(()),
        _ => Err(Refusal::new(
            carry::words::CARRY_PAYER_NOT_BOUND,
            format!(
                "the line {} is not the line of the session's place of {}: a forward pays only from that line",
                line.line.0, session.bridge
            ),
        )),
    }
}
