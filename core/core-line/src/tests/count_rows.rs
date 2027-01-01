use super::*;
use core_rows::store::Draft;

#[test]
fn a_count_row_that_cannot_be_read_makes_the_total_refuse_never_a_guess() {
    let (mut w, line) = World::capped(1_000);
    w.hold_act(&line, 10).unwrap();
    let place = read_line(&w.view(), &line).expect("the line").place;
    let a = w.a;
    let garbage = Draft::new(count_key(&line, 2), KIND_COUNT, place, b"not a count".to_vec());
    w.apply(Batch::new().put(garbage), a).unwrap();
    assert_eq!(word(read_line_count(&w.view(), &line)), words::ROW_UNREADABLE);
    assert_eq!(word(w.hold_act(&line, 1)), words::ROW_UNREADABLE, "nothing is held against a total that cannot be read");
}
