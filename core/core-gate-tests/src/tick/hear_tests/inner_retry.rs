//! The inner acts of a hearing firing tried again (the second reading of the switch's join 5, HIGH tick/hear.rs:63-68
//! with call/nested.rs:234-249): the firing keeps its id while its stretch grows, so its inner calls are named by
//! the firing's request as well. A try with the same stretch finds the inner act an earlier try made; a try with a
//! grown stretch runs its inner call anew, once.

use super::*;

/// The inner acts the entry started: each held for its ask, one receipt each.
fn asks(gate: &Gate) -> Vec<crate::types::CallId> {
    let held = |receipt: &crate::types::Receipt| receipt.verb == PAY && receipt.end == crate::types::ReceiptEnd::Held;
    crate::commit::every_receipt(&gate.store.snapshot()).into_iter().filter(held).map(|receipt| receipt.call).collect()
}

/// The words of the refusals of a tick.
fn refused(report: &crate::tick::TickReport) -> Vec<&str> {
    report.refused.iter().map(|r| r.word.as_str()).collect()
}
