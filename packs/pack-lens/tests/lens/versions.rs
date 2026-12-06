//! Versions through the base host: sentences 3, 7 (third part) and 8 (first and second part) of the gate, and what
//! every pack owes: a close and a reopen with the same result once, and an erase that reaches everything.

use crate::set_up::{bound, file, home, notes_read, propose, propose_answer, section, tree, vault, words};
use core_grant::Reach;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_lens::forms::{Checked, ExportArgs, Exported, LensFile, ListArgs, Listed, VersionArgs, Withdrawn};
use pack_lens::{keys, kinds, verbs, words as lens_words};
use proofs_host::{done, refused};

#[test]
fn a_checked_file_of_an_older_kit_answers_its_own_pair_beside_the_pair_of_the_installed_pack() {
    use pack_lens::wire::generated_ui::LensVersionStamp;
    let mut vault = vault();
    let current = LensVersionStamp::current();
    let now = file("ledger", tree(section("root", "Notes", vec![words("list", "every note")])), Vec::new(), Vec::new());
    // The same tree as a file of the kit before this one wrote it: its JSON states the older kit.
    let older_kit = current.kit_version() - 1;
    let older = LensFile { tree: now.tree.replacen(&format!("\"kit_version\":{}", current.kit_version()), &format!("\"kit_version\":{older_kit}"), 1), ..now.clone() };
    assert_ne!(older.tree, now.tree, "the tree's JSON states its kit");
    let (of_now, of_older): (Checked, Checked) = (vault.owner(verbs::CHECK, &now, home()), vault.owner(verbs::CHECK, &older, home()));
    // The first pair is the file's own; the second is the installed pack's, whatever the file states.
    assert_eq!((of_older.kit_version, of_older.apps_contract_version), (older_kit, current.apps_contract_version()));
    assert_eq!((of_older.current_kit_version, of_older.current_apps_contract_version), (current.kit_version(), current.apps_contract_version()));
    assert_ne!(of_older.kit_version, of_older.current_kit_version, "an older file's kit is not the installed one");
    assert_eq!((of_now.kit_version, of_now.apps_contract_version), (of_now.current_kit_version, of_now.current_apps_contract_version), "a file of this build carries the installed pair");
    assert_eq!((of_now.current_kit_version, of_now.current_apps_contract_version), (of_older.current_kit_version, of_older.current_apps_contract_version));
    // What the two pairs are for: the older file is checked and is not proposed anew; a regeneration targets the
    // second pair.
    assert_eq!(refused(propose_answer(&mut vault, None, home(), &older)).word, pack_lens::words::TREE_REFUSED);
    propose(&mut vault, home(), &now);
}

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
    // `lens.check` answers the same fingerprint without keeping anything, and tells the layouts apart by their structure.
    let (checked, checked_other): (Checked, Checked) = (vault.owner(verbs::CHECK, &one, home()), vault.owner(verbs::CHECK, &other_layout, home()));
    assert_eq!((checked.fingerprint, checked_other.fingerprint), (a.fingerprint, a.fingerprint));
    assert_ne!(checked.structure, checked_other.structure, "another layout is another structure");
    assert_eq!(checked.reads, vec![notes_read("notes", 0)]);

    // An atom that is not of the closed set: the tree does not pass, with the pack's own word, and no version is kept.
    assert!(one.tree.contains("\"dossier_section\""), "the tree names its atoms by kind: {}", one.tree);
    let unknown = LensFile { tree: one.tree.replace("\"dossier_section\"", "\"hologram\""), ..one.clone() };
    let refusal = refused(propose_answer(&mut vault, None, home(), &unknown));
    assert_eq!(refusal.word, lens_words::UNKNOWN_ATOM, "{}", refusal.why);
    let refusal = refused(vault.owner_answer(verbs::CHECK, &unknown, home()));
    assert_eq!(refusal.word, lens_words::UNKNOWN_ATOM, "{}", refusal.why);
    // A tree stamped for another apps contract than this build's is not proposed anew.
    let current = format!("\"apps_contract_version\":{}", pack_lens::wire::generated_ui::LENS_APPS_CONTRACT_VERSION);
    assert!(one.tree.contains(&current), "{}", one.tree);
    let stale = LensFile { tree: one.tree.replace(&current, &format!("\"apps_contract_version\":{}", pack_lens::wire::generated_ui::LENS_APPS_CONTRACT_VERSION + 1)), ..one.clone() };
    assert_eq!(refused(propose_answer(&mut vault, None, home(), &stale)).word, lens_words::TREE_REFUSED);
    let listed: Listed = vault.owner(verbs::LIST, &ListArgs { slot: one.slot.clone(), after: None, count: None }, home());
    assert_eq!(listed.versions.len(), 3, "the three versions that passed, and no fourth");
}

/// Sentence 7, third part, is NOT PASSED as worded (request LENS-N5): the version is archived by Memory's own move
/// and kept, but no call of the contract gives a pack's body an archived row, so it cannot be read by its id.
/// What this proves: a withdrawn version is no longer listed or drawn, and its words are still stored.
#[test]
fn a_withdrawn_version_is_archived_it_is_listed_and_drawn_no_more_and_its_rows_are_kept() {
    let mut vault = vault();
    let lens = file("ledger", tree(section("root", "Notes", vec![words("list", "zanzibar-quince-lantern")])), Vec::new(), Vec::new());
    let proposed = propose(&mut vault, home(), &lens);
    let list = |vault: &mut proofs_host::Vault| -> Listed { vault.owner(verbs::LIST, &ListArgs { slot: lens.slot.clone(), after: None, count: None }, home()) };
    assert_eq!(list(&mut vault).versions.iter().map(|v| v.version).collect::<Vec<_>>(), [proposed.version]);
    let exported: Exported = vault.owner(verbs::EXPORT, &ExportArgs { version: proposed.version, with_intent: true }, home());
    assert_eq!((exported.version, exported.fingerprint, exported.file.clone()), (proposed.version, proposed.fingerprint, Some(lens.clone())));
    // The prompt it was compiled from travels only when the caller says so; the hash is of the file as it leaves.
    let bare: Exported = vault.owner(verbs::EXPORT, &ExportArgs { version: proposed.version, with_intent: false }, home());
    assert_eq!(bare.file, Some(LensFile { intent: String::new(), ..lens.clone() }));
    assert_ne!(bare.file_hash, exported.file_hash);

    let withdrawn: Withdrawn = vault.owner(verbs::WITHDRAW, &VersionArgs { version: proposed.version }, home());
    assert_eq!(withdrawn.version, proposed.version);
    assert!(list(&mut vault).versions.is_empty(), "a withdrawn version is not listed");
    assert_eq!(refused(vault.owner_answer(verbs::EXPORT, &ExportArgs { version: proposed.version, with_intent: true }, home())).word, lens_words::NO_SUCH);
    // Archived, not deleted: Memory keeps its rows.
    let kept = vault.tables_holding(b"zanzibar-quince-lantern");
    assert!(kept.iter().any(|table| table.starts_with("memory.")), "the archived version's rows are kept: {kept:?}");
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
    // The Owner gives him the power to change Settings at the vault. His change of a NORMAL key of this pack is then
    // admitted (done, or held for an ask as a member's write is): so what refuses him next is the key's mark alone.
    let set = core_gate::core_body::part_a::setting::SET;
    vault.give(Holder::person(ben.person), None, &[set.clone()], Reach::Vault);
    let normal = vault.set(Some(ben.key), keys::LIST_PAGE_MAX, Value::Int(50));
    assert!(matches!(normal, core_gate::CallAnswer::Done { .. } | core_gate::CallAnswer::Held { .. }), "a member who holds setting.set is not refused a normal key: {normal:?}");
    // He cannot switch the risky key; his tree with an address is still refused.
    let risky = refused(vault.set(Some(ben.key), keys::REFUSE_ADDRESSES_IN_LEAVES, Value::Bool(false)));
    assert_eq!(risky.word, core_setting::words::RISKY_NEEDS_OWNER, "{}", risky.why);
    assert_eq!(refused(propose_answer(&mut vault, Some(ben.key), home(), &with_address)).word, lens_words::ADDRESS_IN_LEAF);
    // The Owner can: the key is the one thing that stands before the act, and with it off the same tree passes.
    let switched = vault.set(None, keys::REFUSE_ADDRESSES_IN_LEAVES, Value::Bool(false));
    vault.done_or_confirmed(switched, &set);
    let (stored, _) = done(propose_answer(&mut vault, Some(ben.key), home(), &with_address), &verbs::PROPOSE);
    let stored: pack_lens::forms::Proposed = proofs_host::decode(&stored);
    // The stored version is drawn while the key is off; once the Owner switches it on again, it is not drawn.
    let draw = pack_lens::forms::RenderArgs { what: pack_lens::forms::RenderWhat::Version(stored.version), surface: String::new() };
    done(vault.owner_answer(verbs::RENDER, &draw, home()), &verbs::RENDER);
    let on_again = vault.set(None, keys::REFUSE_ADDRESSES_IN_LEAVES, Value::Bool(true));
    vault.done_or_confirmed(on_again, &set);
    let refusal = refused(vault.owner_answer(verbs::RENDER, &draw, home()));
    assert_eq!(refusal.word, lens_words::ADDRESS_IN_LEAF, "a tree proposed with the guard off is not drawn with it on: {}", refusal.why);
}

#[test]
fn after_a_close_a_reopen_and_a_tick_a_version_is_there_once_with_the_same_fingerprint() {
    let mut vault = vault();
    let lens = file("ledger", tree(section("root", "Notes", vec![bound(words("list", "every note"), "notes")])), vec![notes_read("notes", 0)], Vec::new());
    let proposed = propose(&mut vault, home(), &lens);
    vault.reopen();
    vault.ticks(2);
    let listed: Listed = vault.owner(verbs::LIST, &ListArgs { slot: lens.slot.clone(), after: None, count: None }, home());
    assert_eq!(listed.versions.iter().map(|v| (v.version, v.fingerprint)).collect::<Vec<_>>(), [(proposed.version, proposed.fingerprint)]);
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

/// The bounds are Settings, read at every door: a version stored under today's bound is refused at its drawing
/// once the Owner sets the bound below one of its tokens, and the refusal names the Setting.
#[test]
fn a_stored_version_is_held_to_the_bound_in_force_at_each_drawing_and_the_refusal_names_the_setting() {
    use pack_lens::forms::{RenderArgs, RenderWhat, Rendered};
    let mut vault = vault();
    let long_id = "a-node-with-a-long-id-of-forty-bytes-0001";
    let lens = file("ledger", tree(section("root", "Notes", vec![words(long_id, "every note")])), Vec::new(), Vec::new());
    let version = propose(&mut vault, home(), &lens).version;
    let draw = RenderArgs { what: RenderWhat::Version(version), surface: String::new() };
    let drawn: Rendered = vault.owner(verbs::RENDER, &draw, home());
    assert!(drawn.render.contains(long_id), "drawn under today's bound");
    let lowered = vault.set(None, keys::TOKEN_MAX, Value::Int(16));
    vault.done_or_confirmed(lowered, &core_gate::core_body::part_a::setting::SET);
    let refusal = refused(vault.owner_answer(verbs::RENDER, &draw, home()));
    assert_eq!(refusal.word, lens_words::OVER_BOUND);
    assert!(refusal.why.contains(keys::TOKEN_MAX.as_str()), "{}", refusal.why);
    assert_eq!(refused(propose_answer(&mut vault, None, home(), &lens)).word, lens_words::OVER_BOUND, "and it is not proposed anew");
}

/// `lens.list` gives the versions of ONE slot that stand at the place, newest first, in pages that follow one
/// another with nothing twice and nothing left out; a page is at most `lens.list.page_max` long.
#[test]
fn the_versions_of_a_slot_are_listed_newest_first_in_pages_that_follow_one_another() {
    let mut vault = vault();
    let of = |view: &str, words_of_it: &str| file(view, tree(section("root", "Notes", vec![words("list", words_of_it)])), Vec::new(), Vec::new());
    let made: Vec<_> = ["one", "two", "three"].iter().map(|text| propose(&mut vault, home(), &of("ledger", text)).version).collect();
    propose(&mut vault, home(), &of("another", "of another slot"));
    let slot = of("ledger", "any").slot;
    let page = |vault: &mut proofs_host::Vault, after, count| -> Listed { vault.owner(verbs::LIST, &ListArgs { slot: slot.clone(), after, count }, home()) };
    let all = page(&mut vault, None, None);
    assert_eq!(all.versions.iter().map(|v| v.version).collect::<Vec<_>>(), [made[2], made[1], made[0]], "newest first, and none of another slot");
    assert!(!all.more);
    let first = page(&mut vault, None, Some(2));
    assert_eq!((first.versions.iter().map(|v| v.version).collect::<Vec<_>>(), first.more), (vec![made[2], made[1]], true));
    let second = page(&mut vault, Some(made[1]), Some(2));
    assert_eq!((second.versions.iter().map(|v| v.version).collect::<Vec<_>>(), second.more), (vec![made[0]], false));
    // The Setting holds a page however many are asked for.
    let lowered = vault.set(None, keys::LIST_PAGE_MAX, Value::Int(1));
    vault.done_or_confirmed(lowered, &core_gate::core_body::part_a::setting::SET);
    let capped = page(&mut vault, None, Some(50));
    assert_eq!((capped.versions.iter().map(|v| v.version).collect::<Vec<_>>(), capped.more), (vec![made[2]], true));
}

#[test]
fn a_version_proposed_by_a_member_is_exported_with_that_members_id_as_its_proposer() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let by = |view: &str| file(view, tree(section("root", "Notes", vec![words("lead", "plain words")])), Vec::new(), Vec::new());
    let his: pack_lens::forms::Proposed = proofs_host::decode(&done(propose_answer(&mut vault, Some(ben.key.clone()), home(), &by("by-a-member")), &verbs::PROPOSE).0);
    let own = propose(&mut vault, home(), &by("by-the-owner"));
    let proposer = |vault: &mut proofs_host::Vault, version| -> Option<core_pack_api::base::fingerprint::Id> { vault.owner::<_, Exported>(verbs::EXPORT, &ExportArgs { version, with_intent: false }, home()).proposer };
    let (member, owner) = (proposer(&mut vault, his.version), proposer(&mut vault, own.version));
    assert_eq!(member, Some(ben.person.0), "the proposer is the writer the Gate proved for the act that proposed");
    assert!(owner.is_some() && owner != member, "the Owner's own version names the Owner");
}
