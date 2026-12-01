//! The hold's row is a stored form (core-rows `form`): written by name and read by the one strict reader, so a field
//! added to it later, with a default, leaves the rows written before it readable.

use super::*;
use core_rows::store::View;
use serde::{Deserialize, Serialize};

/// The hold's row as it was before `take` was added to it: every other field, by the same names.
#[derive(Serialize, Deserialize)]
struct HoldRowBeforeTake {
    hold: HoldId,
    line: LineId,
    generation: u64,
    amount: u64,
    held_for: HeldFor,
    payer: Id,
    stage: HoldStage,
    charged: u64,
    reported: Option<u64>,
    given_back: Option<NotHappened>,
}

/// A hold's row reads through the strict reader of the stored form. Its first take writes no `take`: its bytes are
/// those of a row written before the field was there, and such a row reads as the first take. A later take writes
/// its number and reads back whole.
#[test]
fn a_holds_row_is_a_stored_form_and_a_row_written_before_a_field_was_added_reads_with_the_fields_default() {
    let mut w = World::new();
    let a = w.a;
    let line = w.open(credit(), Some(a));
    let act = HeldFor::Act(w.act());
    let first = w.hold(a, &line, 30, act).expect("held");
    let stored = w.view().get(&hold_key(&first.hold)).expect("the hold's row");
    let row: HoldRow = stored.read_in_form().expect("the hold's row reads through the one strict reader");
    assert_eq!((row.hold, row.line, row.amount, row.stage, row.take), (first.hold, line, 30, HoldStage::Held, 0));
    let before = HoldRowBeforeTake {
        hold: row.hold,
        line: row.line,
        generation: row.generation,
        amount: row.amount,
        held_for: row.held_for,
        payer: row.payer,
        stage: row.stage,
        charged: row.charged,
        reported: row.reported,
        given_back: row.given_back,
    };
    let older = core_rows::form::encode(&before).expect("the older row has a stored form");
    assert_eq!(stored.body, older, "the first take writes the bytes of a row that has no `take`");
    assert_eq!(core_rows::form::decode::<HoldRow>(&older).expect("the older row reads"), row, "and such a row is the first take");
    assert_eq!(read_hold_row(&w.view(), &first.hold), Some(row), "Line's own reader reads the same row");

    let back = w.with(a, |view, here| give_back(view, here, &first.hold, NotHappened::RefusedBeforeSent)).expect("given back");
    w.apply(back, a).expect("the give-back lands");
    w.hold(a, &line, 30, act).expect("held again");
    let stored = w.view().get(&hold_key(&first.hold)).expect("the hold's row");
    let second: HoldRow = stored.read_in_form().expect("the second take reads through the strict reader");
    assert_eq!((second.take, second.stage, second.given_back), (1, HoldStage::Held, None), "a later take writes its number");

    // Every choice a hold's row can carry has a stored form: a try's hold, given back as a loss its machine signed.
    let of_a_try = HeldFor::Try { work: id("work"), try_id: id("try 1") };
    let held = w.hold(a, &line, 5, of_a_try).expect("held for a try");
    let lost = NotHappened::SignedLoss { machine: w.b };
    let back = w.with(a, |view, here| give_back(view, here, &held.hold, lost)).expect("given back");
    w.apply(back, a).expect("the give-back lands");
    let row = read_hold_row(&w.view(), &held.hold).expect("the try's hold reads");
    assert_eq!((row.held_for, row.stage, row.given_back), (of_a_try, HoldStage::GivenBack, Some(lost)));
}
