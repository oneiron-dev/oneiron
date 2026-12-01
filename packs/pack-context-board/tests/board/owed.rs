//! What every pack owes, proved on the board's rows that need no render: pins and the layout's row.

use crate::set_up::{elsewhere, holding, home, note, rows_in, vault};
use core_pack_api::base::register::Name;
use pack_context_board::forms::{LayoutEdit, LayoutEdits, LayoutStaged, PinArgs, PinRef, Pinned};
use pack_context_board::{kinds, verbs};
use proofs_host::refused;

const REASON: &str = "watch the heirloom tomato seeds";
/// The pin table as the scan of every stored row names it: the table, then the kind.
const PIN_TABLE: &str = "board.pin (board.pin)";

fn pin(row: &core_pack_api::rows::store::RowKey) -> PinArgs {
    PinArgs { row: row.clone(), reason: REASON.to_string() }
}

#[test]
fn the_pack_is_installed_and_a_pin_is_put_and_dropped_with_no_step_by_hand() {
    let mut vault = vault(None);
    let seeds = note(&mut vault, "buy seeds", home());
    let pinned: Pinned = vault.owner(verbs::PIN_PUT, &pin(&seeds), home());
    assert_eq!(pinned.row, seeds);
    assert_eq!(rows_in(&mut vault, &kinds::PIN), 1, "one pin row stands");
    assert_eq!(holding(&mut vault, REASON.as_bytes()), vec![PIN_TABLE.to_string()], "the reason sits in the pin row");
    let dropped: Pinned = vault.owner(verbs::PIN_DROP, &PinRef { row: seeds.clone() }, home());
    assert_eq!(dropped.row, seeds);
    assert_eq!(rows_in(&mut vault, &kinds::PIN), 0, "the drop took the pin row");
    assert!(holding(&mut vault, REASON.as_bytes()).is_empty(), "and the reason with it");
}

#[test]
fn after_a_close_a_reopen_and_a_tick_a_pin_stands_once_and_a_second_put_adds_none() {
    let mut vault = vault(None);
    let seeds = note(&mut vault, "buy seeds", home());
    let _: Pinned = vault.owner(verbs::PIN_PUT, &pin(&seeds), home());
    vault.reopen();
    vault.ticks(1);
    let _: Pinned = vault.owner(verbs::PIN_PUT, &pin(&seeds), home());
    assert_eq!(rows_in(&mut vault, &kinds::PIN), 1, "one pin of one row by one reader");
}

#[test]
fn a_reader_without_the_power_and_a_member_of_another_place_put_no_pin_on_a_row_they_are_not_shown() {
    let mut vault = vault(None);
    let seeds = note(&mut vault, "buy seeds", home());
    let guest = vault.let_in("Gil", None);
    let no_power = refused(vault.call_as(&guest.key, verbs::PIN_PUT, &pin(&seeds), home()));
    assert_eq!(no_power.word.as_str(), "grant.missing_power", "{no_power}");
    // A member of another world holds the power there, and is not shown the note: Memory refuses the source.
    let away = vault.let_in("Ada", Some(elsewhere()));
    let not_shown = refused(vault.call_as(&away.key, verbs::PIN_PUT, &pin(&seeds), elsewhere()));
    assert!(not_shown.word.as_str().starts_with("memory."), "the pin names a row its act is not shown: {not_shown}");
    assert_eq!(rows_in(&mut vault, &kinds::PIN), 0, "no pin row was written");
}

#[test]
fn an_erase_of_the_pinned_row_takes_the_pin_and_its_reason_from_every_stored_row() {
    let mut vault = vault(None);
    let seeds = note(&mut vault, "buy seeds", home());
    let _: Pinned = vault.owner(verbs::PIN_PUT, &pin(&seeds), home());
    assert_eq!(holding(&mut vault, REASON.as_bytes()), vec![PIN_TABLE.to_string()], "before the erase the reason sits in the pin row alone");
    vault.erase(&seeds, home());
    assert!(holding(&mut vault, REASON.as_bytes()).is_empty(), "no stored row holds the reason after the erase");
    assert_eq!(rows_in(&mut vault, &kinds::PIN), 0, "the pin went with its row");
}

#[test]
fn a_fold_with_a_note_is_refused_and_names_why_and_a_layout_row_holds_no_word_of_content() {
    let mut vault = vault(None);
    let with_note = LayoutEdits { edits: vec![LayoutEdit::Fold { section: "worlds".into(), note: Some("my own words".into()), keep: Vec::new() }] };
    let refusal = refused(vault.owner_answer(verbs::LAYOUT_SET, &with_note, home()));
    assert_eq!(refusal.word, Name::new("board.layout_refused"), "{refusal}");
    assert_eq!(rows_in(&mut vault, &kinds::LAYOUT), 0, "a refused edit stages nothing");
    let _ = LayoutStaged { staged: 0 };
}
