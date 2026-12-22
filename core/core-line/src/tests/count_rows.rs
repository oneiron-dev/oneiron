//! Where Line's rows of usage sit, and what its totals say when a row cannot be read (brief 14's LN15 and LN20).

use super::*;
use core_rows::store::{Draft};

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
