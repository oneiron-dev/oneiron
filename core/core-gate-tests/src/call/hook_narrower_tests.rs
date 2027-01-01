use super::hook_reach_tests::{Authority, rewrite_denied};

#[test]
fn a_hook_under_the_power_to_run_before_a_verb_may_pass_an_act_and_may_not_rewrite_it() {
    rewrite_denied(Authority::RunBeforeAndWriteAtDestination);
}
