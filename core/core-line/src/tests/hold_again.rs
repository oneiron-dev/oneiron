use super::*;
use core_rows::store::View;

#[test]
fn a_give_back_repeated_for_an_earlier_take_never_gives_back_a_later_take() {
    let mut w = World::new();
    let a = w.a;
    let line = w.open(credit(), Some(a));
    let act = HeldFor::Act(w.act());
    let first = w.hold(a, &line, 30, act).unwrap();
    let give = |w: &World, take| {
        w.with(a, |view, here| give_back_take(view, here, &first.hold, take, NotHappened::RefusedBeforeSent))
    };
    w.apply(give(&w, 0).expect("the first take is given back"), a).unwrap();
    w.hold(a, &line, 30, act).unwrap();
    assert!(give(&w, 0).expect("the repeat for the first take").is_empty(), "the repeat writes nothing");
    assert_eq!(w.count(&line), LineCount { held: 30, spent: 0 }, "the later take stays held");
    w.apply(give(&w, 1).expect("the second take is given back by its number"), a).unwrap();
    assert_eq!(w.count(&line), LineCount { held: 0, spent: 0 });
}

#[test]
fn a_given_back_hold_taken_again_on_a_line_of_another_place_moves_its_one_row_to_that_place() {
    let mut w = World::new();
    let a = w.a;
    let line = w.open_at(id("payer"), credit(), project("here"), Some(a));
    let other = w.open_at(id("payer"), credit(), project("elsewhere"), Some(a));
    let act = HeldFor::Act(w.act());
    let holds = |w: &World| w.view().scan(&TABLE_HOLD, b"").into_iter().map(|(key, row)| (key, row.place)).collect::<Vec<_>>();

    let first = w.hold(a, &line, 30, act).unwrap();
    assert_eq!(holds(&w), [(hold_key(&first.hold).key, project("here"))], "the hold's row sits at its line's place");
    w.release(&first.hold);
    assert_eq!(holds(&w), [(hold_key(&first.hold).key, project("here"))], "given back, it stays where it was held");

    let again = w.hold(a, &other, 31, act).expect("held again, on the line of the other place");
    assert_eq!((again.hold, again.line, again.state), (first.hold, other, HoldState::Held));
    assert_eq!(holds(&w), [(hold_key(&first.hold).key, project("elsewhere"))], "one row under the hold's key, moved to the place of the line it is held on now");
    assert_eq!((w.count(&line), w.count(&other)), (LineCount { held: 0, spent: 0 }, LineCount { held: 31, spent: 0 }), "each line counts what is held on it");
}

#[test]
fn a_hold_that_was_given_back_is_taken_again_once_within_the_cap() {
    let mut w = World::new();
    let a = w.a;
    let line = w.open(credit(), Some(a));
    w.set_cap(&line, 50);
    let act = HeldFor::Act(w.act());
    let first = w.hold(a, &line, 30, act).unwrap();
    w.release(&first.hold);
    let filler = w.hold_act(&line, 30).expect("another act fills the cap");
    assert_eq!(word(w.hold(a, &line, 30, act)), words::OVER_CAP, "no room left under the cap");
    w.release(&filler.hold);
    let again = w.hold(a, &line, 30, act).expect("held again within the cap");
    assert_eq!((again.hold, again.state), (first.hold, HoldState::Held), "the same id, held");
    assert_eq!(w.count(&line), LineCount { held: 30, spent: 0 }, "held is counted once");
}
