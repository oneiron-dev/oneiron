//! Act identity and settlement across Gate calls, ticks and reopens.

use super::bench::*;
use super::item_04_machines::joining;
use crate::laboratory::stated_record as record;
use super::item_07_secrets_and_money::{buy, paid_line};
use crate::open::Start;
use crate::tick::TickBudget;

/// GA-3 across a close and a reopen: the same act (id and request) sent again to the vault opened
/// again gives the first answer and its receipt and writes nothing; the same id with another
/// request is refused.
#[test]
fn ga_3_the_same_act_after_a_close_and_a_reopen_gives_the_first_answer_and_another_request_is_refused() {
    let f = Folders::new();
    let (first, receipt) = {
        let mut a = start_a(&f);
        let me = owner(&a);
        done(call(&mut a, me, "once", "memory.put_record", &record("said once", "once"), home(), at(2_000)))
    };
    let mut a = opened(open_in(&f, Start::NoRootYet, at(3_000)));
    let me = owner(&a);
    let seq = a.seq();
    let (again, r2) = done(call(&mut a, me, "once", "memory.put_record", &record("said once", "once"), home(), at(3_100)));
    assert_eq!((again, r2.id), (first, receipt.id), "the first answer and its receipt");
    assert_eq!(a.seq(), seq, "writes nothing");
    let (r, receipt) = refused(call(&mut a, me, "once", "memory.put_record", &record("said otherwise", "other"), home(), at(3_200)));
    assert_eq!((r.word, receipt.is_none()), (crate::words::CALL_ID_REUSED, true));
    assert_eq!(a.seq(), seq);
}

/// GA-7, LN-3 and LN-4. The act commits inside the store, which settles the hold immediately.
#[test]
fn ga_7_money_held_before_an_effect_is_settled_once_after_it() {
    let f = Folders::new();
    let (mut a, line) = paid_line(&f);
    buy(&mut a, "tea", line, 5);
    let count = core_line::read_line_count(&a.store.snapshot(), &line).expect("the line's count");
    assert_eq!((count.held, count.spent), (0, 5), "settled in the act's own commit");
    for n in 0..3 {
        let r = a.tick(at(2_000 + n * 1_000), TickBudget::default());
        assert!(r.refused.is_empty(), "{:?}", r.refused);
    }
    let count = core_line::read_line_count(&a.store.snapshot(), &line).expect("the line's count");
    assert_eq!((count.held, count.spent), (0, 5), "settled once after the effect");
}

/// GA-10 forbids both sends and tick claims until the vault arrives (RP-12).
#[test]
fn ga_10_a_joining_copy_says_it_has_not_joined() {
    let (b, _) = joining(at(1_000));
    let report = b.open_report().expect("the report");
    assert!(!report.joined, "a copy that joins later has not joined before the vault arrives");
}
