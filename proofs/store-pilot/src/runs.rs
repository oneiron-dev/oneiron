//! What the runs of the pilot share: the length of a case, the case counts before and after a merge
//! (constants: no variable or feature changes them), the configuration and the report, and the main
//! run itself. `tests.rs` runs it before a merge, `after_merge.rs` after one.

use crate::pilot::{DiskEngine, LargeFilePilot, Pilot, Tally, take_tally};
use crate::calls::{StoreCalls, StoreCallsLargeFiles};
use proptest::test_runner::{Config, TestError, TestRunner};
use proptest_state_machine::{ReferenceStateMachine, StateMachineTest};
use std::time::Instant;

pub(crate) const LENGTH: std::ops::RangeInclusive<usize> = 1..=60;

/// The cases of the main run in the tests a change runs before its merge (`tools/test_change.py`):
/// few, so that the edit to green stays quick (4.8 s of the pilot's 26.7 s measured per test on the
/// builders' host). A longer run is a change of this line, as the runs under `runs/` were.
pub(crate) const CASES_BEFORE_MERGE: u32 = 16;

/// The cases of the large-file mix in the tests a change runs before its merge (`done.sh`).
#[allow(dead_code)] // used by the large-file mix test, not by `after_merge`
pub(crate) const LARGE_FILE_CASES_BEFORE_MERGE: u32 = 32;

/// The cases of the main run after a merge (`tools/test_change.py --after-merge`, which never
/// blocks a merge): sixteen times the run before it.
#[allow(dead_code)] // the program after the merge uses it, the unit tests do not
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

/// `config.cases` call sequences on the real Store beside the reference model, from the seed the
/// configuration names (`PROPTEST_RNG_SEED`, else a random one); panics with the first difference
/// (shrunk). Gives what the run counted.
pub(crate) fn run_cases(what: &str, config: Config) -> Tally {
    let started = Instant::now();
    take_tally();
    let mut runner = TestRunner::new(config.clone());
    let result = runner.run(&StoreCalls::sequential_strategy(LENGTH), |(plan, calls, seen)| {
        Pilot::test_sequential(config.clone(), plan, calls, seen);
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

/// The main run: `cases` call sequences on the real Store beside the reference model; panics with
/// the first difference (shrunk).
pub(crate) fn main_run(what: &str, cases: u32) {
    run_cases(what, config(cases));
}

/// The large-file mix: `config.cases` call sequences heavy in large files (stage, use, move, drop,
/// erase, file again, open) on the real Store beside the reference model.
#[allow(dead_code)] // used by the large-file mix test, not by `after_merge`
pub(crate) fn run_large_file_cases(what: &str, config: Config) -> Tally {
    let started = Instant::now();
    take_tally();
    let mut runner = TestRunner::new(config.clone());
    let result = runner.run(
        &StoreCallsLargeFiles::sequential_strategy(LENGTH),
        |(plan, calls, seen)| {
            LargeFilePilot::test_sequential(config.clone(), plan, calls, seen);
            Ok(())
        },
    );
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

#[allow(dead_code)]
pub(crate) fn large_file_run(what: &str, cases: u32) {
    run_large_file_cases(what, config(cases));
}
