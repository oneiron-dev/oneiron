//! Need G4, the two ends of a pack's own work inside an act's commit: the pieces of work a body enqueues with its
//! answer (`core_pack_api::EnqueueWork`), and, for the act that is one try of such work, the end of its try with
//! the entry's next move (`core_pack_api::NextMove`). Run makes the rows; the Gate judges and writes.

use super::{Flight, words};
use core_gate_read::carry;
use crate::judge::Judged;
use crate::types::{Origin, ReadState, Times};
use crate::Gate;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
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
pub(super) fn batch_of(gate: &Gate, read: &ReadState, f: &Flight, judged: &Judged, enqueued: &[EnqueueWork], about: &[core_pack_api::WorkAbout], next: &NextMove, under: &[Id], times: Times, notes: &mut Vec<super::measurement::HookNote>) -> Result<Batch, Refusal> {
    let here = core_run::Here { machine: MachineId(gate.machine), copy: gate.copy, now: times.authority };
    let view = &read.snapshot;
    let mut out = Batch::new();
    if !enqueued.is_empty() && !judged.verb.is_write() {
        return Err(Refusal::new(words::ENQUEUE_REFUSED, format!("the read {} answered with work to enqueue; a read enqueues nothing", judged.verb.name)));
    }
    for piece in enqueued {
        // Need MQ-N2: the rows this piece is about, as the answer named them; Run keeps them for their erase.
        let rows: Vec<core_rows::store::RowKey> = about.iter().filter(|a| a.kind == piece.kind && a.key == piece.key).map(|a| a.about.clone()).collect();
        let made = enqueue_one(
            gate, read, &here, &judged.owner, piece, &rows, judged.input.place,
            StartedUnder { act: f.call.0, grant: under.first().copied() },
            Some(core_run::Asker::Person(f.actor.holder().id)), f.actor.holder(),
        )?;
        if !made.is_empty() {
            out = out.and(carry_session_opened(read, f, judged, piece)?);
        }
        out = out.and(made);
        if let Some(word) = core_run::pack_work_not_asked_again(view, &here, core_run::pack_work_id(&judged.owner, &piece.kind, &piece.key)) {
            notes.push(super::measurement::HookNote::of(&piece.kind, format!("the enqueue made nothing: work of this kind and key stands failed and is not asked again here ({word})")));
        }
    }
    let Origin::Work { work, .. } = &f.origin else { return Ok(out) };
    let work = WorkId(*work);
    let open = core_run::open_try_of(view, work);
    let Some((tr, holder)) = open.and_then(|tr| Some((tr.reference(), tr.holder()?))) else {
        return Err(Refusal::new(core_run::words::NO_SUCH_TRY, "this act is a try of work that has no running try here"));
    };
    let how = match next.clone() {
        NextMove::Done => PackTryEnd::Done,
        NextMove::TryAgainAfter { after_ms, left } => PackTryEnd::TryAgain { not_before: Moment(times.authority.0.saturating_add(after_ms)), left },
        NextMove::GiveUp { word } => PackTryEnd::GaveUp { word },
    };
    Ok(out.and(core_run::pack_try_ended(view, &here, work, tr, &holder, how)?))
}

/// Run's batch for one piece of work of a kind that `pack` itself declared, made at `place`.
/// The work keeps the proved actor of the act `f` that enqueues it (need CRIT-RUN-ACTOR).
#[allow(clippy::too_many_arguments)]
fn enqueue_one(
    gate: &Gate, read: &ReadState, here: &core_run::Here, pack: &Name, piece: &EnqueueWork,
    about: &[core_rows::store::RowKey], place: core_rows::scope::Place,
    started_under: StartedUnder, asker: Option<core_run::Asker>, actor: core_decls::grant::Holder,
) -> Result<Batch, Refusal> {
    let Some((_, decl)) = read.tables.work.get(&piece.kind).filter(|(owner, _)| owner == pack) else {
        return Err(Refusal::new(words::ENQUEUE_REFUSED, format!("the pack {pack} declares no kind of work {}: a body enqueues only a kind its own pack declared", piece.kind)));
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
    core_run::enqueue_pack_work_about(&read.snapshot, here, new, about, crate::tick::lease_ms(gate)?)
}

/// The calls the hooks after the verb enqueued (`hooks::HookWork`), as Run's batch for this act's commit: each is
/// one piece of work of the hook's own pack, at the act's place, started by this act. A hook after the verb
/// refuses nothing: a call that is not taken (after a read; a verb that is no kind of work of the hook's own
/// pack) is a note on the act, and the act goes on.
/// Need SKILL-N4: a call whose key or bytes hold a value of a pattern of Secret's scan other than `allowed` is not
/// taken either, and its note names the pattern, never a byte.
#[allow(clippy::too_many_arguments)]
pub(crate) fn batch_of_hooks(
    gate: &Gate, read: &ReadState, source: HookSource, owed: &[super::hooks::HookWork],
    allowed: Option<&Name>, times: Times, notes: &mut Vec<super::measurement::HookNote>,
) -> Batch {
    let here = core_run::Here { machine: MachineId(gate.machine), copy: gate.copy, now: times.authority };
    let mut out = Batch::new();
    for work in owed {
        if let Some(pattern) = core_secret::scan::first_pattern_in(&work.piece.key, allowed).or_else(|| core_secret::scan::first_pattern_in_stored(&work.piece.bytes, allowed)) {
            notes.push(super::measurement::HookNote::of(&work.hook, format!("the hook's enqueued call was not taken: its key or bytes hold a value of the pattern {pattern}")));
            continue;
        }
        // No Grant is recorded as the start's: the act that started it ran under its CALLER's Grant, which is not
        // the hook's pack's, and each try of the work is judged anew under the pack's own Grant at the tick. After a
        // read too (the packs' needs RANK-N1, CE1-N1): the read stays a read, and the work is the pack's own later act.
        let made = enqueue_one(
            gate, read, &here, &work.pack, &work.piece, &[], source.place,
            StartedUnder { act: source.act, grant: None }, None, source.actor,
        );
        match made {
            Ok(batch) => out = out.and(batch),
            Err(refusal) => notes.push(super::measurement::HookNote::of(&work.hook, format!("the hook's enqueued call was not taken: {}", refusal.why))),
        }
    }
    out
}

/// Need G34 (DESIGN-READING lines 3 and 4): the carry session a call opens, in the commit of the run it starts. Only
/// a PERSON's own call through the Gate's door (no body, hook, job, try or held act made it) of a verb its pack
/// declares as a carry entry of the kind of a run, whose enqueue made a new run, opens one; it binds that person as
/// proved, the bridge's pin in force, the run, the place the call was judged at and the declared targets. Every
/// other enqueue opens none.
fn carry_session_opened(read: &ReadState, f: &Flight, judged: &Judged, piece: &EnqueueWork) -> Result<Batch, Refusal> {
    let crate::judge::ProvedActor::Person(proved) = &f.actor else { return Ok(Batch::new()) };
    if !matches!(f.origin, Origin::Host) {
        return Ok(Batch::new());
    }
    let Some(pin) = read.tables.pins.iter().find(|pin| pin.name == judged.owner) else { return Ok(Batch::new()) };
    let Some((_, carry)) = read.tables.carries.get(&judged.verb.name).filter(|(owner, carry)| owner == &judged.owner && carry.live == core_pack_api::CarryLive::Run) else { return Ok(Batch::new()) };
    let work = core_run::pack_work_id(&judged.owner, &piece.kind, &piece.key);
    let session = carry::CarrySession {
        id: carry::session_id(work, f.call),
        caller: f.actor.holder(),
        sign_in_alone: matches!(proved.kind, core_people::ProofKind::SignIn),
        bridge: judged.owner.clone(),
        pin: pin.clone(),
        work: work.0,
        opened_by: f.call.0,
        place: judged.input.place,
        targets: carry.targets.clone(),
        reads_only: carry.reads_only,
        opened: read.times.authority,
    };
    let key = carry::session_key(work);
    let draft = core_rows::store::Draft::in_form(key, carry::KIND_CARRY_SESSION, judged.input.place, &session).map_err(|why| Refusal::new(words::ENQUEUE_REFUSED, format!("the carry session does not encode: {why}")))?;
    Ok(Batch::new().put(draft))
}
