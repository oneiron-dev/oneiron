//! The sentences of the brief's section 6 that can pass on the core as it stands, one test each, named as the
//! sentence. Sentences 1, 3, 4, 5, 6, 7, 8 and 9 are NOT PASSED (the pack's NOTES.md names the need of
//! each); a test named `pin_of_s<n>` holds the safe side of a sentence that is NOT PASSED.

use crate::set_up::*;
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::RowKey;
use pack_recall_ranking::forms::{AskArgs, Mark, ModelStage, Why};
use pack_recall_ranking::forms::RunRow;
use pack_recall_ranking::{keys, kinds};
use std::collections::BTreeMap;

/// Sentence 1, as far as it passes today. At light effort the rows that bear on the question come in order, each
/// with its key, version, sources and place; a question nothing bears on is an empty list with its mark and reason.
/// NOT PASSED in one part, pinned here: the light plan's anchor of now on either clock is no read of the core (G11),
/// so the reply is marked `degraded` and names G11, where the sentence asks `full`.
#[test]
fn s1_recall_ask_at_light_effort_returns_the_rows_that_bear_on_a_question_in_order_and_today_names_g11() {
    let mut vault = opened();
    let both = record(&mut vault, "r1", "a grey heron nests by the river heron");
    let one = record(&mut vault, "r2", "the river runs past the old mill");
    let none = record(&mut vault, "r3", "the market sells bread on mondays");
    let summary = derived(&mut vault, "r4", "a survey of the heron", &both);
    let reply = ask(&mut vault, &light("heron river"));
    assert_eq!((reply.mark, &reply.why), (Mark::Degraded, &vec![no_time_read()]), "the one read not made is named with its need");
    let served: Vec<&RowKey> = reply.rows.iter().map(|row| &row.key).collect();
    assert_eq!(served[0], &both, "the row that holds both words first: {served:?}");
    let mut found = served.clone();
    found.sort();
    let mut expected = vec![&both, &one, &summary];
    expected.sort();
    assert_eq!(found, expected, "the rows that bear on the question; the row with neither word is not served");
    assert!(!served.contains(&&none));
    assert!(reply.rows.windows(2).all(|pair| pair[0].score >= pair[1].score), "best first");
    let stored = vault.stored_rows();
    vault.reopen();
    for row in &reply.rows {
        let (_, as_stored) = stored.iter().find(|(key, _)| key == &row.key).expect("a served row stands");
        assert_eq!((row.version, row.place, &row.kind), (as_stored.version(), home(), &core_memory::shapes::KIND_RECORD), "its version, place and kind as stored");
        let sources = if row.key == summary { vec![both.clone()] } else { Vec::new() };
        assert_eq!((&row.sources, row.sources_not_shown), (&sources, 0), "a derived record names its source; one put as ground truth names none");
        assert!(row.text.contains("river") || row.text.contains("heron"), "its words as the reader is given them");
    }
    assert!(reply.run.is_none() && reply.empty.is_none(), "no run is named while run rows are off by default");

    let nothing = ask(&mut vault, &light("zebra"));
    assert_eq!(nothing.rows.len(), 0, "nothing found is an empty list, never an invented row");
    assert_eq!(nothing.empty.as_ref().map(|e| e.reason.as_str()), Some("no_data"));
}

/// A window the caller names on the learned clock is read whole by the core (`Filter::written`): every row written
/// in it is a candidate the question matched by time, the later first, and a row written outside it is not.
#[test]
fn a_window_on_the_learned_clock_serves_the_rows_written_in_it_marked_full() {
    use pack_recall_ranking::forms::{Clock, TimeWindow};
    let mut vault = opened();
    record(&mut vault, "r1", "an early note");
    vault.tick_after(10_000);
    let from = vault.stored_rows().iter().map(|(_, row)| row.stamp.when.0).max().unwrap_or(0) + 1;
    vault.reopen();
    let late = record(&mut vault, "r2", "a late note");
    vault.tick_after(10_000);
    let later = record(&mut vault, "r3", "a later note");
    let window = TimeWindow { from_ms: Some(from), until_ms: None, clock: Clock::Learned };
    let reply = ask(&mut vault, &AskArgs { window: Some(window), kinds: vec![core_memory::shapes::KIND_RECORD], ..light("") });
    assert_eq!(reply.mark, Mark::Full, "every read of the plan was made: {:?}", reply.why);
    assert_eq!(reply.rows.iter().map(|row| &row.key).collect::<Vec<_>>(), vec![&later, &late], "the rows written in the window, the later first (the read by time weighs recency), and not the earlier one");
    assert!(reply.rows[0].score > reply.rows[1].score, "by score, not by the order of their keys: {:?}", reply.rows);
}

/// Sentence 2. A row a second reader may not read does not appear for them, and their scores, counts and order equal
/// those of a vault without that row.
#[test]
fn s2_a_row_a_second_reader_may_not_read_does_not_appear_and_her_scores_counts_and_order_equal_a_vault_without_it() {
    let reply_of = |with_hidden: bool| {
        let mut vault = opened();
        let member = vault.let_in("member-a", Some(home()));
        record(&mut vault, "r4", "a heron by the river");
        record(&mut vault, "r5", "a heron over the river at dawn");
        record(&mut vault, "r6", "the river in flood");
        if with_hidden {
            record_at(&mut vault, "r7", "heron heron heron by the river in the other world", elsewhere());
        }
        let owners = ask(&mut vault, &light("heron river"));
        (ask_by(&mut vault, Some(member.key), &light("heron river")), owners.rows.len())
    };
    let (hers, owner_sees) = reply_of(true);
    let (without, _) = reply_of(false);
    assert_eq!(owner_sees, 4, "first, the Owner is served the hidden row: it stands and bears on the question");
    let seen = |reply: &pack_recall_ranking::forms::Reply| reply.rows.iter().map(|row| (row.key.clone(), row.score.to_bits(), row.parts.iter().map(|p| p.value.to_bits()).collect::<Vec<_>>())).collect::<Vec<_>>();
    assert_eq!(hers.rows.len(), 3, "the hidden row does not appear for her");
    assert_eq!(seen(&hers), seen(&without), "her keys, scores and order equal those of a vault without the row");
    assert_eq!((hers.reads, hers.withheld_by_floor, hers.cut), (without.reads, without.withheld_by_floor, without.cut), "and her counts");
}

/// Sentence 4, its second half (its first half is NOT PASSED: the pin below). With run rows kept
/// (`recall.capture.runs` on), an ask that is not skipped has a run row and names its id (s5); the skip proves it in
/// the same vault: `recall.reader_budget` set to `none` returns `skipped`, reads nothing, serves no row, names no run
/// id, and after a close, a reopen and the ticks only the earlier ask's run row stands; the receipt ends in
/// `recall.skipped`.
#[test]
fn s4_second_half_recall_reader_budget_set_to_none_returns_skipped_with_no_run_row_and_no_run_id() {
    let mut vault = opened();
    record(&mut vault, "r8", "a heron by the river");
    capture_runs(&mut vault);
    let budgeted = ask(&mut vault, &light("heron")).run.expect("an ask with a budget names its run");
    let none: BTreeMap<String, Value> = [("default".to_owned(), Value::Text("none".into()))].into_iter().collect();
    proofs_host::done(vault.set(None, keys::READER_BUDGET, Value::Map(none)), &core_gate::core_body::part_a::setting::SET);
    let CallAnswer::Done { output, receipt, .. } = ask_answer(&mut vault, None, &light("heron"), home()) else { panic!("the ask is answered") };
    let reply: pack_recall_ranking::forms::Reply = proofs_host::decode(&output);
    assert_eq!((reply.mark, reply.run, reply.rows.len(), reply.reads.len()), (Mark::Skipped, None, 0, 0), "skipped: no read made, no run id");
    assert_eq!(reply.why, vec![Why::SkippedByProfile]);
    assert_eq!((receipt.end, receipt.word), (ReceiptEnd::Applied, Some(pack_recall_ranking::words::SKIPPED)));
    vault.close();
    vault.reopen();
    vault.tick_after(1_000);
    vault.ticks(3);
    let runs: Vec<_> = run_rows(&mut vault).into_iter().map(|row| row.run).collect();
    assert_eq!(runs, vec![budgeted], "one run row, the earlier ask's: the skipped ask has none");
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

/// Sentence 7 is NOT PASSED (G41, G83): the body has no model stage at all, so "a stage whose nested call would need
/// an ask, or has no line to pay on, is not started" is never put to the test. This PINS THE SAFE SIDE only: at effort
/// high no stage starts, no nested act and no ask exist afterwards, and the reply says `degraded` naming G41.
#[test]
fn pin_of_s7_at_effort_high_no_model_stage_starts_at_all_and_the_reply_names_g41() {
    let mut vault = opened();
    record(&mut vault, "r9", "a heron by the river");
    let asks_before = vault.open_asks().len();
    let CallAnswer::Done { output, receipt, .. } = ask_answer(&mut vault, None, &AskArgs { effort: Some("high".into()), ..light("heron") }, home()) else { panic!("the ask is answered, not held") };
    let reply: pack_recall_ranking::forms::Reply = proofs_host::decode(&output);
    assert_eq!(reply.mark, Mark::Degraded);
    assert!(reply.why.iter().any(|why| matches!(why, Why::StageNotStarted { stage: ModelStage::Rerank, why } if why.contains("G41"))), "the reason is named: {:?}", reply.why);
    assert_eq!(reply.rows.len(), 1, "the rows of the stages made are served");
    assert!(reply.why.contains(&no_time_read()));
    assert_eq!(receipt.word, Some(pack_recall_ranking::words::DEGRADED));
    assert!(receipt.acts.is_empty(), "no nested act was started, so none was held and nothing was spent: {:?}", receipt.acts);
    vault.ticks(4);
    assert_eq!(vault.open_asks().len(), asks_before, "no ask was opened");
}

/// Sentence 8 is NOT PASSED (G41, G109): the stage is skipped for every row, public or private, and the reply names
/// G41, not that a row the route does not admit was kept from a model. This PINS THE SAFE SIDE only: at effort max a
/// private row goes to no model stage, the skipped stage is named, and the row is still served to its reader.
#[test]
fn pin_of_s8_at_effort_max_no_row_goes_to_a_model_stage_and_the_skipped_stage_is_named() {
    let mut vault = opened();
    let private = record(&mut vault, "r10", "a private note about the heron");
    let reply = ask(&mut vault, &AskArgs { effort: Some("max".into()), ..light("heron") });
    assert_eq!(reply.rows.iter().map(|row| &row.key).collect::<Vec<_>>(), vec![&private], "the reader is served her row");
    assert!(reply.why.iter().any(|why| matches!(why, Why::StageNotStarted { stage: ModelStage::Rerank, .. })), "the skipped stage is named: {:?}", reply.why);
    assert_eq!(reply.mark, Mark::Degraded);
}

/// Sentence 2 for a NAMED AUDIENCE (the old DROP row's invariant: "a row the caller or a named audience may not read
/// changes no score, no count and no order"). The Owner asks and names a member as the audience: the row she may
/// not read is not served to him either, and the reply equals hers.
#[test]
fn s2_a_row_a_named_audience_may_not_read_is_not_served_to_the_caller_who_named_her() {
    use core_pack_api::{ActInput, Audience};
    let mut vault = opened();
    let member = vault.let_in("member-a", Some(home()));
    record(&mut vault, "r11", "a heron by the river");
    record_at(&mut vault, "r12", "a heron in the other world", elsewhere());
    assert_eq!(ask(&mut vault, &light("heron")).rows.len(), 2, "first, the Owner alone is served both rows");
    let frame = ActInput { place: Some(home()), audience: vec![Audience::Person(member.person.0)], args: postcard::to_allocvec(&light("heron")).expect("plain data"), ..ActInput::default() };
    let CallAnswer::Done { output, .. } = vault.call(None, pack_recall_ranking::verbs::ASK, frame, home()) else { panic!("the ask with an audience is answered") };
    let for_both: pack_recall_ranking::forms::Reply = proofs_host::decode(&output);
    let hers = ask_by(&mut vault, Some(member.key), &light("heron"));
    let keys = |reply: &pack_recall_ranking::forms::Reply| reply.rows.iter().map(|row| (row.key.clone(), row.score.to_bits())).collect::<Vec<_>>();
    assert_eq!(for_both.rows.len(), 1, "the row she may not read is not served with her named");
    assert_eq!(keys(&for_both), keys(&hers), "the same rows and scores as her own ask");
}

/// The read-side decay of a claim lands once, by its aging class: after 30 days on the vault's clock a claim of an
/// ephemeral root (`status`) has fallen to about a quarter and ranks below a durable one (`preference`) with the
/// same words; neither claim's words or confidence changed.
#[test]
fn a_claim_of_an_ephemeral_class_ranks_below_a_durable_one_after_thirty_days() {
    let mut vault = opened();
    let member = person(&mut vault, "member-a");
    let durable = claim(&mut vault, member, "preference.drink", "earl grey tea at dawn", "c1");
    let ephemeral = claim(&mut vault, member, "status.drink", "earl grey tea at dawn", "c2");
    vault.tick_after(30 * 86_400_000);
    let reply = ask(&mut vault, &AskArgs { kinds: vec![core_memory::shapes::KIND_CLAIM], ..light("earl grey tea") });
    let order: Vec<&RowKey> = reply.rows.iter().map(|row| &row.key).collect();
    assert_eq!(order, vec![&durable, &ephemeral], "the durable claim first: {:?}", reply.rows);
    // The two tie on every signal but the decay, so the ratio of their scores is the ratio of their factors:
    // 2^(-30/14) for the ephemeral class over 2^(-30/365) for the durable one (not the order of their keys).
    let expected = 2f32.powf(-30.0 / 14.0) / 2f32.powf(-30.0 / 365.0);
    let ratio = reply.rows[1].score / reply.rows[0].score;
    assert!((ratio - expected).abs() < 0.01, "the scores fell by the two classes' factors: {ratio} against {expected}");
}

/// Sentence 4's first half is NOT PASSED (RANK-N2, its deadline half): the plan is cut by the time the act has spent
/// (`CoreCalls::act_spent_micros`, whole milliseconds), but the core gives an act no deadline in its frame, so a
/// deadline of 1 ms is met only once a millisecond has passed, which the reads may not take. This door proves what
/// passes through the base host: a deadline of 1 ms is never an error; the reply is `partial` exactly when it names
/// the deadline, then with the first read only and the receipt word `recall.partial`; and a deadline not met cuts no
/// read.
#[test]
fn pin_of_s4_a_deadline_cuts_the_plan_by_the_time_the_act_spent_and_is_never_an_error() {
    let mut vault = opened();
    record(&mut vault, "r10", "a heron by the river");
    let window = pack_recall_ranking::forms::TimeWindow { from_ms: None, until_ms: None, clock: pack_recall_ranking::forms::Clock::Learned };
    let asked = |deadline_ms| AskArgs { vector: Some(vec![1.0, 0.0]), window: Some(window), deadline_ms: Some(deadline_ms), ..light("heron") };
    let CallAnswer::Done { output, receipt, .. } = ask_answer(&mut vault, None, &asked(1), home()) else { panic!("a deadline of 1 ms is answered, not refused") };
    let reply: pack_recall_ranking::forms::Reply = proofs_host::decode(&output);
    let reads = |reply: &pack_recall_ranking::forms::Reply| reply.reads.iter().map(|made| made.read).collect::<Vec<_>>();
    if reply.mark == Mark::Partial {
        assert!(reply.why.contains(&Why::Deadline { deadline_ms: 1 }), "{:?}", reply.why);
        assert_eq!(reads(&reply), vec![pack_recall_ranking::forms::Read::Words]);
        assert_eq!(receipt.word, Some(pack_recall_ranking::words::PARTIAL));
    } else {
        assert!(!reply.why.iter().any(|why| matches!(why, Why::Deadline { .. })), "{:?}", reply.why);
    }
    let reply = ask(&mut vault, &asked(3_600_000));
    assert_eq!(reads(&reply), vec![pack_recall_ranking::forms::Read::Words, pack_recall_ranking::forms::Read::Vector, pack_recall_ranking::forms::Read::Time], "a deadline not met cuts no read");
    assert_eq!(reply.mark, Mark::Full, "{:?}", reply.why);
}

/// Until `recall.prune` is built no run row is written by default (`recall.capture.runs` is off): an ask names no
/// run and, after a close, a reopen and the ticks, no run row stands. The kind `recall.run` stays on one machine.
#[test]
fn run_rows_are_off_by_default_until_the_prune_exists_and_stay_on_one_machine() {
    let mut vault = opened();
    record(&mut vault, "r12", "a heron by the river");
    let reply = ask(&mut vault, &light("heron"));
    assert!(reply.mark != Mark::Skipped && reply.run.is_none(), "no run id while run rows are off: {:?}", reply.run);
    vault.close();
    vault.reopen();
    vault.tick_after(1_000);
    vault.ticks(3);
    assert!(run_rows(&mut vault).is_empty(), "no run row is written");
    let declared = pack_recall_ranking::declaration();
    let run = declared.kinds.iter().find(|kind| kind.name == kinds::RUN).expect("the run kind is declared");
    assert!(!run.travels(), "each machine keeps and prunes its own run rows: {:?}", run.travel);
}

/// The run rows as they are stored, each read as its form; the vault is opened again after.
fn run_rows(vault: &mut proofs_host::Vault) -> Vec<RunRow> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().filter(|(key, _)| key.table == kinds::TABLE_RUN).filter_map(|(_, row)| row.read_in_form::<RunRow>().ok()).collect()
}
