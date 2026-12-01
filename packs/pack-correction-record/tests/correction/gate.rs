//! The sentences of the gate (brief, section 6) that hold in a real vault today. A capture proves the outcome from
//! the settlement's row and takes nothing on the caller's word; the one settlement the core has, a settled ask of
//! Check-in, cannot be read from a pack's seat (need CORR-SETTLED-ASK), so no record can be written through a door
//! yet: every sentence that needs a record is NOT PASSED and has no test here (the pack's NOTES.md, the gate's table).

use crate::{capture, done_as, fork, home, record_rows, vault};
use pack_correction_record::forms::{CaptureArgs, ListArgs, RecordSeen, Streak, StreakArgs, Tally, TallyArgs};
use pack_correction_record::{declaration, verbs};
use proofs_host::refused;
use serde::Serialize;

const PROPOSED: &str = "the heron stood in the shallows at dawn";
const FINAL: &str = "the grey heron stood still in the shallows at dawn";

/// Sentence 1, the part this pack owns: a capture that hands in a size is refused. (The size from RECORDED EDITS
/// waits for `document-editing`: NOT PASSED.)
#[test]
fn a_call_of_correction_capture_that_hands_in_a_size_is_refused() {
    #[derive(Serialize)]
    struct WithASize {
        capture: CaptureArgs,
        size_per_mille: u32,
    }
    let mut vault = vault();
    let (settlement, proposed, last) = (fork(&mut vault, "settled"), fork(&mut vault, PROPOSED), fork(&mut vault, FINAL));
    let args = capture(&settlement, &proposed, Some(&last));
    let refusal = refused(vault.owner_answer(verbs::CAPTURE, &WithASize { capture: args, size_per_mille: 3 }, home()));
    assert_eq!(refusal.word.as_str(), "correction.input_unreadable");
    assert!(record_rows(&mut vault).is_empty(), "a refused capture writes no record");
}

/// The second rule of the core's five (what arrives is data, not proof): the Owner, who is shown the row, names a
/// row that is no settlement, then a key where no row stands. Both are refused with the one word a missing row
/// gets, and no record is written: no caller's word settles a piece of work, so no streak can be made by captures.
#[test]
fn a_capture_of_a_row_that_is_no_settlement_or_of_no_row_is_refused_with_one_word_and_writes_no_record() {
    let mut vault = vault();
    let (not_a_settlement, proposed) = (fork(&mut vault, "settled"), fork(&mut vault, PROPOSED));
    let mut missing = not_a_settlement.clone();
    missing.key.push(7);
    for settlement in [&not_a_settlement, &missing] {
        for _ in 0..2 {
            let refusal = refused(vault.owner_answer(verbs::CAPTURE, &capture(settlement, &proposed, None), home()));
            assert_eq!(refusal.word.as_str(), "correction.no_such_settlement");
        }
    }
    assert!(record_rows(&mut vault).is_empty(), "no record of a settlement nobody proved");
    let streak: Streak = vault.owner(verbs::STREAK, &StreakArgs { agent: crate::agent(), act_class: "checkin.class.reversible_work".into() }, home());
    assert_eq!((streak.untouched_in_a_row, streak.corrections), (0, 0), "captures on a caller's word make no streak");
}

/// Sentence 6, its second half, and sentence 9, on a vault with no record: the tally answers three counts and no
/// mean (absent, not 0), a member holds the reads, and the streak writes nothing and opens no ask. The pack declares
/// no outside request (sentence 8, its last clause).
#[test]
fn with_no_record_the_tally_answers_three_counts_and_no_mean_and_the_streak_writes_nothing_and_opens_no_ask() {
    assert!(declaration().requests.shapes.is_empty() && declaration().ports_offered.is_empty());
    let mut vault = vault();
    let member = vault.let_in("a member", Some(home()));
    let asks = vault.open_asks().len();
    let tally: Tally = done_as(vault.call_as(&member.key, verbs::TALLY, &TallyArgs { task_type: "summary".into(), ..TallyArgs::default() }, home()));
    assert_eq!((tally.untouched, tally.changed, tally.rejected, tally.mean_size_per_mille, tally.left_out_of_mean), (0, 0, 0, None, 0));
    let listed: Vec<RecordSeen> = done_as(vault.call_as(&member.key, verbs::LIST, &ListArgs::default(), home()));
    assert!(listed.is_empty());
    let streak: Streak = done_as(vault.call_as(&member.key, verbs::STREAK, &StreakArgs { agent: crate::agent(), act_class: "checkin.class.reversible_work".into() }, home()));
    assert_eq!(streak.untouched_in_a_row, 0);
    assert_eq!(vault.open_asks().len(), asks, "a read opens no ask");
    assert!(record_rows(&mut vault).is_empty(), "a read writes no row of the pack's");
}

/// The one settlement the core has today: an ask of Check-in. The Owner names a real ask's row as the settlement, at
/// the ask's own place. The pack cannot prove from it whether and how the work was settled (need CORR-SETTLED-ASK:
/// today the act's view gives the body no such row, and its stored form is not readable from a pack's seat), so the
/// capture is refused and writes no record: it does not fall back to a caller's word.
#[test]
fn a_capture_that_names_an_ask_of_check_in_is_refused_and_writes_no_record_while_the_pack_cannot_read_its_settlement() {
    let mut vault = vault();
    let proposed = fork(&mut vault, PROPOSED);
    let member = vault.let_in("a member", Some(home()));
    // A member holds no `correction.void`: the call is held and Check-in asks.
    let held = vault.call_as(&member.key, verbs::VOID, &pack_correction_record::forms::VoidArgs { record: crate::agent() }, home());
    let asks: Vec<_> = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str() == "checkin.ask").collect();
    vault.reopen();
    assert_eq!(asks.len(), 1, "one ask of Check-in stands: {held:?}");
    let (ask, row) = &asks[0];
    let refusal = refused(vault.owner_answer(verbs::CAPTURE, &capture(ask, &proposed, None), row.place));
    assert!(["correction.no_such_settlement", "correction.settlement_not_readable"].contains(&refusal.word.as_str()), "refused as not proved: {refusal:?}");
    assert!(record_rows(&mut vault).is_empty(), "no record of an ask the pack cannot read");
}
