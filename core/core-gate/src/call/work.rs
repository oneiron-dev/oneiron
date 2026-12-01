//! Need G4, the two ends of a pack's own work inside an act's commit: the pieces of work a body enqueues with its
//! answer (`core_pack_api::EnqueueWork`), and, for the act that is one try of such work, the end of its try with
//! the entry's next move (`core_pack_api::NextMove`). Run makes the rows; the Gate judges and writes.

use super::{Flight, words};
use crate::judge::Judged;
use crate::types::{Origin, ReadState, Times};
use crate::Gate;
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_machine::MachineId;
use core_pack_api::{EnqueueWork, NextMove};
use core_rows::scope::Moment;
use core_rows::store::Batch;
use core_run::{PackTryEnd, StartedUnder, WorkId};

/// Run's batch for what one answer says of work, or the refusal of the whole act.
///
/// A body enqueues only a kind its OWN pack declared, from a write. The work is made at the act's place; its
/// entry runs there, as the pack's own act. For a try's own act: the running try of its work is ended as the
/// entry's next move says, in this same commit, behind Run's fence.
#[allow(clippy::too_many_arguments)]
pub(super) fn batch_of(gate: &Gate, read: &ReadState, f: &Flight, judged: &Judged, enqueued: &[EnqueueWork], next: &NextMove, under: &[Id], times: Times) -> Result<Batch, Refusal> {
    let here = core_run::Here { machine: MachineId(gate.machine), copy: gate.copy, now: times.authority };
    let view = &read.snapshot;
    let mut out = Batch::new();
    if !enqueued.is_empty() && !judged.verb.is_write() {
        return Err(Refusal::new(words::ENQUEUE_REFUSED, format!("the read {} answered with work to enqueue; a read enqueues nothing", judged.verb.name)));
    }
    let lease_ms = if enqueued.is_empty() { 0 } else { crate::tick::lease_ms(gate)? };
    for piece in enqueued {
        let Some((_, decl)) = read.tables.work.get(&piece.kind).filter(|(owner, _)| owner == &judged.owner) else {
            return Err(Refusal::new(words::ENQUEUE_REFUSED, format!("the pack {} declares no kind of work {}: a body enqueues only a kind its own pack declared", judged.owner, piece.kind)));
        };
        let new = core_run::NewPackWork {
            pack: &judged.owner,
            kind: &decl.name,
            may_be_taken_again: decl.may_be_taken_again,
            tried_again_on: &decl.tried_again_on,
            key: &piece.key,
            bytes: &piece.bytes,
            place: judged.input.place,
            started_under: StartedUnder { act: f.call.0, grant: under.first().copied() },
        };
        out = out.and(core_run::enqueue_pack_work(view, &here, new, lease_ms)?);
    }
    let Origin::Work { work, .. } = &f.origin else { return Ok(out) };
    let work = WorkId(*work);
    let open = core_run::read_work(view, work).and_then(|w| w.open_try()).and_then(|t| core_run::read_try(view, t));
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
