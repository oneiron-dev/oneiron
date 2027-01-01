use super::*;
use core_rows::store::View;
use serde::Serialize;

#[derive(Serialize)]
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

#[test]
fn a_holds_row_is_a_stored_form_and_a_row_written_before_a_field_was_added_reads_with_the_fields_default() {
    let mut w = World::new();
    let a = w.a;
    let line = w.open(credit(), Some(a));
    let act = HeldFor::Act(w.act());
    let first = w.hold(a, &line, 30, act).unwrap();
    let stored = w.view().get(&hold_key(&first.hold)).expect("the hold's row");
    let before = HoldRowBeforeTake {
        hold: first.hold,
        line,
        generation: 1,
        amount: 30,
        held_for: act,
        payer: id("payer"),
        stage: HoldStage::Held,
        charged: 0,
        reported: None,
        given_back: None,
    };
    let older = core_rows::form::encode(&before).expect("the older row has a stored form");
    assert_eq!(stored.body, older, "the first take writes the bytes of a row that has no `take`");
    let row: HoldRow = stored.read_in_form().unwrap();
    assert_eq!((row.hold, row.line, row.amount, row.stage, row.take), (first.hold, line, 30, HoldStage::Held, 0));
    assert_eq!(read_hold_row(&w.view(), &first.hold), Some(row));

    w.release(&first.hold);
    w.hold(a, &line, 30, act).unwrap();
    let stored = w.view().get(&hold_key(&first.hold)).expect("the hold's row");
    let second: HoldRow = stored.read_in_form().expect("the second take reads through the strict reader");
    assert_eq!((second.take, second.stage, second.given_back), (1, HoldStage::Held, None), "a later take writes its number");

    let of_a_try = HeldFor::Try { work: id("work"), try_id: id("try 1") };
    let held = w.hold(a, &line, 5, of_a_try).expect("held for a try");
    let lost = NotHappened::SignedLoss { machine: w.b };
    w.commit(a, |view, here| give_back(view, here, &held.hold, lost)).unwrap();
    let row = read_hold_row(&w.view(), &held.hold).expect("the try's hold reads");
    assert_eq!((row.held_for, row.stage, row.given_back), (of_a_try, HoldStage::GivenBack, Some(lost)));
}
