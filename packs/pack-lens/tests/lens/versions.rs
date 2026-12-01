//! Versions through the base host: sentences 3, 7 (third part) and 8 (first and second part) of the gate, and what
//! every pack owes: a close and a reopen with the same result once, and an erase that reaches everything.

use crate::set_up::{bound, file, home, notes_read, propose, propose_answer, section, tree, vault, words};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_lens::forms::{ExportArgs, Exported, LensFile, ListArgs, Listed, VersionArgs, Withdrawn};
use pack_lens::{keys, kinds, verbs, words as lens_words};
use proofs_host::{done, refused};

#[test]
fn two_trees_with_another_layout_and_the_same_reads_have_the_same_fingerprint_another_filter_gives_another_and_an_unknown_atom_is_refused() {
    let mut vault = vault();
    let one = file("ledger", tree(section("root", "Notes", vec![bound(words("list", "every note"), "notes")])), vec![notes_read("notes", 0)], Vec::new());
    // Another layout: two sections deep, other words, other ids; the same handle and the same read.
    let other_layout = file("ledger", tree(section("top", "All of it", vec![section("inner", "Notes", vec![words("lead", "what was written")]), bound(words("rows", "the notes"), "notes")])), vec![notes_read("notes", 0)], Vec::new());
    // The first layout again; the same read verb with another filter.
    let other_filter = file("ledger", one.tree.clone(), vec![notes_read("notes", 5)], Vec::new());
    let (a, b, c) = (propose(&mut vault, home(), &one), propose(&mut vault, home(), &other_layout), propose(&mut vault, home(), &other_filter));
    assert_ne!(a.version, b.version, "two versions");
    assert_eq!(a.fingerprint, b.fingerprint, "another layout and the same reads: the same fingerprint");
    assert_ne!(a.fingerprint, c.fingerprint, "the same read verb with another filter: another fingerprint");

    // An atom that is not of the closed set: the tree does not pass, with the pack's own word, and no version is kept.
    assert!(one.tree.contains("\"dossier_section\""), "the tree names its atoms by kind: {}", one.tree);
    let unknown = LensFile { tree: one.tree.replace("\"dossier_section\"", "\"hologram\""), ..one.clone() };
    let refusal = refused(propose_answer(&mut vault, None, home(), &unknown));
    assert_eq!(refusal.word, lens_words::UNKNOWN_ATOM, "{}", refusal.why);
    let refusal = refused(vault.owner_answer(verbs::CHECK, &unknown, home()));
    assert_eq!(refusal.word, lens_words::UNKNOWN_ATOM, "{}", refusal.why);
    let listed: Listed = vault.owner(verbs::LIST, &ListArgs { slot: one.slot.clone(), after: None, count: None }, home());
    assert_eq!(listed.versions.len(), 3, "the three versions that passed, and no fourth");
}

#[test]
fn a_withdrawn_version_is_archived_and_can_be_read_by_its_id() {
    let mut vault = vault();
    let lens = file("ledger", tree(section("root", "Notes", vec![words("list", "every note")])), Vec::new(), Vec::new());
    let proposed = propose(&mut vault, home(), &lens);
    let withdrawn: Withdrawn = vault.owner(verbs::WITHDRAW, &VersionArgs { version: proposed.version }, home());
    assert_eq!(withdrawn.version, proposed.version);
    let listed: Listed = vault.owner(verbs::LIST, &ListArgs { slot: lens.slot.clone(), after: None, count: None }, home());
    assert_eq!(listed.versions.iter().map(|v| (v.version, v.archived)).collect::<Vec<_>>(), [(proposed.version, true)], "the version is listed as archived");
    // By its id it is still read: its ids and its fingerprint.
    let exported: Exported = vault.owner(verbs::EXPORT, &ExportArgs { version: proposed.version, with_intent: true }, home());
    assert_eq!((exported.version, exported.fingerprint), (proposed.version, proposed.fingerprint));
    assert_eq!(exported.file, Some(lens.clone()), "the frozen file of the archived version");
    // The prompt it was compiled from travels only when the caller says so; the hash is of the file as it leaves.
    let bare: Exported = vault.owner(verbs::EXPORT, &ExportArgs { version: proposed.version, with_intent: false }, home());
    assert_eq!(bare.file, Some(LensFile { intent: String::new(), ..lens }));
    assert_ne!(bare.file_hash, exported.file_hash);
}

#[test]
fn a_tree_whose_leaf_holds_an_address_is_refused_and_names_the_setting_and_a_member_cannot_switch_the_key() {
    let mut vault = vault();
    let with_address = file("ledger", tree(section("root", "Notes", vec![words("link", "see https://example.org/track.png for more")])), Vec::new(), Vec::new());
    let refusal = refused(propose_answer(&mut vault, None, home(), &with_address));
    assert_eq!(refusal.word, lens_words::ADDRESS_IN_LEAF);
    assert!(refusal.why.contains(keys::REFUSE_ADDRESSES_IN_LEAVES.as_str()), "the refusal names the Setting that would let the act through: {}", refusal.why);

    // A member holds every verb of the pack at this world, and proposes a plain tree there.
    let ben = vault.let_in("Ben", Some(home()));
    let plain = file("ledger", tree(section("root", "Notes", vec![words("list", "every note")])), Vec::new(), Vec::new());
    done(propose_answer(&mut vault, Some(ben.key), home(), &plain), &verbs::PROPOSE);
    // He cannot switch the risky key; his tree with an address is still refused.
    let switched_by_him = vault.set(Some(ben.key), keys::REFUSE_ADDRESSES_IN_LEAVES, Value::Bool(false));
    assert!(!matches!(switched_by_him, core_gate::CallAnswer::Done { .. }), "a member's change of a risky key is not done: {switched_by_him:?}");
    assert_eq!(refused(propose_answer(&mut vault, Some(ben.key), home(), &with_address)).word, lens_words::ADDRESS_IN_LEAF);
    // The Owner can: the key is the one thing that stands before the act, and with it off the same tree passes.
    let switched = vault.set(None, keys::REFUSE_ADDRESSES_IN_LEAVES, Value::Bool(false));
    vault.done_or_confirmed(switched, &core_gate::core_body::part_a::setting::SET);
    done(propose_answer(&mut vault, Some(ben.key), home(), &with_address), &verbs::PROPOSE);
}

#[test]
fn after_a_close_a_reopen_and_a_tick_a_version_is_there_once_with_the_same_fingerprint() {
    let mut vault = vault();
    let lens = file("ledger", tree(section("root", "Notes", vec![bound(words("list", "every note"), "notes")])), vec![notes_read("notes", 0)], Vec::new());
    let proposed = propose(&mut vault, home(), &lens);
    vault.reopen();
    vault.ticks(2);
    let listed: Listed = vault.owner(verbs::LIST, &ListArgs { slot: lens.slot.clone(), after: None, count: None }, home());
    assert_eq!(listed.versions.iter().map(|v| (v.version, v.fingerprint, v.archived)).collect::<Vec<_>>(), [(proposed.version, proposed.fingerprint, false)]);
    let exported: Exported = vault.owner(verbs::EXPORT, &ExportArgs { version: proposed.version, with_intent: true }, home());
    assert_eq!(exported.file, Some(lens));
}

#[test]
fn an_erase_of_a_version_leaves_none_of_its_words_in_any_stored_row_with_the_packs_body_switched_off() {
    let mut vault = vault();
    let distinctive = "zanzibar-quince-lantern";
    let lens = LensFile { intent: format!("show the {distinctive} of the week"), ..file("ledger", tree(section("root", "Notes", vec![words("list", distinctive)])), Vec::new(), Vec::new()) };
    let proposed = propose(&mut vault, home(), &lens);
    let key = RowKey::by_id(TABLE_ENTITY, proposed.version);
    // The words are stored before the erase, in rows of Memory's: the check below can see them.
    let before = vault.tables_holding(distinctive.as_bytes());
    assert!(before.iter().any(|table| table.starts_with("memory.")), "the words sit in Memory's rows before the erase: {before:?}");
    vault.reopen();
    // The pack is switched off; the Owner's erase is the core's own.
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_lens::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&key, home());
    let after = vault.tables_holding(distinctive.as_bytes());
    assert!(after.is_empty(), "no stored row holds the words of the erased version: {after:?}");
    let _ = kinds::LENS;
}
