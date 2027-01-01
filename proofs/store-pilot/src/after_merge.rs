//! Explicit `--test after_merge` runs the longer sequence budget on the same pilot.

#[allow(dead_code)]
#[path = "calls.rs"]
mod calls;
#[allow(dead_code)]
#[path = "model.rs"]
mod model;
#[allow(dead_code)]
#[path = "pilot.rs"]
mod pilot;
#[allow(dead_code)]
#[path = "runs.rs"]
mod runs;

#[test]
fn the_store_holds_what_the_reference_model_says_over_the_cases_after_a_merge() {
    runs::main_run("store pilot after a merge", runs::CASES_AFTER_MERGE);
}
