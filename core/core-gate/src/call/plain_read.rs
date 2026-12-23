//! A plain read leaves nothing in the vault (DESIGN.md part 5; row plain-reads-leave-no-signed-receipt): no receipt,
//! no signature, no commit; its caller is handed its receipt. Judged here, at the Gate, and checked again by the door
//! on the commit's final ops (`commit::commit_plain_read_at`). A read that puts a row leaves its receipt beside it: a
//! hook's note alone lets its commit wait for the disk (row read-receipts-reach-disk-as-one-group); a logged read, a
//! Grant's last use and a hook's work are on the disk before the answer, as every other commit is.

use super::{Flight, Judged, hands};
use crate::Gate;
use crate::commit;
use crate::types::{CommitDone, CommitPlan, Origin, ReceiptEnd, Times};
use core_base::register::Refusal;

/// A plain read: its verb reads and it ends applied, nothing leaving the Store (no outside effect, no forward); it is
/// no nested act and did not go on from a hold or a wait; it hands nothing on after its commit; and its plan brings
/// no arrival, no clear and no large bytes.
pub(super) fn is_plain_read(
    f: &Flight,
    judged: &Judged,
    plan: &CommitPlan,
    after: &hands::After,
    uses_parts: bool,
) -> bool {
    let reads = matches!(judged.verb.access, core_pack_api::Access::Read)
        && plan.end == ReceiptEnd::Applied;
    // Viewer reads (`read_as_viewer`) are held to the pure read contract in every nested act
    // (no writes, effects, losses, spends, holds, or leaving the vault), so they leave no signed
    // receipt or journal sync of their own unless a hook adds a row beside the receipt.
    let alone = (!matches!(f.origin, Origin::Nested { .. })
        || super::nested::view_read::in_view_read())
        && !f.went_on_before()
        && judged.audience.route.is_none();
    let stays = matches!(after, hands::After::Nothing)
        && plan.arrived.is_empty()
        && plan.clear.is_empty()
        && !uses_parts;
    reads && alone && stays
}

/// The commit of an act its body ran for: a read that did not go on from a hold has no key of a call, and a plain
/// read (`plain`, [`is_plain_read`]) leaves nothing, unless a row stands beside its receipt.
#[allow(clippy::too_many_arguments)]
pub(super) fn commit_act(
    gate: &mut Gate,
    plan: CommitPlan,
    times: Times,
    f: &Flight,
    judged: &Judged,
    said: commit::Said,
    plain: bool,
    measure: commit::run_measure::CallContext,
) -> Result<CommitDone, Refusal> {
    if plain {
        return commit::commit_plain_read_measured_at(gate, plan, times, said, measure);
    }
    let read_only = matches!(judged.verb.access, core_pack_api::Access::Read);
    commit::commit_measured_at(
        gate,
        plan,
        times,
        (!read_only || f.went_on_before()).then_some(f.request),
        said,
        measure,
    )
}
