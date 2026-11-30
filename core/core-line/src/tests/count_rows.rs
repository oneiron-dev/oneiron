//! Where Line's rows of usage sit, and what its totals say when a row cannot be read (brief 14's LN15 and LN20).

use super::*;
use core_rows::store::{Draft, View};

/// LN20: the total of a line is never guessed. A count row that cannot be read makes the read of the line's count refuse
/// with `line.row_unreadable` (not a sum without it), and a hold on a line with a cap, which needs that sum, is refused.
#[test]
fn a_count_row_that_cannot_be_read_makes_the_total_refuse_never_a_guess() {
    let mut w = World::new();
    let line = w.open(usd(), None);
    w.set_cap(&line, 1_000);
    w.hold_act(&line, 10).expect("held");
    let place = read_line(&w.view(), &line).expect("the line").place;
    let a = w.a;
    let garbage = Draft::new(count_key(&line, 2), KIND_COUNT, place, b"not a count".to_vec());
    w.apply(Batch::new().put(garbage), a).expect("lands");
    assert_eq!(word(read_line_count(&w.view(), &line)), words::ROW_UNREADABLE);
    assert_eq!(word(w.hold_act(&line, 1)), words::ROW_UNREADABLE, "nothing is held against a total that cannot be read");
}

/// LN15: the rows of a line's usage, its count and its holds, sit at the line's own place, whoever the payer is and
/// wherever the payer belongs: the payer is an id carried in the row, never the place it is written to.
#[test]
fn the_rows_of_a_lines_usage_sit_at_the_lines_place_whoever_pays() {
    let mut w = World::new();
    let own = Place::whole_world(id("the line's own world"));
    let spec = LineSpec { payer: id("a payer that belongs elsewhere"), unit: usd(), place: own, issuer: None };
    let act = w.act();
    let machines = w.machines.clone();
    let a = w.a;
    let (line, batch) = open_line(&w.view(), &ThisMachine { machine: a, machines: &machines }, &spec, act).expect("opens");
    w.apply(batch, a).expect("lands");
    let held = w.hold_act(&line, 25).expect("held");
    let settled = w.with(a, |view, here| settle(view, here, &held.hold, Some(20))).expect("settles");
    w.apply(settled, a).expect("lands");
    let view = w.view();
    assert_eq!(view.get(&hold_key(&held.hold)).expect("the hold").place, own);
    assert_eq!(view.get(&count_key(&line, 1)).expect("the count").place, own);
    assert_eq!(read_hold_row(&view, &held.hold).expect("the hold").payer, spec.payer, "the payer is a value in the row");
}
