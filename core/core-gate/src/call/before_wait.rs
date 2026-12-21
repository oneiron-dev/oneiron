//! Read-only core pre-wait opening check: before `Waits::Ask` creates an ask, held act, launch
//! draft, or money hold for a keyed core write whose Owner-access decision is `Closed`, runs the
//! pure `CoreVerbFn` body on a disposable fresh narrowed view inside one `closed_write::Exit` so a
//! bound `gate.opening_required` denial refuses immediately with zero wait artifacts.
//!
//! Only a bound `gate.opening_required` refusal survives (`closed_write::Exit::of` verified via
//! `closed_write::opening_key`). Every `Ok`, unsignalled `Err`, check-only or no-check `Err`,
//! altered-`why` `Err`, and fabricated `gate.opening_required` is discarded along with all
//! temporary reads, outputs, batches, drafts, and tracker state so the original `Waits::Ask`
//! proceeds untouched.

use super::{Flight, closed_write, hands, owner_access, run_cut, sign};
use crate::Gate;
use crate::judge::{Judged, Waits};
use crate::types::{CoreFacts, ReadState};
use crate::verbs::VerbBody;
use core_base::register::Refusal;
use core_decls::grant::OwnerAccess;
use core_gate_read::opening::REQUEST_OPENING;

/// Runs the read-only pre-wait opening probe for a fresh core write that would wait (`Waits::Ask`)
/// on a keyed `owner_open` verb whose current Owner-access decision is `Closed`.
pub(super) fn check_core(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    active_cut: Option<&run_cut::ActiveCut>,
) -> Result<(), Refusal> {
    if !matches!(judged.wait, Waits::Ask { .. }) {
        return Ok(());
    }
    probe_core(gate, read, f, judged, active_cut)
}

/// Core pre-wait probe shared with `body_would_answer` (where `judged.wait` is not yet assigned
/// even though Check-in already answered `Waits::Ask`): checks eligibility, runs the pure
/// `CoreVerbFn` on a disposable narrowed view with actual public signing eligibility
/// (`sign::acting_key`) and `OwnerAccess::Closed`, and surfaces ONLY a bound `gate.opening_required`
/// refusal.
pub(super) fn probe_core(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    active_cut: Option<&run_cut::ActiveCut>,
) -> Result<(), Refusal> {
    if f.went_on_before() || !judged.verb.is_write() {
        return Ok(());
    }
    let VerbBody::Core(body) = &f.row.body else {
        return Ok(());
    };
    if judged.verb.name == REQUEST_OPENING
        || hands::route_of(&judged.verb.name, read.folded.rooted).is_some()
    {
        return Ok(());
    }
    if !owner_access::opening_would_open(read, &judged.verb.name)
        || owner_access::decide(read, f, judged) != OwnerAccess::Closed
    {
        return Ok(());
    }
    let signer = sign::acting_key(gate, read, &judged.actor);
    let owner_tracker = owner_access::Tracker::new(OwnerAccess::Closed);
    let parent_fields = crate::tables::parent_fields(gate, &read.tables);
    let core = CoreFacts {
        folded: &read.folded,
        tables: &read.tables,
        machine: read.machine,
        copy: read.copy,
        times: read.times,
        signer,
        large_bytes_of: &|key| read.snapshot.blobs_of_row(key),
        children_in_vault: &|key, field| core_memory::children_of(&read.snapshot, key, field),
        called_by: f.from_outer.by_pack.as_ref(),
        parent_fields: &parent_fields,
        owner_access_of: &owner_tracker,
    };
    let view = run_cut::apply_sight(judged.view(read), active_cut);
    let exit = closed_write::Exit::open(read, &judged.verb);
    let res = body(&judged.context(), &view, &f.input, &core);
    let bound = exit.of(res.map(|_| ()));
    drop(view);
    match bound {
        Err(refusal) if closed_write::opening_key(&refusal, &judged.verb.name).is_some() => {
            Err(refusal)
        }
        Ok(()) | Err(_) => Ok(()),
    }
}
