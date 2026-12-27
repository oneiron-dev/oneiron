#[test]
fn critical_rows_keep_their_order_in_the_budget() {
    let mut rows = vec![(2, true), (4, true), (3, false), (1, false)];
    let mut slots = 0..3;
    super::select_critical_first(&mut rows, |row| row.1, |_| slots.next().is_some());
    assert_eq!(rows, vec![(2, true), (4, true), (3, false)]);
}
