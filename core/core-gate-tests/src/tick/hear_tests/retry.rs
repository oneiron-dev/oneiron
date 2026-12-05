//! A firing tried again after a refusal is the same act (the second readings of the switch's join 4, LOW
//! tick/hear.rs:62-66): its call is named by the cursor and the stretch's first change, not by the whole stretch, so
//! a stretch that grew while the job waited out its back-off is not a new act.

use super::*;

/// The entry refuses "stone" twice; between the two tries "pebble" is written, so the second try is handed a longer
/// stretch. Both refusals are of ONE call: the receipts of the entry's refusals name the same call id.
#[test]
fn g2_a_firing_tried_again_after_a_refusal_is_the_same_act_though_its_stretch_grew() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir);
    note(&mut gate, &WRITE, "stone", 2_000);
    let report = gate.tick(at(2_100), TickBudget::default());
    assert_eq!(report.refused.iter().map(|r| r.word.as_str()).collect::<Vec<_>>(), ["ear.not_now"]);
    note(&mut gate, &WRITE, "pebble", 2_200);
    let second = 2_100 + core_decls::schedule::RETRY_FIRST_MS + 1_000;
    let report = gate.tick(at(second), TickBudget::default());
    assert_eq!(report.refused.iter().map(|r| r.word.as_str()).collect::<Vec<_>>(), ["ear.not_now"], "tried again with the longer stretch, refused again");
    let refusals: Vec<_> = crate::commit::every_receipt(&gate.store.snapshot()).into_iter().filter(|receipt| receipt.verb == HEARD && receipt.end == crate::types::ReceiptEnd::Refused).collect();
    assert_eq!(refusals.len(), 2, "one receipt for each refused try: {refusals:?}");
    assert_eq!(refusals[0].call, refusals[1].call, "the two tries are one act");
    // Once the moss stands, the stretch lands as that act, and the next stretch is another act.
    note(&mut gate, &WRITE, "moss", second + 100);
    let third = second + 4 * core_decls::schedule::RETRY_FIRST_MS;
    quiet_tick(&mut gate, third);
    note(&mut gate, &WRITE, "after", third + 100);
    quiet_tick(&mut gate, third + 200);
    quiet_tick(&mut gate, third + 300);
    assert_eq!(log(&gate), [vec![told("Written", "stone", "readable"), told("Written", "pebble", "readable"), told("Written", "moss", "readable")], vec![told("Written", "after", "readable")]]);
    // The entry's applied acts: the receipts that name a line the entry wrote to its log.
    let wrote_the_log = |receipt: &crate::types::Receipt| receipt.end == crate::types::ReceiptEnd::Applied && receipt.changed.iter().any(|key| key.table == LOG);
    let applied: Vec<_> = crate::commit::every_receipt(&gate.store.snapshot()).into_iter().filter(wrote_the_log).map(|receipt| receipt.call).collect();
    // `every_receipt` lists receipts by their ids, not in the order they landed.
    assert_eq!(applied.len(), 2, "{applied:?}");
    assert!(applied.contains(&refusals[0].call), "the stretch that landed is the act that was refused");
    assert_ne!(applied[0], applied[1], "the next stretch is another act");
}
