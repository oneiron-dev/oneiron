//! The sentences of the gate (the brief's section 6), each proved once through the base host. A sentence or a part
//! of one that cannot pass on the core as it is, or before a pack this one waits for, is in NOTES.md with its id.

use crate::set_up::{elsewhere, holding, home, list, log, log_bytes, mark, marked, run, turn, vault};
use core_pack_api::decls::setting::Value;
use pack_context_folding::forms::{FoldKind, FoldedTurn, Mode, Pressure, StubArgs, StubPut, UnfoldArgs, Unfolded, Window, WindowArgs};
use pack_context_folding::{keys, kinds, verbs};
use proofs_host::{Vault, done, refused};

fn window_of(vault: &mut Vault, turns: &[core_pack_api::rows::store::RowKey], used: u64) -> Window {
    vault.owner(verbs::WINDOW, &WindowArgs { run: run(), turns: turns.to_vec(), step: turns.len() as u64, used_tokens: used, window_tokens: 1000 }, home())
}

fn folded_output(turn: u64, handle: &str) -> FoldedTurn {
    FoldedTurn { turn, handles: vec![handle.to_string()], ids: vec!["task-0001".to_string()] }
}

/// Sentence 1, without the epoch (it needs a landed `fold.write`: NOT PASSED, G4 and MW-1).
#[test]
fn fold_window_names_the_stubs_and_where_the_raw_tail_starts_with_the_pressure_and_with_fold_mode_off_answers_the_raw_window() {
    let mut vault = vault();
    let turns = log(&mut vault, &["read the seed catalogue", "console of the soil test", "plan the beds"], home());
    let m = marked(&mut vault, &mark(&turns, 1, 1, Some(FoldKind::ReplOutput), "soil console", 2), home());
    let _: StubPut = vault.owner(verbs::STUB_PUT, &StubArgs { run: run(), fold: m.fold, turns: turns.clone(), outputs: vec![folded_output(1, "output:stand-in-0001")] }, home());
    let calm = window_of(&mut vault, &turns, 10);
    assert_eq!((calm.mode, calm.pressure, calm.raw_from, calm.epoch.clone()), (Mode::Own, Pressure::None, 0, None), "no epoch stands: the raw tail starts at t0");
    assert_eq!(calm.stubs.len(), 1, "the stub of the fold by kind stands in the window");
    // The soft threshold is the margin law at its seeds (30 s x 50 tokens/s = 1500 tokens, at least half the window).
    assert_eq!(window_of(&mut vault, &turns, 600).pressure, Pressure::Soft);
    assert_eq!(window_of(&mut vault, &turns, 1000).pressure, Pressure::Hard);
    // fold.mode off: the raw window, no stub and no summary.
    done(vault.set(None, keys::MODE, Value::Text("off".into())), &core_gate::core_body::part_a::setting::SET);
    let off = window_of(&mut vault, &turns, 10);
    assert_eq!((off.mode, off.stubs.len(), off.epoch, off.raw_from), (Mode::Off, 0, None, 0));
}

/// Sentence 2.
#[test]
fn a_fold_by_kind_puts_a_stub_with_its_handle_in_the_window_and_fold_unfold_appends_the_original_at_the_end_the_earlier_text_unchanged_and_the_appended_copy_can_be_marked_again_and_no_row_of_the_log_changed() {
    let mut vault = vault();
    let mut turns = log(&mut vault, &["read the seed catalogue", "console of the soil test", "plan the beds"], home());
    let before = log_bytes(&mut vault, &turns);
    let m = marked(&mut vault, &mark(&turns, 1, 1, Some(FoldKind::ReplOutput), "soil console", 2), home());
    let _: StubPut = vault.owner(verbs::STUB_PUT, &StubArgs { run: run(), fold: m.fold, turns: turns.clone(), outputs: vec![folded_output(1, "output:stand-in-0001")] }, home());
    let folded = window_of(&mut vault, &turns, 10);
    let [stub] = folded.stubs.as_slice() else { panic!("one stub: {folded:?}") };
    let text = stub.text.clone().expect("the stub's text");
    assert!(text.contains(&format!("f{}", m.fold)) && text.contains("output:stand-in-0001"), "the stub names the fold's handle and the output's: {text}");
    // The unfold appends the original after this step; the stub stays as the model saw it.
    let unfolded: Unfolded = vault.owner(verbs::UNFOLD, &UnfoldArgs { run: run(), fold: m.fold, step: 2 }, home());
    assert_eq!((unfolded.from, unfolded.through, unfolded.at), (1, 1, 3));
    let after = window_of(&mut vault, &turns, 10);
    assert_eq!(after.stubs[0].text.as_deref(), Some(text.as_str()), "the earlier text is unchanged");
    assert_eq!(after.unfolded, vec![(m.fold, 3)], "the original comes again at the end");
    // The appended copy is a new turn of the log, and a new span: it can be marked again.
    turns.push(turn(&mut vault, "console of the soil test", home()));
    let again = marked(&mut vault, &mark(&turns, 3, 3, None, "the copy again", 3), home());
    assert_eq!((again.from, again.through), (3, 3));
    assert_eq!(log_bytes(&mut vault, &turns[..3]), before, "no row of the log changed");
}

/// Sentence 5, on the stub (the epoch's part needs a landed `fold.write`: NOT PASSED, G4 and MW-1).
#[test]
fn a_reader_who_may_not_read_one_turn_of_the_span_gets_no_fold_of_it_and_that_readers_window_holds_the_raw_turns() {
    let mut vault = vault();
    let reader = vault.let_in_agent("reader-agent", Some(home()));
    // Turn 1 sits in another world the reader is not let into.
    let turns = vec![turn(&mut vault, "read the seed catalogue", home()), turn(&mut vault, "the neighbour's private plot plan", elsewhere()), turn(&mut vault, "plan the beds", home())];
    let m = marked(&mut vault, &mark(&turns, 0, 2, Some(FoldKind::ReplOutput), "three turns", 2), home());
    let _: StubPut = vault.owner(verbs::STUB_PUT, &StubArgs { run: run(), fold: m.fold, turns: turns.clone(), outputs: vec![folded_output(0, "output:stand-in-0002")] }, home());
    assert_eq!(window_of(&mut vault, &turns, 10).stubs.len(), 1, "the Owner, who reads every turn, is shown the stub");
    let args = WindowArgs { run: run(), turns: turns.clone(), step: 3, used_tokens: 10, window_tokens: 1000 };
    let seen: Window = postcard::from_bytes(&done(vault.call_as(&reader.key, verbs::WINDOW, &args, home()), &verbs::WINDOW).0).expect("a window");
    assert!(seen.stubs.is_empty() && seen.epoch.is_none() && seen.raw_from == 0, "the reader is shown no fold of a span with a turn it may not read: {seen:?}");
    let listed = refused(vault.call_as(&reader.key, verbs::DESCRIBE, &pack_context_folding::forms::FoldRef { run: run(), fold: m.fold }, home()));
    assert_eq!(listed.word.as_str(), "fold.no_such_fold", "{listed}");
}

/// Sentence 6, on the stub (the epoch's words need a landed epoch: NOT PASSED, G4 and MW-1).
#[test]
fn an_erase_of_one_covered_turn_removes_the_stubs_text_in_that_commit() {
    let mut vault = vault();
    let turns = log(&mut vault, &["read the seed catalogue", "console of the soil test", "plan the beds"], home());
    let note = "the soil console of the hidden heirloom bed";
    let m = marked(&mut vault, &mark(&turns, 1, 2, Some(FoldKind::ReplOutput), note, 2), home());
    let _: StubPut = vault.owner(verbs::STUB_PUT, &StubArgs { run: run(), fold: m.fold, turns: turns.clone(), outputs: vec![folded_output(1, "output:stand-in-0003")] }, home());
    assert_eq!(holding(&mut vault, note.as_bytes()), vec![format!("{0} ({0})", kinds::STUB)], "the note sits in the stub's row before the erase");
    vault.erase(&turns[2], home());
    assert!(holding(&mut vault, note.as_bytes()).is_empty(), "the erase of one covered turn took the stub's text");
    assert!(list(&mut vault, home()).folds.is_empty(), "and the stub");
}

/// The packet a fork writes (the brief's section 2): an entity whose words go with any row it was read from.
#[test]
fn a_packet_names_the_rows_it_was_read_from_and_an_erase_of_one_takes_its_words() {
    let mut vault = vault();
    let turns = log(&mut vault, &["read the seed catalogue", "console of the soil test"], home());
    let text = "keep the order of the heirloom seed trays";
    let put: pack_context_folding::forms::PacketPut = vault.owner(verbs::PACKET_PUT, &pack_context_folding::forms::PacketArgs { run: run(), text: text.into(), read: turns.clone() }, home());
    assert_eq!(put.key.table, core_pack_api::rows::memory::TABLE_ENTITY);
    assert_eq!(holding(&mut vault, text.as_bytes()), vec!["memory.document (memory.document_edit)".to_string()], "the words sit in the packet's document before the erase");
    vault.erase(&turns[1], home());
    assert!(holding(&mut vault, text.as_bytes()).is_empty(), "the erase of a row it was read from took the packet's words: {:?}", holding(&mut vault, text.as_bytes()));
}
