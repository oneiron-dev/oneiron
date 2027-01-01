//! The pre-merge and long runs use identical generators and shrinkers.

use crate::pilot::{DiskEngine, Tally, take_tally};
use crate::calls::StoreCalls;
use proptest::test_runner::{Config, TestError, TestRunner};
use proptest_state_machine::{ReferenceStateMachine, StateMachineTest};
use std::time::Instant;

pub(crate) const LENGTH: std::ops::RangeInclusive<usize> = 1..=60;

// The replay scripts substitute longer budgets at these declarations.
pub(crate) const CASES_BEFORE_MERGE: u32 = 16;
pub(crate) const LARGE_FILE_CASES_BEFORE_MERGE: u32 = 32;
#[allow(dead_code)] // Only the explicitly selected after_merge target uses this.
pub(crate) const CASES_AFTER_MERGE: u32 = 256;

pub(crate) fn config(cases: u32) -> Config {
    Config { cases, failure_persistence: None, ..Config::default() }
}

fn by_step(of: &[u64; 8], and: &[u64; 8]) -> String {
    (1..=7).map(|s| format!("{s}:{}/{}", of[s], of[s] + and[s])).collect::<Vec<_>>().join(" ")
}

pub(crate) fn report(what: &str, t: &Tally, seconds: f64) {
    let armed = t.crashes
        + t.compaction_crashes
        + t.move_crashes
        + t.erase_compaction_crashes
        + t.armed_not_reached;
    eprintln!(
        "{what} ({:?}): {} cases, {} calls, {} commits, {} refusals, {seconds:.1} s",
        DiskEngine::chosen(),
        t.cases,
        t.transitions,
        t.commits,
        t.refusals,
    );
    eprintln!(
        "{what}: {armed} crash points armed: {} cut a commit (landed/all by step {}; {} alike), {} cut a compaction \
         (new image/all by step {}; {} alike), {} cut a move, {} went with a call \
         that did not reach them",
        t.crashes,
        by_step(&t.crash_landed, &t.crash_lost),
        t.crash_alike,
        t.compaction_crashes,
        by_step(&t.compaction_switched, &t.compaction_kept),
        t.compaction_alike,
        t.move_crashes,
        t.armed_not_reached,
    );
    eprintln!(
        "{what}: {} opens again, {} second opens, {} gaps told, {} resyncs, {} proofs checked, {} cut changes gave no proof, \
         {} compactions, {} not needed, {} bounded scans, {} puts that changed a kind, {} tables that changed what is shown",
        t.reopens,
        t.second_opens,
        t.gaps_told,
        t.resyncs,
        t.proofs,
        t.no_proof_at_crash,
        t.compactions,
        t.compactions_skipped,
        t.scans,
        t.kind_changes,
        t.shown_changes,
    );
    eprintln!(
        "{what}: fourth pass: {} witnessed proofs checked, {} foreign proofs refused, {} commits with a use by row, {} scrubs, {} blob files they removed",
        t.witnessed, t.foreign_refused, t.uses_by_row, t.scrubs, t.scrub_files_removed,
    );
    eprintln!(
        "{what}: objective 52: {} calls of move_large, {} moves whole, {} cut at a stop \
         (new pairs/all by step {}; {} alike), {} erases ({} commit stops, {} compaction stops), \
         {} one-list checks, {} folders looked through",
        t.move_calls,
        t.moves,
        t.move_crashes,
        by_step(&t.move_switched, &t.move_kept),
        t.move_alike,
        t.erases,
        t.erase_commit_crashes,
        t.erase_compaction_crashes,
        t.one_list_checks,
        t.folders_looked_through,
    );
    eprintln!("{what}: refusals by word: {:?}", t.refused_by);
    if t.first_failed > 0 {
        eprintln!("{what}: the first case that failed is case {} of the run", t.first_failed);
    }
}

fn mix<const LARGE: bool>(what: &str, config: Config) -> Tally {
    let started = Instant::now();
    take_tally();
    let mut runner = TestRunner::new(config.clone());
    let result = runner.run(&StoreCalls::<LARGE>::sequential_strategy(LENGTH), |(plan, calls, seen)| {
        StoreCalls::<LARGE>::test_sequential(config.clone(), plan, calls, seen);
        Ok(())
    });
    let tally = take_tally();
    eprintln!("{what}: seed {}", config.rng_seed);
    report(what, &tally, started.elapsed().as_secs_f64());
    if let Err(e) = result {
        if let TestError::Fail(_, (_, calls, _)) = &e {
            eprintln!("{what}: the shrunk sequence, {} calls: {calls:?}", calls.len());
        }
        panic!("{e}");
    }
    tally
}

pub(crate) fn run_cases(what: &str, config: Config) -> Tally {
    mix::<false>(what, config)
}

pub(crate) fn main_run(what: &str, cases: u32) {
    run_cases(what, config(cases));
}

pub(crate) fn large_file_run(what: &str, cases: u32) {
    mix::<true>(what, config(cases));
}
