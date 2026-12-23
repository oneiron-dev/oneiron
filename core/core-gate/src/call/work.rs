//! Need G4, the two ends of a pack's own work inside an act's commit: the pieces of work a body enqueues with its
//! answer (`core_pack_api::EnqueueWork`), and, for the act that is one try of such work, the end of its try with
//! the entry's next move (`core_pack_api::NextMove`). Run makes the rows; the Gate judges and writes.

use super::{Flight, words};
use crate::Gate;
use crate::judge::Judged;
use crate::types::{Origin, ReadState, Times};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_gate_read::carry;
use core_machine::MachineId;
use core_pack_api::{EnqueueWork, NextMove};
use core_rows::scope::Moment;
use core_rows::store::Batch;
use core_run::{PackTryEnd, StartedUnder, WorkId};

pub(crate) struct HookSource {
    pub place: core_rows::scope::Place,
    pub actor: core_decls::grant::Holder,
    pub act: Id,
}

/// Run's batch for what one answer says of work, or the refusal of the whole act.
///
/// A body enqueues only a kind its OWN pack declared, from a write. The work is made at the act's place; its
/// entry runs there, as the pack's own act. For a try's own act: the running try of its work is ended as the
/// entry's next move says, in this same commit, behind Run's fence.
/// An enqueue of a key whose work stands failed and is not asked again here (`core_run::pack_work_not_asked_again`)
/// makes nothing and refuses nothing: the act goes on, and a note on the act says so, with Run's word.
#[allow(clippy::too_many_arguments)]
pub(super) fn batch_of(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    output: &[u8],
    enqueued: &[EnqueueWork],
    about: &[core_pack_api::WorkAbout],
    next: &NextMove,
    under: &[Id],
    active_cut: Option<&super::run_cut::ActiveCut>,
    times: Times,
    notes: &mut Vec<super::measurement::HookNote>,
) -> Result<Batch, Refusal> {
    let here = core_run::Here {
        machine: MachineId(gate.machine),
        copy: gate.copy,
        now: times.authority,
    };
    let view = &read.snapshot;
    let mut out = Batch::new();
    if !enqueued.is_empty() && !judged.verb.is_write() {
        return Err(Refusal::new(
            words::ENQUEUE_REFUSED,
            format!(
                "the read {} answered with work to enqueue; a read enqueues nothing",
                judged.verb.name
            ),
        ));
    }
    if super::run_cut::spawn::is_blind_submitted(f.call)
        || active_cut.is_some_and(|a| a.is_dispatch_seat_fill(f))
    {
        super::run_cut::spawn::clear_flight(f.call);
        if !enqueued.is_empty() {
            return Err(Refusal::new(
                carry::words::CARRY_ANSWER_NOT_KEPT,
                "a bound seat fill enqueues no work",
            ));
        }
    }
    let launch_cut = f.from_outer.launch_cut.as_ref();
    if !enqueued.is_empty() && launch_cut.is_some() {
        let _ = super::run_cut::validate_launch_before_enqueue(read, f, judged)?;
    }
    if super::run_cut::spawn::is_production_dispatch_spawn_judged(read, judged) {
        let spawn_batch = dispatch_spawn_batch(
            gate, read, &here, f, judged, output, enqueued, about, under, active_cut,
        );
        super::run_cut::spawn::clear_flight(f.call);
        out = out.and(spawn_batch?);
    } else {
        out = out.and(ordinary_enqueue_batch(
            gate, read, &here, f, judged, enqueued, about, under, launch_cut, active_cut, notes,
        )?);
    }
    let Origin::Work { work, .. } = &f.origin else {
        return Ok(out);
    };
    let work = WorkId(*work);
    let open = core_run::open_try_of(view, work);
    let Some((tr, holder)) = open.and_then(|tr| Some((tr.reference(), tr.holder()?))) else {
        return Err(Refusal::new(
            core_run::words::NO_SUCH_TRY,
            "this act is a try of work that has no running try here",
        ));
    };
    let how = match next.clone() {
        NextMove::Done => PackTryEnd::Done,
        NextMove::TryAgainAfter { after_ms, left } => PackTryEnd::TryAgain {
            not_before: Moment(times.authority.0.saturating_add(after_ms)),
            left,
        },
        NextMove::GiveUp { word } => PackTryEnd::GaveUp { word },
    };
    Ok(out.and(core_run::pack_try_ended(
        view, &here, work, tr, &holder, how,
    )?))
}

#[allow(clippy::too_many_arguments)]
fn ordinary_enqueue_batch(
    gate: &Gate,
    read: &ReadState,
    here: &core_run::Here,
    f: &Flight,
    judged: &Judged,
    enqueued: &[EnqueueWork],
    about: &[core_pack_api::WorkAbout],
    under: &[Id],
    launch_cut: Option<&core_pack_api::carry::RunCut>,
    active_cut: Option<&super::run_cut::ActiveCut>,
    notes: &mut Vec<super::measurement::HookNote>,
) -> Result<Batch, Refusal> {
    let view = &read.snapshot;
    let mut out = Batch::new();
    for piece in enqueued {
        // Need MQ-N2: the rows this piece is about, as the answer named them; Run keeps them for their erase.
        let rows: Vec<core_rows::store::RowKey> = about
            .iter()
            .filter(|a| a.kind == piece.kind && a.key == piece.key)
            .map(|a| a.about.clone())
            .collect();
        let work = core_run::pack_work_id(&judged.owner, &piece.kind, &piece.key);
        let prior_cut = super::run_cut::prior_cut_for_work(view, work)?;
        let wants_cut = launch_cut.is_some() || active_cut.is_some();
        let bound_ref = wants_cut.then(|| super::run_cut::binding_id(work, f.call.0));
        let made = enqueue_one(
            gate,
            read,
            here,
            &judged.owner,
            piece,
            &rows,
            judged.input.place,
            StartedUnder {
                act: f.call.0,
                grant: under.first().copied(),
            },
            Some(core_run::Asker::Person(f.actor.holder().id)),
            f.actor.holder(),
            bound_ref,
        )?;
        if !made.is_empty() {
            if !wants_cut && prior_cut.is_some() {
                return Err(super::run_cut::run_narrowed());
            }
            let (session_batch, session_id) = carry_session_opened(read, f, judged, piece)?;
            if wants_cut {
                let cut_batch = open_cut_for_enqueue(
                    read,
                    f,
                    judged,
                    piece,
                    work,
                    session_id,
                    launch_cut,
                    active_cut,
                    prior_cut.as_ref(),
                )?;
                out = out.and(cut_batch);
            }
            out = out.and(session_batch);
        }
        out = out.and(made);
        if let Some(word) = core_run::pack_work_not_asked_again(view, here, work) {
            let msg = format!(
                "the enqueue made nothing: work of this kind and key stands failed \
                 and is not asked again here ({word})"
            );
            notes.push(super::measurement::HookNote::of(&piece.kind, msg));
        }
    }
    Ok(out)
}

/// Run's batch for one piece of work of a kind that `pack` itself declared, made at `place`.
/// The work keeps the proved actor of the act `f` that enqueues it (need CRIT-RUN-ACTOR).
#[allow(clippy::too_many_arguments)]
fn enqueue_one(
    gate: &Gate,
    read: &ReadState,
    here: &core_run::Here,
    pack: &Name,
    piece: &EnqueueWork,
    about: &[core_rows::store::RowKey],
    place: core_rows::scope::Place,
    started_under: StartedUnder,
    asker: Option<core_run::Asker>,
    actor: core_decls::grant::Holder,
    run_cut: Option<Id>,
) -> Result<Batch, Refusal> {
    let Some((_, decl)) = read
        .tables
        .work
        .get(&piece.kind)
        .filter(|(owner, _)| owner == pack)
    else {
        return Err(Refusal::new(
            words::ENQUEUE_REFUSED,
            format!(
                "the pack {pack} declares no kind of work {}: a body enqueues only a kind its own pack declared",
                piece.kind
            ),
        ));
    };
    let new = core_run::NewPackWork {
        pack,
        kind: &decl.name,
        may_be_taken_again: decl.may_be_taken_again,
        tried_again_on: &decl.tried_again_on,
        key: &piece.key,
        bytes: &piece.bytes,
        place,
        started_under,
        asker,
        started_by: Some(actor),
    };
    let mut named: std::collections::BTreeSet<MachineId> =
        gate.folded.machine.everyone_in().into_iter().collect();
    named.insert(here.machine);
    new.enqueue_about_with_cut_for(
        &read.snapshot,
        here,
        about,
        run_cut,
        named,
        crate::tick::lease_ms(gate)?,
    )
}

#[allow(clippy::too_many_arguments)]
fn dispatch_spawn_batch(
    gate: &Gate,
    read: &ReadState,
    here: &core_run::Here,
    f: &Flight,
    judged: &Judged,
    output: &[u8],
    enqueued: &[EnqueueWork],
    about: &[core_pack_api::WorkAbout],
    under: &[Id],
    active_cut: Option<&super::run_cut::ActiveCut>,
) -> Result<Batch, Refusal> {
    if enqueued.is_empty()
        && super::run_cut::spawn::forks::repeat(read, f, judged, active_cut, output)?
    {
        return Ok(Batch::new());
    }
    let bound = super::run_cut::spawn::bind_spawn(read, f, judged, active_cut)?;
    let prior_cut = super::run_cut::prior_cut_for_work(&read.snapshot, bound.work)?;
    if enqueued.is_empty() {
        super::run_cut::spawn::validate_spawn_repeat(prior_cut.as_ref(), &bound, output)?;
        return Ok(Batch::new());
    }
    if enqueued.len() != 1 || prior_cut.is_some() || bound.child_draft.is_none() {
        return Err(super::run_cut::run_narrowed());
    }
    let piece = &enqueued[0];
    super::run_cut::spawn::validate_spawn_enqueue(piece, &bound, active_cut, output)?;
    let rows: Vec<core_rows::store::RowKey> = about
        .iter()
        .filter(|a| a.kind == piece.kind && a.key == piece.key)
        .map(|a| a.about.clone())
        .collect();
    let bound_ref = Some(super::run_cut::binding_id(bound.work, f.call.0));
    let made = enqueue_one(
        gate,
        read,
        here,
        &judged.owner,
        piece,
        &rows,
        judged.input.place,
        StartedUnder {
            act: f.call.0,
            grant: under.first().copied(),
        },
        Some(core_run::Asker::Person(f.actor.holder().id)),
        f.actor.holder(),
        bound_ref,
    )?;
    if made.is_empty() {
        return Err(super::run_cut::run_narrowed());
    }
    let (session_batch, session_id) = dispatch_carry_session(read, f, judged, &bound)?;
    let fork_batch = super::run_cut::spawn::forks::protect(&bound)?;
    let args = super::run_cut::OpenCutArgs {
        work: bound.work,
        opening_act: f.call.0,
        opening_request: f.request,
        pack: &judged.owner,
        work_kind: &piece.kind,
        launch_place: judged.input.place,
        starter: f.actor.holder(),
        agent: bound.agent,
        session: Some(session_id),
        cut: bound.cut,
        powers: Some(bound.powers),
        seat: Some(bound.seat_pin),
        run_id_override: Some(bound.child),
        spawn: Some(bound.binding),
        preserve_child_agent: true,
        parent: active_cut,
        prior: None,
        hold_ceiling: f.from_outer.launch_hold_ceiling.clone(),
    };
    let cut_batch = super::run_cut::open_cut(read, args)?;
    let layout_batch = super::run_cut::layout::bind(
        read,
        judged,
        active_cut,
        f.actor.holder().id,
        bound.child,
        bound.agent,
    );
    Ok(cut_batch
        .and(fork_batch)
        .and(session_batch)
        .and(layout_batch)
        .and(made))
}

fn dispatch_carry_session(
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    bound: &super::run_cut::spawn::BoundSpawn,
) -> Result<(Batch, core_pack_api::CarrySessionId), Refusal> {
    let pin = read
        .tables
        .pins
        .iter()
        .find(|p| p.name == judged.owner)
        .cloned()
        .ok_or_else(super::run_cut::run_narrowed)?;
    let id = carry::session_id(bound.work, f.call);
    let session = carry::CarrySession {
        id,
        caller: core_decls::grant::Holder::person(core_people::PersonId(bound.agent)),
        sign_in_alone: bound.sign_in_alone,
        bridge: judged.owner.clone(),
        pin,
        work: bound.work.0,
        opened_by: f.call.0,
        place: judged.input.place,
        targets: Vec::new(),
        reads_only: false,
        seat: Some(bound.seat_pin.clone()),
        opened: read.times.authority,
    };
    let key = carry::session_key(bound.work);
    let draft = core_rows::store::Draft::in_form(
        key,
        carry::KIND_CARRY_SESSION,
        judged.input.place,
        &session,
    )
    .map_err(|why| {
        Refusal::new(
            words::ENQUEUE_REFUSED,
            format!("the dispatch carry session does not encode: {why}"),
        )
    })?;
    Ok((Batch::new().put(draft), id))
}

#[allow(clippy::too_many_arguments)]
fn open_cut_for_enqueue(
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    piece: &EnqueueWork,
    work: WorkId,
    session: Option<core_pack_api::CarrySessionId>,
    launch_cut: Option<&core_pack_api::carry::RunCut>,
    parent: Option<&super::run_cut::ActiveCut>,
    prior: Option<&super::run_cut::RunCutRecord>,
) -> Result<Batch, Refusal> {
    let cut = launch_cut.cloned().unwrap_or_default();
    let (starter, agent) = match parent {
        Some(p) => (p.record.starter, p.record.agent),
        None => (f.actor.holder(), f.actor.holder().id),
    };
    let args = super::run_cut::OpenCutArgs {
        work,
        opening_act: f.call.0,
        opening_request: f.request,
        pack: &judged.owner,
        work_kind: &piece.kind,
        launch_place: judged.input.place,
        starter,
        agent,
        session,
        cut,
        powers: None,
        seat: None,
        run_id_override: None,
        spawn: None,
        preserve_child_agent: false,
        parent,
        prior,
        hold_ceiling: f.from_outer.launch_hold_ceiling.clone(),
    };
    super::run_cut::open_cut(read, args)
}

/// The calls the hooks after the verb enqueued (`hooks::HookWork`), as Run's batch for this act's commit: each is
/// one piece of work of the hook's own pack, at the act's place, started by this act. A hook after the verb
/// refuses nothing: a call that is not taken (after a read; a verb that is no kind of work of the hook's own
/// pack) is a note on the act, and the act goes on.
/// Need SKILL-N4: a call whose key or bytes hold a value of a pattern of Secret's scan other than `allowed` is not
/// taken either, and its note names the pattern, never a byte.
#[allow(clippy::too_many_arguments)]
pub(crate) fn batch_of_hooks(
    gate: &Gate,
    read: &ReadState,
    source: HookSource,
    owed: &[super::hooks::HookWork],
    allowed: Option<&Name>,
    times: Times,
    notes: &mut Vec<super::measurement::HookNote>,
) -> Batch {
    batch_of_hooks_in_cut(gate, read, source, owed, allowed, None, times, notes)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn batch_of_hooks_in_cut(
    gate: &Gate,
    read: &ReadState,
    source: HookSource,
    owed: &[super::hooks::HookWork],
    allowed: Option<&Name>,
    active_cut: Option<&super::run_cut::ActiveCut>,
    times: Times,
    notes: &mut Vec<super::measurement::HookNote>,
) -> Batch {
    let here = core_run::Here {
        machine: MachineId(gate.machine),
        copy: gate.copy,
        now: times.authority,
    };
    let mut out = Batch::new();
    for work in owed {
        if let Some(pattern) = core_secret::scan::first_pattern_in(&work.piece.key, allowed)
            .or_else(|| core_secret::scan::first_pattern_in_stored(&work.piece.bytes, allowed))
        {
            notes.push(super::measurement::HookNote::of(&work.hook, format!("the hook's enqueued call was not taken: its key or bytes hold a value of the pattern {pattern}")));
            continue;
        }
        let work_id = core_run::pack_work_id(&work.pack, &work.piece.kind, &work.piece.key);
        let prior_cut = match super::run_cut::prior_cut_for_work(&read.snapshot, work_id) {
            Ok(p) => p,
            Err(refusal) => {
                notes.push(super::measurement::HookNote::of(
                    &work.hook,
                    format!("the hook's enqueued call was not taken: {}", refusal.why),
                ));
                continue;
            }
        };
        if active_cut.is_none() && prior_cut.is_some() {
            notes.push(super::measurement::HookNote::of(
                &work.hook,
                "the hook's enqueued call was not taken: work key has a prior narrowed run cut"
                    .into(),
            ));
            continue;
        }
        let bound_ref = active_cut.map(|_| super::run_cut::binding_id(work_id, source.act));
        // No Grant is recorded as the start's: the act that started it ran under its CALLER's Grant, which is not
        // the hook's pack's, and each try of the work is judged anew under the pack's own Grant at the tick. After a
        // read too (the packs' needs RANK-N1, CE1-N1): the read stays a read, and the work is the pack's own later act.
        let made = enqueue_one(
            gate,
            read,
            &here,
            &work.pack,
            &work.piece,
            &[],
            source.place,
            StartedUnder {
                act: source.act,
                grant: None,
            },
            None,
            source.actor,
            bound_ref,
        );
        match made {
            Ok(batch) if !batch.is_empty() => {
                if let Some(parent) = active_cut {
                    let args = super::run_cut::OpenCutArgs {
                        work: work_id,
                        opening_act: source.act,
                        opening_request: source.act,
                        pack: &work.pack,
                        work_kind: &work.piece.kind,
                        launch_place: source.place,
                        starter: parent.record.starter,
                        agent: parent.record.agent,
                        session: None,
                        cut: core_pack_api::carry::RunCut::default(),
                        powers: None,
                        seat: None,
                        run_id_override: None,
                        spawn: None,
                        preserve_child_agent: false,
                        parent: Some(parent),
                        prior: prior_cut.as_ref(),
                        hold_ceiling: None,
                    };
                    match super::run_cut::open_cut(read, args) {
                        Ok(cut_batch) => out = out.and(cut_batch).and(batch),
                        Err(refusal) => notes.push(super::measurement::HookNote::of(
                            &work.hook,
                            format!("the hook's enqueued call was not taken: {}", refusal.why),
                        )),
                    }
                } else {
                    out = out.and(batch);
                }
            }
            Ok(batch) => out = out.and(batch),
            Err(refusal) => notes.push(super::measurement::HookNote::of(
                &work.hook,
                format!("the hook's enqueued call was not taken: {}", refusal.why),
            )),
        }
    }
    out
}

/// Need G34 (DESIGN-READING lines 3 and 4): the carry session a call opens, in the commit of the run it starts. Only
/// a PERSON's own call through the Gate's door (no body, hook, job, try or held act made it) of a verb its pack
/// declares as a carry entry of the kind of a run, whose enqueue made a new run, opens one; it binds that person as
/// proved, the bridge's pin in force, the run, the place the call was judged at and the declared targets. Every
/// other enqueue opens none.
fn carry_session_opened(
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    piece: &EnqueueWork,
) -> Result<(Batch, Option<core_pack_api::CarrySessionId>), Refusal> {
    let crate::judge::ProvedActor::Person(proved) = &f.actor else {
        return Ok((Batch::new(), None));
    };
    if !matches!(f.origin, Origin::Host) {
        return Ok((Batch::new(), None));
    }
    let Some(pin) = read.tables.pins.iter().find(|pin| pin.name == judged.owner) else {
        return Ok((Batch::new(), None));
    };
    let Some((_, carry)) = read
        .tables
        .carries
        .get(&judged.verb.name)
        .filter(|(owner, carry)| {
            owner == &judged.owner && carry.live == core_pack_api::CarryLive::Run
        })
    else {
        return Ok((Batch::new(), None));
    };
    let work = core_run::pack_work_id(&judged.owner, &piece.kind, &piece.key);
    let id = carry::session_id(work, f.call);
    let session = carry::CarrySession {
        id,
        caller: f.actor.holder(),
        sign_in_alone: matches!(proved.kind, core_people::ProofKind::SignIn),
        bridge: judged.owner.clone(),
        pin: pin.clone(),
        work: work.0,
        opened_by: f.call.0,
        place: judged.input.place,
        targets: carry.targets.clone(),
        reads_only: carry.reads_only,
        seat: None,
        opened: read.times.authority,
    };
    let key = carry::session_key(work);
    let draft = core_rows::store::Draft::in_form(
        key,
        carry::KIND_CARRY_SESSION,
        judged.input.place,
        &session,
    )
    .map_err(|why| {
        Refusal::new(
            words::ENQUEUE_REFUSED,
            format!("the carry session does not encode: {why}"),
        )
    })?;
    Ok((Batch::new().put(draft), Some(id)))
}
