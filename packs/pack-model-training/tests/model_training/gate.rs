//! The sentences of the gate (the brief's section 6) that can pass on the core as it is, one test each, named as
//! the sentence. The others are NOT PASSED in `NOTES.md`, each with the need or the pack it waits for.

use crate::harness::{done, home, note, notes, open, prepare, refused};
use core_gate::core_body::part_a::setting::SET;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use pack_model_training::{keys, words};

/// `train.sources.others` with one source family switched on: the family whose root is `root`.
fn others_on(root: &core_pack_api::rows::store::RowKey) -> Value {
    Value::List(vec![Value::Text(pack_model_training::pure::source_id(root))])
}

/// Sentence 1.
#[test]
fn a_set_cut_from_twenty_rows_names_twenty_sources_its_parts_share_no_item_and_no_source_and_a_source_of_others_is_left_out_while_off() {
    let mut vault = open();
    let member = vault.let_in("a member", Some(home()));
    let mut rows = notes(&mut vault, 20, "the owner's own words");
    let theirs = note(&mut vault, Some(member.key), "a member's words");
    let another = note(&mut vault, Some(member.key), "another source of the same kind");
    rows.extend([theirs.clone(), another.clone()]);

    let cut = prepare(&mut vault, rows.clone());
    assert_eq!(cut.training.sources + cut.held_out.sources, 20, "twenty sources, one per row");
    assert_eq!(cut.training.rows + cut.held_out.rows, 20);
    assert!(cut.training.rows > 0 && cut.held_out.rows > 0);
    assert_eq!(cut.exact_overlaps, 0, "the two parts share no item");
    assert_eq!(cut.left_out, vec![(words::SOURCE_OFF, 2)], "the member's rows are left out while their sources are off");
    // From storage: each sampled line of the Owner's sits in exactly one stored part; no part holds the member's words.
    for i in [0, 7, 13, 19] {
        let holding = vault.large_bytes_holding(format!("the owner's own words {i}\n").as_bytes());
        assert_eq!(holding.len(), 1, "line {i} is in one stored part: {holding:?}");
        vault.reopen();
    }
    assert!(vault.large_bytes_holding(b"a member's words").is_empty(), "no stored part holds the member's words");
    vault.reopen();

    // The Owner switches ONE source family on: that row joins, the other source of the same kind stays out.
    let set = vault.set(None, keys::SOURCES_OTHERS, others_on(&theirs));
    vault.done_or_confirmed(set, &SET);
    let with = prepare(&mut vault, rows);
    assert_eq!((with.training.sources + with.held_out.sources, with.left_out.clone()), (21, vec![(words::SOURCE_OFF, 1)]));
    let seen: pack_model_training::forms::RunSeen = vault.owner(pack_model_training::verbs::READ, &pack_model_training::forms::RunRef { run: with.run }, home());
    assert_eq!(seen.row.others_joined, vec![pack_model_training::pure::source_id(&theirs)]);
    assert!(!vault.large_bytes_holding(b"a member's words").is_empty(), "the switched-on source's words are in a part");
    assert!(vault.large_bytes_holding(b"another source of the same kind").is_empty(), "one allowed kind allows no other source");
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
    assert_eq!(refused(vault.set(Some(member.key), keys::SOURCES_OTHERS, others_on(&home_key()))).word, core_setting::words::RISKY_NEEDS_OWNER);
    let set = vault.set(None, keys::SOURCES_OTHERS, others_on(&home_key()));
    vault.done_or_confirmed(set, &SET);
    let after = vault.tables_holding(b"train.sources.others").into_iter().filter(|t| t.starts_with("setting.") && !t.contains("decl")).count();
    assert!(after > before, "the Owner's change left its row ({before} before, {after} after)");
    let _ = done;
}

/// A key that names a source family in a Setting's value only (no row stands at it).
fn home_key() -> core_pack_api::rows::store::RowKey {
    core_pack_api::rows::store::RowKey::new(core_pack_api::base::register::Name::new("notes.note"), b"a family".to_vec())
}
