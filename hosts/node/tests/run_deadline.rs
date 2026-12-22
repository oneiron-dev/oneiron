use core_pack_api::runner::{self};
use std::time::Duration;

#[test]
fn a_nested_budget_cannot_extend_the_parent_or_change_a_later_host_call() {
    let ordinary = Duration::from_secs(600);
    assert_eq!(runner::run_deadline(), None);
    runner::with_run_deadline(500, || {
        let end = runner::run_deadline().unwrap();
        runner::with_run_deadline(60_000, || assert_eq!(runner::run_deadline(), Some(end)));
        runner::with_run_deadline(0, || assert!(runner::run_expired()));
        assert_eq!(runner::run_deadline(), Some(end));
        assert_eq!(runner::limit_wait(Duration::ZERO), Duration::ZERO);
    });
    assert_eq!(runner::limit_wait(ordinary), ordinary);
}
