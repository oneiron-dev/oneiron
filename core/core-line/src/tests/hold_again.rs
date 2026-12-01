//! A hold that was given back is taken again by the same act (CHOICE C75, LN-6; the table's row "given back, hold,
//! held"): under the same id, counted once, within the cap as it stands, and only as the hold it was.

use super::*;
use core_rows::store::View;

fn counts(w: &World) -> Vec<CountRow> {
    w.view().scan(&TABLE_COUNT, b"").into_iter().filter_map(|(_, row)| row.read()).collect()
}

/// Hold, give back, hold again: held is counted once and the hold's id is out once; while the cap is full the
/// second take is refused with the cap's word; on another line or for another amount it is refused as LN-6 says
/// (the act has its hold, and it is another).
#[test]
fn a_hold_that_was_given_back_is_taken_again_once_within_the_cap_and_only_as_the_hold_it_was() {
    let mut w = World::new();
    let a = w.a;
    let line = w.open(credit(), Some(a));
    let other = w.open(credit(), Some(a));
    w.set_cap(&line, 50);
    let act = HeldFor::Act(w.act());
    let first = w.hold(a, &line, 30, act).expect("held");
    let back = w.with(a, |view, here| give_back(view, here, &first.hold, NotHappened::RefusedBeforeSent)).expect("given back");
    w.apply(back, a).expect("the give-back lands");
    assert_eq!(w.count(&line), LineCount { held: 0, spent: 0 });

    assert_eq!(word(w.hold(a, &line, 31, act)), words::ACT_HAS_A_HOLD, "another amount");
    assert_eq!(word(w.hold(a, &other, 30, act)), words::ACT_HAS_A_HOLD, "another line");

    let filler = w.hold_act(&line, 30).expect("another act fills the cap");
    assert_eq!(word(w.hold(a, &line, 30, act)), words::OVER_CAP, "no room left under the cap");
    let back = w.with(a, |view, here| give_back(view, here, &filler.hold, NotHappened::RefusedBeforeSent)).expect("given back");
    w.apply(back, a).expect("the give-back lands");

    let again = w.hold(a, &line, 30, act).expect("held again");
    assert_eq!((again.hold, again.state), (first.hold, HoldState::Held), "the same id, held");
    assert_eq!(w.count(&line), LineCount { held: 30, spent: 0 }, "held is counted once");
    let out: Vec<HoldId> = counts(&w).into_iter().flat_map(|c| c.out).collect();
    assert_eq!(out, [first.hold], "the hold's id is out once");
    assert_eq!(w.hold(a, &line, 30, act).expect("a replay").hold, first.hold, "a third hold of the held hold writes nothing");
    assert_eq!(w.count(&line), LineCount { held: 30, spent: 0 });
}

/// A give-back names the take it gives back: repeated for the first take after the act took its hold again, it
/// writes nothing and the second take stays held; the second take is given back by its own number.
#[test]
fn a_give_back_repeated_for_an_earlier_take_never_gives_back_a_later_take() {
    let mut w = World::new();
    let a = w.a;
    let line = w.open(credit(), Some(a));
    let act = HeldFor::Act(w.act());
    let first = w.hold(a, &line, 30, act).expect("held");
    let give = |w: &World, take| w.with(a, |view, here| give_back_take(view, here, &first.hold, take, NotHappened::RefusedBeforeSent));
    assert_eq!(read_hold_row(&w.view(), &first.hold).expect("the hold").take, 0);
    let back = give(&w, 0).expect("the first take is given back");
    w.apply(back, a).expect("the give-back lands");
    w.hold(a, &line, 30, act).expect("held again");
    let row = read_hold_row(&w.view(), &first.hold).expect("the hold");
    assert_eq!((row.take, row.stage, row.given_back), (1, HoldStage::Held, None), "the second take");

    assert!(give(&w, 0).expect("the repeat for the first take").is_empty(), "the first take's give-back, repeated, writes nothing");
    assert_eq!(word(give(&w, 2)), words::NOT_HELD, "a take that never was");
    let back = give(&w, 1).expect("the second take is given back by its number");
    w.apply(back, a).expect("the give-back lands");
    assert_eq!(w.count(&line), LineCount { held: 0, spent: 0 });
    assert!(give(&w, 1).expect("the same give-back again").is_empty());
}
