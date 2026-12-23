//! The sentences of the brief's section 6 that can pass on the core as it stands, one test each, named as the
//! sentence. Sentences 3, 5, 6, 7, 8 and 9 are NOT PASSED (the pack's NOTES.md names the need of
//! each); a test named `pin_of_s<n>` holds the safe side of a sentence that is NOT PASSED.

use crate::set_up::*;
use core_gate::core_body::part_a::setting::SET;
use core_gate::types::CallAnswer;
use core_pack_api::decls::setting::Value;
use pack_recall_ranking::forms::{AskArgs, Clock, Mark, Read, Reply, RunRow, TimeWindow, Why};
use pack_recall_ranking::{body, declaration, keys, kinds, words};
use proofs_host::{Build, MillisecondALook, Vault, decode, done};
use std::sync::Arc;

/// Sentence 4. A deadline of 1 ms returns `partial` naming the deadline: the first read ends at its first look at the
/// clock with what it had found by then, no read is made after it, and the receipt says `partial` too; a deadline that
/// is not met cuts nothing. With `recall.reader_budget` set to `none` an ask returns `skipped`: it makes no read, names
/// no run id, and leaves no run row beside those of the two asks before it.
#[test]
fn s4_a_deadline_of_1_ms_returns_partial_and_a_reader_budget_of_none_returns_skipped_with_no_run() {
    let build = Build::default().with_pack(declaration(), body());
    let mut vault = Vault::open(build.opening_with(|opening| {
        opening.ports.steady = Some(Arc::new(MillisecondALook::default()));
    }));
    vault.install(&declaration());
    let heron = record(&mut vault, "r10", "a heron by the river");
    capture_runs(&mut vault);
    let window = TimeWindow {
        from_ms: None,
        until_ms: None,
        clock: Clock::Learned,
    };
    let asked = |deadline_ms| AskArgs {
        vector: Some(vec![1.0, 0.0]),
        window: Some(window),
        deadline_ms: Some(deadline_ms),
        ..light("heron")
    };
    let answer = |vault: &mut Vault, args: &AskArgs| match ask_answer(vault, None, args, home()) {
        CallAnswer::Done { output, receipt } => (decode::<Reply>(&output), receipt),
        other => panic!("a deadline is answered, not refused: {other:?}"),
    };
    let reads = |reply: &Reply| reply.reads.iter().map(|made| made.read).collect::<Vec<_>>();

    let (cut, receipt) = answer(&mut vault, &asked(1));
    assert_eq!(cut.why, [Why::Deadline { deadline_ms: 1 }]);
    assert_eq!(
        (cut.mark, reads(&cut), cut.rows.len()),
        (Mark::Partial, vec![Read::Words], 0)
    );
    assert_eq!(
        (receipt.word, receipt.partial),
        (Some(words::PARTIAL), true)
    );

    let (whole, receipt) = answer(&mut vault, &asked(3_600_000));
    assert_eq!((whole.mark, receipt.partial), (Mark::Full, false));
    assert!(whole.rows.iter().any(|row| row.key == heron));
    assert_eq!(
        reads(&whole),
        [Read::Words, Read::Vector, Read::Time],
        "every read is made"
    );

    let none = Value::Map([("default".to_string(), Value::Text("none".into()))].into());
    done(vault.set(None, keys::READER_BUDGET, none), &SET);
    let (skipped, receipt) = answer(&mut vault, &asked(1));
    assert_eq!(skipped.why, [Why::SkippedByProfile]);
    assert_eq!(
        (skipped.mark, skipped.rows.len(), reads(&skipped)),
        (Mark::Skipped, 0, vec![])
    );
    assert_eq!((receipt.word, skipped.run), (Some(words::SKIPPED), None));

    vault.close();
    vault.reopen();
    vault.tick_after(1_000);
    vault.ticks(3);
    let mut runs: Vec<_> = run_rows(&mut vault)
        .into_iter()
        .map(|row| row.run)
        .collect();
    runs.sort();
    let mut named = vec![cut.run.expect("a run id"), whole.run.expect("a run id")];
    named.sort();
    assert_eq!(
        runs, named,
        "one run row for each of the two asks before the one skipped"
    );
}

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
