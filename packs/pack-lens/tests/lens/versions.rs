//! Versions through the base host: sentences 3, 7 (third part) and 8 (first and second part) of the gate, and what
//! every pack owes: a close and a reopen with the same result once, and an erase that reaches everything.

use crate::set_up::{bound, file, home, notes_read, propose, propose_answer, section, tree, vault, words};
use core_grant::Reach;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use pack_lens::forms::{
    Checked, ExportArgs, Exported, LensFile, ListArgs, Listed, ListedSlot, ListedSlots, SlotsArgs,
    VersionArgs, Withdrawn,
};
use pack_lens::{keys, verbs, words as lens_words};
use proofs_host::{decode, done, refused};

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

/// Neither key is set by default, and no ceiling in code stands over a text or a token.
#[test]
fn a_text_and_a_token_of_any_length_are_proposed_until_the_owner_sets_a_longest_one() {
    let mut vault = vault();
    let lens = |view: &str, id: &str, title: &str| {
        let root = section(id, title, vec![words("list", "every note")]);
        file(view, tree(root), Vec::new(), Vec::new())
    };
    let titled = lens("titled", "root", &"a".repeat(20_000));
    let named = lens("named", &"a".repeat(200), "Notes");
    for (key, most, lens) in [
        (keys::TEXT_MAX, 16_384, titled),
        (keys::TOKEN_MAX, 128, named),
    ] {
        propose(&mut vault, home(), &lens);
        vault.put_setting(key.clone(), Value::Int(most));
        let refusal = refused(propose_answer(&mut vault, None, home(), &lens));
        assert_eq!(refusal.word, lens_words::OVER_BOUND);
        assert!(refusal.why.contains(key.as_str()), "{refusal}");
    }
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
fn lens_slots_honors_its_page_setting_and_explicit_lens_list_grant() {
    let mut vault = vault();
    let first_tree = tree(section("root", "Alpha", vec![words("a", "first")]));
    let first_file = file("alpha", first_tree, Vec::new(), Vec::new());
    let first = propose(&mut vault, home(), &first_file);
    vault.machine.later(1_000);
    let second_tree = tree(section("root", "Beta", vec![words("b", "second")]));
    let second_file = file("beta", second_tree, Vec::new(), Vec::new());
    let second = propose(&mut vault, home(), &second_file);

    let first_entry = ListedSlot {
        pack: first_file.slot.pack.clone(),
        view: first_file.slot.view.clone(),
        version: first.version,
    };
    let second_entry = ListedSlot {
        pack: second_file.slot.pack.clone(),
        view: second_file.slot.view.clone(),
        version: second.version,
    };

    let read_power = core_pack_api::decls::grant::powers::READ;

    // A caller with `lens.list` but no `memory.read` has no Scope at `home`: `lens.slots` gives
    // no Scope (L1) and returns nothing, matching `lens.list`.
    let no_scope = vault.let_in("NoScope", None);
    vault.give(Holder::person(no_scope.person), None, &[verbs::LIST], Reach::At(home()));
    let ans = vault.call_as(&no_scope.key, verbs::SLOTS, &SlotsArgs::default(), home());
    let blind: ListedSlots = decode(&done(ans, &verbs::SLOTS).0);
    assert!(blind.slots.is_empty() && !blind.more);

    // An explicit Grant holding `lens.list` and `memory.read` (no role preset) sees the slots.
    let lister = vault.let_in("Lister", None);
    let powers = [verbs::LIST, read_power.clone()];
    vault.give(Holder::person(lister.person), None, &powers, Reach::At(home()));
    let ans = vault.call_as(&lister.key, verbs::SLOTS, &SlotsArgs::default(), home());
    let listed: ListedSlots = decode(&done(ans, &verbs::SLOTS).0);
    assert_eq!(listed.slots, [second_entry.clone(), first_entry.clone()]);
    assert!(!listed.more);

    // A caller with `lens.render` and `memory.read` (not `lens.list`) is refused with `lens.list`'s word.
    let renderer = vault.let_in("Renderer", None);
    let powers = [verbs::RENDER, read_power];
    vault.give(Holder::person(renderer.person), None, &powers, Reach::At(home()));
    let list_args = ListArgs { slot: first_file.slot.clone(), after: None, count: None };
    let list_word = refused(vault.call_as(&renderer.key, verbs::LIST, &list_args, home())).word;
    let slots_ans = vault.call_as(&renderer.key, verbs::SLOTS, &SlotsArgs::default(), home());
    let slots_word = refused(slots_ans).word;
    assert_eq!(list_word, core_grant::words::MISSING_POWER);
    assert_eq!(slots_word, list_word);

    // Lowering `lens.slots.page_max` caps both an omitted count and a larger requested count.
    vault.put_setting(keys::SLOTS_PAGE_MAX, Value::Int(1));
    for count in [None, Some(10)] {
        let args1 = SlotsArgs { after: None, count };
        let page1: ListedSlots = vault.owner(verbs::SLOTS, &args1, home());
        assert_eq!(page1.slots, [second_entry.clone()]);
        assert!(page1.more);
        let args2 = SlotsArgs { after: Some(second.version), count };
        let page2: ListedSlots = vault.owner(verbs::SLOTS, &args2, home());
        assert_eq!(page2.slots, [first_entry.clone()]);
        assert!(!page2.more);
    }
}
