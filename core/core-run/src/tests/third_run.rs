//! The third run of the core wave: the index that the late settlement of a hold reads, a park and
//! the end of the feed's page, and a row that has no stored form.

use super::*;

/// A paid try that runs with its hold, held by a worker of boot 1.
pub(super) fn paid_running(a: &mut Bench, name: &str, held: &HoldSummary) -> TryId {
    let mut paid = new_work(name, effect());
    paid.paid = true;
    let started = enqueue_and_start(&a.view(), &a.here(0), paid, worker(ma(), "boot 1"), LEASE, true, Some(held));
    let (t, batch) = started.expect("the start is allowed");
    a.apply(Ok(batch), 0);
    t
}
