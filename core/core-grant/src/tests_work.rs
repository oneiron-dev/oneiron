//! GR16 with the live facts: deferred work is rebound only to a Grant of its holder that has not run
//! out by the machine's own clock.

use super::*;
use crate::role_table::powers;

#[test]
fn gr16_work_is_rebound_only_to_a_grant_that_has_not_run_out_by_the_machines_clock() {
    let mut v = Log::new(&["alice", "bob"]);
    let bob = v.holder("bob");
    let first = v.give("alice", bob, None, &[powers::INVITE], vec![v.root]);
    let g = Give::new(bob, None, set(&[powers::INVITE]), Reach::Vault, GrantKind::Delegate { ends: Moment(100) });
    let act = v.sign("alice", act_kinds::GIVE, payload(&g), vec![first.id()]);
    v.fold(&act).expect("the delegation folds");
    let work = WorkBinding::new(bob, grant_of(&first));
    let next = grant_of(&act);
    assert!(work.rebind_at(&bob, next, &v.part, &v.people, Moment(50)).is_ok(), "before its end, the successor stands");
    let late = work.rebind_at(&bob, next, &v.part, &v.people, Moment(100)).unwrap_err();
    assert_eq!(late.word, words::NOT_STANDING, "at its end, the successor has run out though no lapse is folded yet");
    assert!(work.rebind(&bob, next, &v.part).is_ok(), "the rule without a clock cannot tell");
}
