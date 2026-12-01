//! Need G81: the due rows a pack's body arms and disarms with its answer (`core_pack_api::ArmMove`). The body
//! names a job and a row; the Gate judges both and writes Schedule's rows in the commit of the act's own batch.

use super::words;
use crate::Gate;
use core_base::register::{Name, Refusal};
use core_pack_api::{ArmMove, VerbDecl};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, RowKey, View, Want};
use std::collections::BTreeMap;

/// Schedule's batch for the arm moves of one answer, or the refusal of the whole act. `view` is the narrowed
/// view of the act, so a row the act could not read is no row to arm for.
///
/// A body arms only a job its OWN pack declared at its subject, about a row of a kind its own pack declared (a row its acts may
/// write: in a table of its own, or a record Memory keeps for it) that its batch puts or its view gives, from a
/// write, and for a row the batch does not put only inside the place the act was judged at. The due row names no armer: the firing is
/// the pack's own act, judged under the power the job declares from the pack's own Grant, at the row's place.
/// Of two moves for one job and row in one answer the last holds. A disarm of what is not armed writes nothing; a
/// disarm of a row whose run is in flight leaves the row to its run's end and forgets an arming made again meanwhile.
pub(super) fn batch_of(gate: &Gate, view: &dyn View, judged_at: &Place, owner: &Name, verb: &VerbDecl, batch: &Batch, arms: &[ArmMove], now: Moment) -> Result<Batch, Refusal> {
    let refuse = |why: String| Err(Refusal::new(words::ARM_REFUSED, why));
    if arms.is_empty() {
        return Ok(Batch::new());
    }
    if !verb.is_write() {
        return refuse(format!("the read {} answered with a job to arm; a read arms nothing", verb.name));
    }
    let mut last: BTreeMap<(&Name, &RowKey), &ArmMove> = BTreeMap::new();
    for arm in arms {
        let (ArmMove::Arm { job, about, .. } | ArmMove::Disarm { job, about }) = arm;
        last.insert((job, about), arm);
    }
    let mut out = Batch::new();
    for ((job, about), arm) in last {
        let declared = gate.tables.jobs.declared(job).filter(|d| &d.owner == owner && owner != &core_pack::CORE).and_then(|_| gate.tables.jobs.get(job));
        let Some(decl) = declared else {
            return refuse(format!("the pack {owner} declares no job {job}: a body arms and disarms only a job its own pack declared"));
        };
        match arm {
            ArmMove::Arm { due_at, .. } => {
                // The firing runs at the row's place only for a job that says it fires at its subject (card T5).
                if decl.place != core_decls::schedule::JobPlace::Subject {
                    return refuse(format!("the job {job} is armed for a row and is declared at the vault's level: declare it `at_its_subject()`, so that it fires at the place of its row"));
                }
                // The row as this batch leaves it, else as the act's view gives it: its kind and its place.
                let in_batch = batch.wants.iter().rev().find_map(|want| match want {
                    Want::Put(draft) if &draft.key == about => Some(Some((draft.kind.clone(), draft.place))),
                    Want::Delete(key) if key == about => Some(None),
                    _ => None,
                });
                // A row the batch does not put is judged as a put of it would be: its place is inside the place the
                // act was judged at for its write. That the view gives it is a read, and a read arms nothing.
                let held = || view.get(about).filter(|row| row.place.is_inside(judged_at)).map(|row| (row.kind.clone(), row.place));
                let Some((kind, place)) = in_batch.unwrap_or_else(held) else {
                    return refuse(format!("the job {job} is armed for a row of {} that this act neither puts nor may write to: it does not stand, the act may not read it, or its place is outside the place of the act", about.table));
                };
                if gate.tables.kinds.owner_of(&kind) != Some(owner) {
                    return refuse(format!("the job {job} is armed for a row of the kind {kind}, which the pack {owner} did not declare"));
                }
                let arming = core_schedule::Arming { now, place, this_copy: gate.copy.storage, armed_by: None };
                out = out.and(core_schedule::arm_about(&gate.store.snapshot(), decl, about, *due_at, &arming)?);
            }
            ArmMove::Disarm { .. } => {
                let key = core_schedule::due_key_about(job, about);
                let store = gate.store.snapshot();
                match store.get(&key.row_key()).and_then(|row| core_schedule::DueRow::from_row(&row)) {
                    // Not armed: no fault.
                    None => {}
                    // A run of the row is in flight: its end takes the row; an arming made again meanwhile is forgotten.
                    Some(row) if row.started_at().is_some() => out = out.and(core_schedule::forget_arming_in_flight(&store, &key, now)?),
                    Some(_) => out = out.and(core_schedule::disarm(&store, &key, now)?),
                }
            }
        }
    }
    Ok(out)
}
