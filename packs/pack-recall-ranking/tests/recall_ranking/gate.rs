//! The sentences of the brief's section 6 that can pass on the core as it stands, one test each, named as the
//! sentence. Sentences 1, 3, 4, 5, 6, 7, 8 and 9 are NOT PASSED (the pack's NOTES.md names the need of
//! each); a test named `pin_of_s<n>` holds the safe side of a sentence that is NOT PASSED.

use crate::set_up::*;
use pack_recall_ranking::forms::RunRow;
use pack_recall_ranking::{kinds};

/// Sentence 5 is NOT PASSED: its first half passes here (the core lets a hook after a read enqueue its own work, the
/// answer to RANK-N1): after a close, a reopen and a tick, one run row stands for each earlier ask, keyed by the run
/// id its reply named, and no stored row of the run table holds a word of a question or of a row. Its second half,
/// `recall.prune` at its cadence and `recall.runs.keep_for`, is not built.
#[test]
fn s5_first_half_after_close_reopen_and_tick_one_run_row_stands_for_each_ask_and_holds_no_word() {
    let mut vault = opened();
    record(&mut vault, "r11", "a kingfisher by the weir");
    capture_runs(&mut vault);
    let first = ask(&mut vault, &light("kingfisher"));
    let second = ask(&mut vault, &light("weir"));
    vault.close();
    vault.reopen();
    vault.tick_after(1_000);
    // The work is readied, tried and run over the ticks that follow (the core's queue of work).
    vault.ticks(3);
    let mut runs: Vec<_> = run_rows(&mut vault).into_iter().map(|row| row.run).collect();
    runs.sort();
    let mut named = vec![first.run.expect("a run id"), second.run.expect("a run id")];
    named.sort();
    assert_eq!(runs, named, "one run row for each ask, under the id its reply named");
    for word in [b"kingfisher".as_slice(), b"weir"] {
        let holding = vault.tables_holding(word);
        assert!(!holding.is_empty(), "the word is stored in its record");
        assert!(!holding.iter().any(|table| table.starts_with(&format!("{} ", kinds::TABLE_RUN))), "no run row holds {:?}: {holding:?}", String::from_utf8_lossy(word));
    }
    vault.reopen();
    vault.ticks(3);
    assert_eq!(run_rows(&mut vault).len(), 2, "later ticks write no run row again");
}

/// The run rows as they are stored, each read as its form; the vault is opened again after.
fn run_rows(vault: &mut proofs_host::Vault) -> Vec<RunRow> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().filter(|(key, _)| key.table == kinds::TABLE_RUN).filter_map(|(_, row)| row.read_in_form::<RunRow>().ok()).collect()
}
