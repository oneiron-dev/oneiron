//! The sentences of the gate (the brief's section 6) that can pass on the core as it is, one test each, named as
//! the sentence. The others are NOT PASSED in `NOTES.md`, each with the need or the pack it waits for.

use crate::harness::{done, home, note, notes, open, prepare, refused};
use core_gate::core_body::part_a::setting::SET;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use pack_model_training::{keys, words};

fn others_on() -> Value {
    Value::List(vec![Value::Text("notes.note".into())])
}

/// Sentence 1.
#[test]
fn a_set_cut_from_twenty_rows_names_twenty_sources_its_parts_share_no_item_and_no_source_and_a_source_of_others_is_left_out_while_off() {
    let mut vault = open();
    let member = vault.let_in("a member", Some(home()));
    let mut rows = notes(&mut vault, 20, "the owner's own words");
    let theirs = note(&mut vault, Some(member.key), "a member's words");
    rows.push(theirs.clone());

    let cut = prepare(&mut vault, rows.clone());
    assert_eq!(cut.training.sources + cut.held_out.sources, 20, "twenty sources, one per row");
    assert_eq!(cut.training.rows + cut.held_out.rows, 20);
    assert!(cut.training.rows > 0 && cut.held_out.rows > 0);
    assert_eq!(cut.exact_overlaps, 0, "the two parts share no item");
    assert_eq!(cut.left_out, vec![(words::SOURCE_OFF, 1)], "the member's row is left out while its source is off");

    // The Owner switches the source on: the same rows now cut with the member's row in, and the run names the entry.
    let set = vault.set(None, keys::SOURCES_OTHERS, others_on());
    vault.done_or_confirmed(set, &SET);
    let with = prepare(&mut vault, rows);
    assert_eq!((with.training.sources + with.held_out.sources, with.left_out.clone()), (21, vec![]));
    let seen: pack_model_training::forms::RunSeen = vault.owner(pack_model_training::verbs::READ, &pack_model_training::forms::RunRef { run: with.run }, home());
    assert_eq!(seen.row.others_joined, vec!["notes.note".to_string()]);
}

/// Sentence 9.
#[test]
fn a_members_change_of_train_sources_others_is_refused_and_an_owners_is_taken_and_leaves_its_row_in_the_list_of_changes() {
    let mut vault = open();
    let member = vault.let_in("a member", Some(home()));
    // The member holds the ordinary power to set a Setting: only the key's mark stands in the way.
    vault.give(Holder::person(member.person.0), None, &[SET], core_grant::Reach::Vault);
    let before = vault.tables_holding(b"train.sources.others").into_iter().filter(|t| t.starts_with("setting.") && !t.contains("decl")).count();
    vault.reopen();
    assert_eq!(refused(vault.set(Some(member.key), keys::SOURCES_OTHERS, others_on())).word, core_setting::words::RISKY_NEEDS_OWNER);
    let set = vault.set(None, keys::SOURCES_OTHERS, others_on());
    vault.done_or_confirmed(set, &SET);
    let after = vault.tables_holding(b"train.sources.others").into_iter().filter(|t| t.starts_with("setting.") && !t.contains("decl")).count();
    assert!(after > before, "the Owner's change left its row ({before} before, {after} after)");
    let _ = done;
}
