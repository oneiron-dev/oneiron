//! A hold that was given back is taken again by the same act (CHOICE C75, LN-6; the table's row "given back, hold,
//! held"): under the same id, counted once, within the cap as it stands, at the quote and on the line in force then.

use super::*;
use core_rows::store::View;

fn counts(w: &World) -> Vec<CountRow> {
    w.view().scan(&TABLE_COUNT, b"").into_iter().filter_map(|(_, row)| row.read()).collect()
}

// Repeating the first take's give-back must not free the second take's hold.
#[test]
fn a_give_back_repeated_for_an_earlier_take_never_gives_back_a_later_take() {
    let mut w = World::new();
    let a = w.a;
    let line = w.open(credit(), Some(a));
    let act = HeldFor::Act(w.act());
    let first = w.hold(a, &line, 30, act).expect("held");
    let give = |w: &World, take| {
        w.with(a, |view, here| give_back_take(view, here, &first.hold, take, NotHappened::RefusedBeforeSent))
    };
    w.apply(give(&w, 0).expect("the first take is given back"), a).expect("the give-back lands");
    w.hold(a, &line, 30, act).expect("held again");
    assert!(give(&w, 0).expect("the repeat for the first take").is_empty(), "the repeat writes nothing");
    assert_eq!(w.count(&line), LineCount { held: 30, spent: 0 }, "the later take stays held");
    w.apply(give(&w, 1).expect("the second take is given back by its number"), a).expect("the give-back lands");
    assert_eq!(w.count(&line), LineCount { held: 0, spent: 0 });
}

/// A hold's row carries the place of the line it is held on, and its key names the hold alone, no place. So a
/// given-back hold taken again on a line of another place is the same one row, now at that place: the row moves.
/// Nothing of it stays at the first place, and each line counts what is held on it.
#[test]
fn a_given_back_hold_taken_again_on_a_line_of_another_place_moves_its_one_row_to_that_place() {
    use core_rows::scope::Axis;
    let mut w = World::new();
    let a = w.a;
    let at = |project: &str| Place { project: Axis::One(id(project)), ..Place::whole_world(id("world")) };
    let open_at = |w: &mut World, place: Place| {
        let act = w.act();
        let spec = LineSpec { payer: id("payer"), unit: credit(), place, issuer: Some(a) };
        let (line, batch) = w.with(a, |view, here| open_line(view, here, &spec, act)).expect("the line opens");
        w.apply(batch, a).expect("the line lands");
        line
    };
    let (line, other) = (open_at(&mut w, at("here")), open_at(&mut w, at("elsewhere")));
    let act = HeldFor::Act(w.act());
    let holds = |w: &World| w.view().scan(&TABLE_HOLD, b"").into_iter().map(|(key, row)| (key, row.place)).collect::<Vec<_>>();

    let first = w.hold(a, &line, 30, act).expect("held");
    assert_eq!(holds(&w), [(hold_key(&first.hold).key, at("here"))], "the hold's row sits at its line's place");
    let back = w.with(a, |view, here| give_back(view, here, &first.hold, NotHappened::RefusedBeforeSent)).expect("given back");
    w.apply(back, a).expect("the give-back lands");
    assert_eq!(holds(&w), [(hold_key(&first.hold).key, at("here"))], "given back, it stays where it was held");

    let again = w.hold(a, &other, 31, act).expect("held again, on the line of the other place");
    assert_eq!((again.hold, again.line, again.state), (first.hold, other, HoldState::Held));
    assert_eq!(holds(&w), [(hold_key(&first.hold).key, at("elsewhere"))], "one row under the hold's key, moved to the place of the line it is held on now");
    assert_eq!((w.count(&line), w.count(&other)), (LineCount { held: 0, spent: 0 }, LineCount { held: 31, spent: 0 }), "each line counts what is held on it");
}

// Guards against a retaken hold spending past the cap other holds refilled.
#[test]
fn a_hold_that_was_given_back_is_taken_again_once_within_the_cap() {
    let mut w = World::new();
    let a = w.a;
    let line = w.open(credit(), Some(a));
    w.set_cap(&line, 50);
    let act = HeldFor::Act(w.act());
    let first = w.hold(a, &line, 30, act).expect("held");
    let back = w.with(a, |view, here| give_back(view, here, &first.hold, NotHappened::RefusedBeforeSent)).expect("given back");
    w.apply(back, a).expect("the give-back lands");
    let filler = w.hold_act(&line, 30).expect("another act fills the cap");
    assert_eq!(word(w.hold(a, &line, 30, act)), words::OVER_CAP, "no room left under the cap");
    let back = w.with(a, |view, here| give_back(view, here, &filler.hold, NotHappened::RefusedBeforeSent)).expect("given back");
    w.apply(back, a).expect("the give-back lands");
    let again = w.hold(a, &line, 30, act).expect("held again within the cap");
    assert_eq!((again.hold, again.state), (first.hold, HoldState::Held), "the same id, held");
    assert_eq!(w.count(&line), LineCount { held: 30, spent: 0 }, "held is counted once");
}
