//! The step for the texts the packs ship (`core_pack::files::text`), once for each file in force that a vault keeps a
//! branch of:
//! - the change of a file that no commit staged when its pin came into force is staged now: the pin came with the rows of
//!   another machine, or the bytes came with a later build. Nothing says it is owed but the rows themselves: the pin in
//!   force, and the file the branch rests on;
//! - each staged change is put to an Owner, once, on the machine that staged it; an ask about a file that a later one
//!   took the place of is withdrawn.

use super::{CoreCommit, Pass, land};
use crate::Gate;
use crate::call::{ask_an_owner, no_longer_asked};
use crate::core_body::part_a::pack::text_update::staged_change;
use core_base::register::{Name, Refusal};
use core_gate_read::shipped_text::{branches, line_rests_on, mark_asked};
use core_pack::files::text::{ShippedFile, Staged, is_current};
use core_pack_api::Pin;
use core_rows::memory::{WriteContext, Writer, WriterClass};
use core_rows::store::{Batch, KindDecl};

/// The core's own work of this step, as its receipts name it.
const WORK_TEXT_UPDATE: Name = Name::new("pack.text_update");

pub(super) fn updates(gate: &mut Gate, pass: &mut Pass<'_>) {
    // What is owed is a function of the rows and of this build alone: with no commit since this step last came to its
    // end, nothing new is.
    let seq = gate.seq();
    if gate.texts_looked_through == seq {
        return;
    }
    let tables = gate.tables.clone();
    for (pin, shipped) in tables.texts.all() {
        let Some(kind) = tables.kinds.get(&shipped.kind) else {
            continue;
        };
        if !pass.has_budget() {
            pass.report.more = true;
            return;
        }
        if let Err(refusal) = one(gate, pass, kind, (pin, shipped)) {
            pass.refuse(refusal);
        }
    }
    // A commit of this step is looked at again by the next tick, which finds nothing.
    if gate.seq() == seq {
        gate.texts_looked_through = seq;
    }
}

fn one(
    gate: &mut Gate,
    pass: &mut Pass<'_>,
    kind: &KindDecl,
    (pin, shipped): (&Pin, &ShippedFile),
) -> Result<(), Refusal> {
    let kept = branches(&gate.store.snapshot(), kind, &shipped.file.path)?;
    let Some(kept) = kept else { return Ok(()) };
    let cx = WriteContext {
        writer: Writer {
            id: gate.machine,
            class: WriterClass::Machine,
        },
        at: pass.times.recording,
    };
    // One machine makes what no commit made, so a change is not staged twice in two places.
    if crate::open::arms_as_home(gate) {
        let linked = gate.tables.texts.linked.clone();
        let made = staged_change(
            &gate.store.snapshot(),
            kind,
            &cx,
            (pin, shipped),
            &linked,
            gate.machine,
        );
        match made {
            Ok(Some((staged, batch))) => {
                commit(gate, pass, &staged, batch)?;
                // Its ask is the next tick's: the rows it is about are read as they stand.
                return Ok(());
            }
            Ok(None) => {}
            // Not on this machine yet: a build that holds them stages it, and until then the pin and the branch say so.
            Err(r) if r.word == core_pack::words::FILE_BYTES_MISSING => {}
            Err(r) => return Err(r),
        }
    }
    let here = gate.machine;
    for staged in kept
        .kept
        .staged
        .iter()
        .filter(|staged| staged.machine == here)
    {
        let view = gate.store.snapshot();
        let rests = line_rests_on(&view, kind, staged.target)?;
        if !is_current(staged, &rests, &shipped.file) {
            if no_longer_asked(gate, staged.brings.line, pass.times)? {
                pass.drained(1);
            }
            continue;
        }
        if staged.asked || !pass.take() {
            continue;
        }
        let settles = |body: &std::sync::Arc<dyn core_pack_api::CompiledBody + Send + Sync>| {
            let keeps = kind.writer_admission.contains(&body.pin().name);
            keeps
                .then(|| body.settles_update(staged.brings.line, &staged.at))
                .flatten()
        };
        let Some(call) = gate.bodies.iter().find_map(settles) else {
            continue;
        };
        if !ask_an_owner(gate, staged.brings.line, call, pass.times)? {
            continue;
        }
        let put = mark_asked(&gate.store.snapshot(), kind, &cx, &kept, staged)?;
        commit(gate, pass, staged, put)?;
        // The other changes beside this branch are read again, as this commit left them.
        return Ok(());
    }
    Ok(())
}

fn commit(
    gate: &mut Gate,
    pass: &mut Pass<'_>,
    staged: &Staged,
    batch: Batch,
) -> Result<(), Refusal> {
    let work = CoreCommit::new(gate, WORK_TEXT_UPDATE, staged.cell().as_bytes()).batch(batch);
    let done = land(gate, work, pass.times)?;
    pass.landed(done);
    Ok(())
}
