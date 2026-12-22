//! The four doors every pack owes (the guide, part 6).

use crate::set_up::*;

#[test]
fn close_reopen_and_tick_give_the_same_result_once() {
    let mut vault = opened();
    person(&mut vault, "p0", "Berlin");
    let query = put_query(&mut vault, IN_BERLIN).query;
    assert_eq!(sweep(&mut vault, query).entered, 1);
    let before = changes(&mut vault, query);
    vault.close();
    vault.reopen();
    vault.tick_after(61_000);
    let again = sweep(&mut vault, query);
    assert_eq!((again.written, again.entered, again.left), (0, 0, 0), "nothing is reported a second time: {again:?}");
    assert_eq!(changes(&mut vault, query), before);
}
