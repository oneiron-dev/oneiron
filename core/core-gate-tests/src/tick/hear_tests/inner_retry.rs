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

/// The entry, told of "toll", pays by an inner act, which is held for its ask, and is refused while the ask is open.
/// Tried again with the SAME stretch, its inner call finds the held act the first try made: no second ask. Tried
/// again after "pebble" came, the same firing is handed a grown stretch: its inner call is another request, so it
/// runs anew and asks once, where before it was refused for an id used for another request on every try.
#[test]
fn g2_a_retried_firing_finds_its_inner_act_for_the_same_stretch_and_runs_it_anew_for_a_grown_one() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    note(&mut gate, &WRITE, "toll", 2_000);
    let report = gate.tick(at(2_100), TickBudget::default());
    assert_eq!(refused(&report), ["ear.not_now"], "the inner act was held, then the entry refused");
    let first = asks(&gate);
    assert_eq!(first.len(), 1, "{first:?}");
    let back_off = core_decls::schedule::RETRY_FIRST_MS;
    let second = 2_100 + back_off + 1_000;
    let report = gate.tick(at(second), TickBudget::default());
    assert_eq!(refused(&report), ["ear.not_now"], "tried again with the same stretch, refused again");
    assert_eq!(asks(&gate), first, "the same stretch found its held inner act: no second ask");
    note(&mut gate, &WRITE, "pebble", second + 100);
    let third = second + 4 * back_off;
    let report = gate.tick(at(third), TickBudget::default());
    assert_eq!(refused(&report), ["ear.not_now"], "the grown stretch's inner call is another act: held for its own ask");
    let grown = asks(&gate);
    assert_eq!(grown.len(), 2, "the grown stretch asked anew: {grown:?}");
    assert!(grown.contains(&first[0]));
    let fourth = third + 8 * back_off;
    let report = gate.tick(at(fourth), TickBudget::default());
    assert_eq!(refused(&report), ["ear.not_now"]);
    assert_eq!(asks(&gate), grown, "the grown stretch asked once");
    // All four tries were one act: the receipts of the entry's refusals name one call.
    let refusals: Vec<_> = crate::commit::every_receipt(&gate.store.snapshot()).into_iter().filter(|receipt| receipt.verb == HEARD && receipt.end == crate::types::ReceiptEnd::Refused).map(|receipt| receipt.call).collect();
    assert_eq!(refusals.len(), 4, "{refusals:?}");
    assert!(refusals.iter().all(|call| *call == refusals[0]), "one firing, tried four times: {refusals:?}");
}
