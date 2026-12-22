//! What every pack owes, proved on the board's rows that need no render: pins and the layout's row.

use crate::set_up::{Fills, SHELF, elsewhere, holding, home, note, rows_in, run, step, switch_the_board_off, vault};
use core_pack_api::base::register::Name;
use pack_context_board::forms::{Frame, LayoutEdit, LayoutEdits, PinArgs, PinRef, Part, Pinned};
use pack_context_board::{kinds, verbs};
use proofs_host::refused;

const REASON: &str = "watch the heirloom tomato seeds";
/// The pin table as the scan of every stored row names it: the table, then the kind.
const PIN_TABLE: &str = "board.pin (board.pin)";
const FRAME_TABLE: &str = "board.frame (board.frame)";

fn pin(row: &core_pack_api::rows::store::RowKey) -> PinArgs {
    PinArgs { row: row.clone(), reason: REASON.to_string() }
}

#[test]
fn the_pack_is_installed_and_a_pin_is_put_and_dropped_with_no_step_by_hand() {
    let mut vault = vault(&[]);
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
    let mut vault = vault(&[]);
    let seeds = note(&mut vault, "buy seeds", home());
    let _: Pinned = vault.owner(verbs::PIN_PUT, &pin(&seeds), home());
    vault.reopen();
    vault.ticks(1);
    let _: Pinned = vault.owner(verbs::PIN_PUT, &pin(&seeds), home());
    assert_eq!(rows_in(&mut vault, &kinds::PIN), 1, "one pin of one row by one reader");
}

#[test]
fn a_reader_without_the_power_and_a_member_of_another_place_put_no_pin_on_a_row_they_are_not_shown() {
    let mut vault = vault(&[]);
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
fn with_the_body_switched_off_an_erase_of_a_source_takes_the_pin_and_the_kept_frame_from_every_stored_row() {
    let mut vault = vault(&[(SHELF, Fills::Notes)]);
    let seeds = note(&mut vault, "buy seeds for the tomatoes", home());
    let _: Pinned = vault.owner(verbs::PIN_PUT, &pin(&seeds), home());
    let frame: Frame = vault.owner(verbs::FRAME_BUILD, &step("one", Part::State, Some(SHELF)), home());
    assert!(frame.frame.is_some());
    // Where the words sit before the erase: the reason in the pin row and in the frame row that showed it; the
    // note's words in its record, its index and the frame row.
    assert_eq!(holding(&mut vault, REASON.as_bytes()), vec![FRAME_TABLE.to_string(), PIN_TABLE.to_string()]);
    assert!(holding(&mut vault, b"buy seeds for the tomatoes").contains(&FRAME_TABLE.to_string()), "the served line sits in the frame row");
    switch_the_board_off(&mut vault);
    vault.erase(&seeds, home());
    assert!(holding(&mut vault, REASON.as_bytes()).is_empty(), "no stored row holds the reason after the erase");
    assert!(holding(&mut vault, b"buy seeds for the tomatoes").is_empty(), "nor the note's words");
    assert_eq!((rows_in(&mut vault, &kinds::PIN), rows_in(&mut vault, &kinds::FRAME)), (0, 0), "the pin and the frame went with their source");
}

#[test]
fn a_fold_with_a_note_is_refused_and_names_why_and_a_layout_row_holds_no_word_of_content() {
    let mut vault = vault(&[]);
    let with_note = LayoutEdits { edits: vec![LayoutEdit::Fold { section: "worlds".into(), note: Some("my own words".into()), keep: Vec::new() }] };
    let refusal = refused(vault.owner_answer(verbs::LAYOUT_SET, &with_note, home()));
    assert_eq!(refusal.word, Name::new("board.layout_refused"), "{refusal}");
    assert_eq!(rows_in(&mut vault, &kinds::LAYOUT), 0, "a refused edit stages nothing");
}

/// The second half of the gate's sentence 8: the one RISKY key of the pack. (Its first half, the route of a frame
/// handed to an agent whose model runs outside, is not built: need G94.)
#[test]
fn the_fence_of_outside_text_is_changed_by_the_owner_only_and_the_change_stands_in_a_stored_row() {
    use core_gate::types::CallAnswer;
    use core_pack_api::decls::setting::Value;
    use pack_context_board::keys;
    let key = keys::OUTSIDE_TEXT_FENCED_AS_DATA;
    let mut vault = vault(&[]);
    let member = vault.let_in("Bea", Some(home()));
    // The member may change Settings (the Owner gives her the core's power for it): a NORMAL key of the pack goes
    // through for her, the RISKY one is refused with the word that names the mark.
    vault.give(core_pack_api::decls::grant::Holder::person(member.person), None, &[Name::new("setting.set")], core_grant::Reach::Vault);
    let normal = vault.set_signed(Some(member.key), keys::FOLD_ATTENTION_ROWS, Value::Int(2));
    assert!(!matches!(normal, CallAnswer::Refused { .. }), "a normal key is not refused to her: {normal:?}");
    let before = holding(&mut vault, key.as_str().as_bytes());
    let by_member = refused(vault.set(Some(member.key), key.clone(), Value::Bool(false)));
    assert_eq!(by_member.word.as_str(), "setting.risky_needs_owner", "a member does not switch the fence off: {by_member}");
    assert_eq!(holding(&mut vault, key.as_str().as_bytes()), before, "a refused change leaves no row");
    match vault.set(None, key.clone(), Value::Bool(false)) {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { .. } => drop(vault.confirm_the_one_open_ask()),
        other => panic!("the Owner changes the risky Setting: {other:?}"),
    }
    // The list of changes is Setting's own table of signed acts: the Owner's change is one more row of it.
    let mut after = holding(&mut vault, key.as_str().as_bytes());
    for row in &before {
        after.remove(after.iter().position(|table| table == row).expect("no row that held the key's name is gone"));
    }
    assert!(after.contains(&"setting.change (setting.change)".to_string()) && after.contains(&"setting.value (setting.value)".to_string()), "the Owner's change stands in Setting's list of changes, and its value: {after:?}");
}

/// A probe of the wall the gate's sentence 2 stands on: a member pins, at a place she works in, a row of another
/// world that only she reads there; another member of the same place is not shown that pin's row.
#[test]
fn a_member_pins_at_one_place_a_row_of_a_world_only_she_reads_and_another_member_of_that_place_does_not() {
    use core_pack_api::decls::grant::{Holder, roles};
    let mut vault = vault(&[]);
    let east = elsewhere();
    let in_east = note(&mut vault, "the east orchard ledger", east);
    let (bea, ada) = (vault.let_in("Bea", Some(home())), vault.let_in("Ada", Some(home())));
    vault.give(Holder::person(bea.person), Some(roles::MEMBER), &[], core_grant::Reach::At(east));
    let hers = vault.call_as(&bea.key, verbs::PIN_PUT, &pin(&in_east), home());
    let others = vault.call_as(&ada.key, verbs::PIN_PUT, &pin(&in_east), home());
    assert!(matches!(others, core_gate::types::CallAnswer::Refused { .. }), "Ada is not shown the east row: {others:?}");
    assert!(matches!(hers, core_gate::types::CallAnswer::Done { .. }), "Bea reads the east and pins its row at home: {hers:?}");
}

/// Every size a caller chooses has a ceiling in code: what is over it is refused before anything is read or written.
#[test]
fn a_message_a_reason_a_batch_of_edits_and_a_fold_over_their_ceilings_are_refused_and_write_nothing() {
    use pack_context_board::forms::FoldArgs;
    let mut vault = vault(&[]);
    let seeds = note(&mut vault, "buy seeds", home());
    let mut long_message = step("long", Part::Query, None);
    long_message.message = Some("m".repeat(64 * 1024 + 1));
    let too_many_edits = LayoutEdits { edits: (0..65).map(|_| LayoutEdit::Unfold { section: "worlds".into() }).collect() };
    let too_many_turns = FoldArgs { reader: None, run: run(), turns: (0..257).map(|_| seeds.clone()).collect() };
    let words: Vec<String> = [
        refused(vault.owner_answer(verbs::FRAME_BUILD, &long_message, home())),
        refused(vault.owner_answer(verbs::PIN_PUT, &PinArgs { row: seeds.clone(), reason: "r".repeat(513) }, home())),
        refused(vault.owner_answer(verbs::LAYOUT_SET, &too_many_edits, home())),
        refused(vault.owner_answer(verbs::FRAME_FOLD, &too_many_turns, home())),
    ].iter().map(|refusal| refusal.word.as_str().to_string()).collect();
    assert_eq!(words, ["board.input_unreadable", "board.input_unreadable", "board.layout_refused", "board.input_unreadable"]);
    assert_eq!((rows_in(&mut vault, &kinds::FRAME), rows_in(&mut vault, &kinds::PIN), rows_in(&mut vault, &kinds::LAYOUT)), (0, 0, 0));
}

/// What the board keeps FOR a reader goes with that reader: a member's pin and her layout row are keyed by her and
/// go with the Owner's erase of her; another reader's pin and layout stand.
#[test]
fn a_members_pin_and_layout_row_go_with_the_erase_of_that_member_and_another_readers_stand() {
    use core_pack_api::rows::memory::TABLE_ENTITY;
    use core_pack_api::rows::store::RowKey;
    let mut vault = vault(&[]);
    let seeds = note(&mut vault, "buy seeds", home());
    let bea = vault.let_in("Bea", Some(home()));
    let fold = LayoutEdits { edits: vec![LayoutEdit::Fold { section: "worlds".into(), note: None, keep: Vec::new() }] };
    for who in [Some(bea.key), None] {
        let _: Pinned = vault.done_by(who, verbs::PIN_PUT, &pin(&seeds), home());
        let _: pack_context_board::forms::LayoutStaged = vault.done_by(who, verbs::LAYOUT_SET, &fold, home());
    }
    let kept = |vault: &mut proofs_host::Vault| -> (usize, usize) {
        let rows: Vec<_> = vault.stored_rows().into_iter().filter(|(_, row)| !row.body.is_empty()).map(|(key, _)| key.table).collect();
        vault.reopen();
        (rows.iter().filter(|table| **table == kinds::PIN).count(), rows.iter().filter(|table| **table == kinds::LAYOUT).count())
    };
    assert_eq!(kept(&mut vault), (2, 2), "each reader has a pin and a layout row");
    vault.erase(&RowKey::by_id(TABLE_ENTITY, bea.person.0), core_vault::log::log_place());
    assert_eq!(kept(&mut vault), (1, 1), "the member's pin and layout row went with her; the Owner's stand");
    let owners: Frame = vault.owner(verbs::FRAME_PEEK, &step("after", Part::State, None), home());
    assert!(owners.sections.iter().any(|section| section.key == "pins" && section.lines.len() == 1), "the Owner's own pin is still shown: {owners:?}");
}

/// A kept frame is keyed by its reader and holds what that reader was served: it goes with the erase of that one,
/// with the board's body off. No row of the pack's, and no lineage row of one, holds the erased member's id.
#[test]
fn with_the_body_switched_off_an_erase_of_a_member_takes_every_frame_she_was_served_and_no_row_of_the_packs_holds_her_id() {
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::rows::memory::TABLE_ENTITY;
    use core_pack_api::rows::store::RowKey;
    let mut vault = vault(&[(SHELF, Fills::Notes)]);
    let seeds = note(&mut vault, "buy seeds for the tomatoes", home());
    let bea = vault.let_in("Bea", Some(home()));
    let _: Pinned = vault.done_by(Some(bea.key), verbs::PIN_PUT, &pin(&seeds), home());
    let hers: Frame = vault.done_by(Some(bea.key), verbs::FRAME_BUILD, &step("one", Part::State, Some(SHELF)), home());
    let owners: Frame = vault.owner(verbs::FRAME_BUILD, &step("one", Part::State, Some(SHELF)), home());
    assert!(hers.frame.is_some() && owners.frame.is_some(), "each reader has a kept frame");
    let her_id = Id::from(bea.person).to_stored().to_vec();
    // The pack's rows, and Memory's lineage rows of them, that hold the member's id in a key or in a body. (Memory's
    // own mark of an erase, `memory.mark`, is keyed by the key of the row it took: the core's row, need BOARD-N3.)
    let about_her = |vault: &mut proofs_host::Vault| -> Vec<String> {
        let holds = |bytes: &[u8], value: &[u8]| bytes.windows(value.len()).any(|window| window == value);
        let rows = vault.stored_rows().into_iter().filter(|(key, row)| (key.table.as_str().starts_with("board.") || (key.table.as_str() == "memory.lineage" && holds(&key.key, b"board."))) && (holds(&key.key, &her_id) || holds(&row.body, &her_id))).map(|(key, _)| key.table.as_str().to_string()).collect();
        vault.reopen();
        rows
    };
    assert!(about_her(&mut vault).contains(&kinds::FRAME.as_str().to_string()), "her frame row is keyed by her: a check that can see");
    assert_eq!(holding(&mut vault, REASON.as_bytes()), vec![FRAME_TABLE.to_string(), PIN_TABLE.to_string()], "her pin's reason sits in her pin row and in the frame that showed it to her");
    switch_the_board_off(&mut vault);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, bea.person.0), core_vault::log::log_place());
    assert_eq!(about_her(&mut vault), Vec::<String>::new(), "no row of the pack's and no lineage row of one holds the erased member's id");
    assert!(holding(&mut vault, REASON.as_bytes()).is_empty(), "no stored row holds a word only she was served");
    assert_eq!(rows_in(&mut vault, &kinds::FRAME), 1, "the Owner's own frame stands");
}
