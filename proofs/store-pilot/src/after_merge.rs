//! The pilot's program after a merge: the main run with `CASES_AFTER_MERGE` cases. Its manifest
//! says `test = false`, so `cargo test` and the tests a change runs before its merge neither build
//! nor run it; `tools/test_change.py --after-merge` runs it, and what it says blocks no merge (the
//! owner's rule of 1 Dec 2026: tests run after merge and never block one). It compiles the pilot's
//! modules once more as its own: the crate has no library surface.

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
