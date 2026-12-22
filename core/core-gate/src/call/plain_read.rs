//! A plain read's commit may wait for the disk (row read-receipts-reach-disk-as-one-group): its receipt is in the
//! vault state at once and reaches the journal in one frame with the next record that must be durable. Judged here,
//! at the Gate, and checked again by the door on the commit's final ops (`commit::commit_plain_read_at`). A logged
//! read, a Grant's last use and a hook's rows put more than the receipt: they wait for the disk as every other commit
//! does.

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
    let alone = !matches!(f.origin, Origin::Nested { .. })
        && !f.went_on_before()
        && judged.audience.route.is_none();
    let stays = matches!(after, hands::After::Nothing)
        && plan.arrived.is_empty()
        && plan.clear.is_empty()
        && !uses_parts;
    reads && alone && stays
}

/// The commit of an act its body ran for: a read that did not go on from a hold has no key of a call, and a plain
/// read's (`plain`, [`is_plain_read`]) may wait for the disk.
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
