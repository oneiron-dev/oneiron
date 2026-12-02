//! The sentences of the gate (the brief's section 6) that can pass on the core as it is, one test each, named as
//! the sentence. The others are NOT PASSED in `NOTES.md`, each with the need or the pack it waits for.

use crate::harness::{done, home, note, notes, open, prepare, refused};
use core_gate::core_body::part_a::setting::SET;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use pack_model_training::{keys, pure, words};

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
    // From storage, by the parts' pins: EVERY line of the Owner's sits in exactly one stored part, the one whose hash
    // the run pins for the side its source (here the row itself) hashes to; no part holds the member's words.
    let side_of = |key: &core_pack_api::rows::store::RowKey| if pure::held_out(&postcard::to_allocvec(key).expect("a key encodes"), 300) { cut.held_out.hash.to_hex() } else { cut.training.hash.to_hex() };
    for (i, key) in rows.iter().take(20).enumerate() {
        let holding = vault.large_bytes_holding(format!("the owner's own words {i}\n").as_bytes());
        assert!(matches!(holding.as_slice(), [one] if one.contains(&side_of(key))), "line {i} is in the stored part of its source's side: {holding:?}");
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
    vault.reopen();

    // Two rows derived from ONE real source (the core's `memory.put_record` with `written_from`): the source and both
    // rows are one family, so all three lines sit in the one stored part its side names; the parts share no source.
    let shared = note(&mut vault, None, "osprey-teal-3301 a shared source");
    let first = crate::lineage::derived(&mut vault, "osprey-teal-3302 drawn from it", vec![shared.clone()]);
    let second = crate::lineage::derived(&mut vault, "osprey-teal-3303 drawn from it too", vec![shared.clone()]);
    let mut more = notes(&mut vault, 12, "more of the owner's words");
    more.extend([shared.clone(), first, second]);
    let family = prepare(&mut vault, more);
    let side = if pure::held_out(&postcard::to_allocvec(&shared).expect("a key encodes"), 300) { family.held_out.hash.to_hex() } else { family.training.hash.to_hex() };
    for line in ["osprey-teal-3301", "osprey-teal-3302", "osprey-teal-3303"] {
        let holding = vault.large_bytes_holding(line.as_bytes());
        assert!(matches!(holding.as_slice(), [one] if one.contains(&side)), "{line} is in the part of its family's side: {holding:?}");
        vault.reopen();
    }
}

/// The stored entries of the list of changes for `train.sources.others`: (who, the change, the Grant it was under).
fn changes_of_sources_others(vault: &mut proofs_host::Vault) -> Vec<(core_pack_api::base::fingerprint::Id, core_setting::ChangeRow)> {
    let rows = vault.stored_rows().into_iter().filter(|(key, _)| key.table == core_setting::TABLE_CHANGE);
    let decoded: Vec<_> = rows.map(|(_, row)| (row.stamp.who, row.read_in_form::<core_setting::ChangeRow>().expect("a change row reads"))).collect();
    decoded.into_iter().filter(|(_, change)| change.key == keys::SOURCES_OTHERS).collect()
}

/// Sentence 9.
#[test]
fn a_members_change_of_train_sources_others_is_refused_and_an_owners_is_taken_and_leaves_its_row_in_the_list_of_changes() {
    let mut vault = open();
    let member = vault.let_in("a member", Some(home()));
    // The member holds the ordinary power to set a Setting by the Owner's Grant through the core's verb: only the
    // key's RISKY mark stands in the way.
    vault.give(Holder::person(member.person.0), None, &[SET], core_grant::Reach::Vault);
    assert!(changes_of_sources_others(&mut vault).is_empty(), "no change before");
    vault.reopen();
    let refusal = refused(vault.set(Some(member.key), keys::SOURCES_OTHERS, others_on(&home_key())));
    assert_eq!(refusal.word, core_setting::words::RISKY_NEEDS_OWNER, "refused for the RISKY mark by its word");
    assert!(changes_of_sources_others(&mut vault).is_empty(), "the refused call left no entry");
    vault.reopen();
    let set = vault.set(None, keys::SOURCES_OTHERS, others_on(&home_key()));
    vault.done_or_confirmed(set, &SET);
    let owner = vault.owner_person().0;
    let changes = changes_of_sources_others(&mut vault);
    let [(who, change)] = changes.as_slice() else { panic!("one entry for the Owner's change: {changes:?}") };
    assert_eq!((*who, change.under), (owner, None), "the Owner's own change, under no Grant");
    let core_setting::ChangeOf::Value { from, to, .. } = &change.of else { panic!("a change of the value: {change:?}") };
    assert_eq!((from.clone(), to.clone()), (None, Some(others_on(&home_key()))), "from nothing to the Owner's list");
    let _ = done;
}

/// A key that names a source family in a Setting's value only (no row stands at it).
fn home_key() -> core_pack_api::rows::store::RowKey {
    core_pack_api::rows::store::RowKey::new(core_pack_api::base::register::Name::new("notes.note"), b"a family".to_vec())
}
