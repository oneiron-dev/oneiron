//! The tests every pack owes (the guide, part 6) and sentence 5 and the erase of sentence 6.

use crate::gate::{elsewhere, get, home, installed, list, run, save_args, skill_file};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_skills::forms::{FindArgs, ListArgs, LoadArgs, Loaded, Saved, SkillFound, SkillSeen, SkillState};
use pack_skills::{PACK, kinds, receipt_words, verbs, words};
use proofs_host::{decode, done, holds, refused};

fn find(words: &str) -> FindArgs {
    FindArgs { words: words.to_owned(), page: None, task_type: None, count: None }
}

/// Sentence 5.
#[test]
fn a_second_reader_with_no_grant_at_the_skills_place_gets_nothing_from_list_find_or_load_for_it() {
    let mut vault = installed();
    let saved: Saved = vault.owner(verbs::SAVE, &save_args(skill_file("triage-inbox", "Sort the heron mail first.")), home());
    let found: Vec<SkillFound> = vault.owner(verbs::FIND, &find("heron"), home());
    assert_eq!(found.iter().map(|found| (found.seen.skill, found.line.as_str())).collect::<Vec<_>>(), [(saved.skill, "triage-inbox: Sorts new mail into three piles.")], "the Owner finds it by its words");
    let all = ListArgs::default();
    let load = LoadArgs { run: run("monday"), skill: saved.skill, hash: saved.hash.clone(), whole: true };

    // No Grant at all: every verb is refused at the skill's place.
    let gus = vault.let_in("Gus", None).key;
    for answer in [vault.call_as(&gus, verbs::LIST, &all, home()), vault.call_as(&gus, verbs::FIND, &find("heron"), home()), vault.call_as(&gus, verbs::LOAD, &load, home())] {
        assert_eq!(refused(answer).word, core_grant::words::MISSING_POWER);
    }
    // A member of another place holds the powers there: refused at the skill's place, and given nothing from her own.
    let mia = vault.let_in("Mia", Some(elsewhere())).key;
    assert_eq!(refused(vault.call_as(&mia, verbs::LIST, &all, home())).word, core_grant::words::MISSING_POWER, "her reach is not the skill's place");
    let (bytes, _) = done(vault.call_as(&mia, verbs::LIST, &ListArgs { states: vec![SkillState::InUse, SkillState::Candidate, SkillState::Replaced], ..ListArgs::default() }, elsewhere()), &verbs::LIST);
    assert_eq!(decode::<Vec<SkillSeen>>(&bytes), Vec::new(), "she lists none from her own place");
    let (bytes, _) = done(vault.call_as(&mia, verbs::FIND, &find("heron"), elsewhere()), &verbs::FIND);
    assert!(decode::<Vec<SkillFound>>(&bytes).is_empty(), "she finds none");
    let answer = vault.call_as(&mia, verbs::LOAD, &load, elsewhere());
    assert_eq!(crate::gate::ended(&mut vault, answer).expect_err("she loads none").word, words::NO_SUCH_SKILL, "a version out of her reach is one that is not there");
    assert_eq!(list(&mut vault, &[]).len(), 1, "the Owner still sees it");
}

/// Sentence 6, its erase: the Owner's erase of a version reaches its text, its state, its loads and its lineage,
/// with the pack's body switched off.
#[test]
fn an_erase_of_the_skill_reaches_its_load_rows_its_state_and_its_lineage_with_the_body_switched_off() {
    let mut vault = installed();
    let with_a_file = pack_skills::forms::SaveArgs { files: vec![pack_skills::forms::FilePart { path: "notes/curlew.txt".into(), bytes: b"a curlew of a file".to_vec() }], ..save_args(skill_file("triage-inbox", "Sort the sandpiper mail first.")) };
    let saved: Saved = vault.owner(verbs::SAVE, &with_a_file, home());
    let _: Loaded = vault.owner(verbs::LOAD, &LoadArgs { run: run("monday"), skill: saved.skill, hash: saved.hash.clone(), whole: true }, home());
    // Reads of it and a find, whose answers the Gate must not keep either.
    let _ = get(&mut vault, saved.skill);
    let _: Vec<SkillFound> = vault.owner(verbs::FIND, &find("sandpiper"), home());
    let id = saved.skill.to_stored();
    let of_the_pack = |vault: &mut proofs_host::Vault| -> Vec<String> {
        let rows = vault.stored_rows().into_iter().filter(|(key, _)| [kinds::STATE, kinds::LOAD, kinds::FILE].contains(&key.table) && holds(&key.key, &id)).map(|(key, _)| key.table.as_str().to_owned()).collect();
        vault.reopen();
        rows
    };
    let holding = |vault: &mut proofs_host::Vault, value: &[u8]| -> Vec<String> {
        let tables = vault.tables_holding(value);
        vault.reopen();
        tables
    };
    assert_eq!(of_the_pack(&mut vault), ["skills.file", "skills.load_row", "skills.state"], "a file row, a load row and a state row stand under the version");
    assert!(!holding(&mut vault, b"curlew.txt").is_empty(), "the file's path is stored");
    assert!(!holding(&mut vault, b"sandpiper").is_empty() && !holding(&mut vault, saved.hash.as_bytes()).is_empty(), "the text and the hash are stored");

    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, saved.skill), home());
    assert_eq!(of_the_pack(&mut vault), Vec::<String>::new(), "no row of the pack's own is left of the erased version");
    for words in [b"sandpiper".as_slice(), b"triage-inbox", b"three piles", b"curlew", saved.hash.as_bytes()] {
        let held = holding(&mut vault, words);
        assert!(held.is_empty(), "rows that still hold {:?} of the erased skill: {held:?}", String::from_utf8_lossy(words));
    }
    let naming: Vec<String> = vault
        .stored_rows()
        .into_iter()
        .filter(|(key, row)| key.table.as_str().starts_with("memory.") && row.kind.as_str() != "memory.erase_mark" && (holds(&key.key, &id) || holds(&row.body, &id)))
        .map(|(key, row)| format!("{} ({})", key.table, row.kind))
        .collect();
    assert!(naming.is_empty(), "rows of Memory left of the erased version, its lineage among them: {naming:?}");
}

/// Installed and used with no step by hand; then a close, a reopen and a tick: the same versions stand, once.
#[test]
fn after_a_close_a_reopen_and_a_tick_the_same_versions_stand_once_and_a_repeated_save_writes_nothing() {
    let mut vault = installed();
    let file = skill_file("triage-inbox", "Read the newest ten.");
    let saved: Saved = vault.owner(verbs::SAVE, &save_args(file.clone()), home());
    let before = list(&mut vault, &[]);
    vault.reopen();
    vault.ticks(2);
    assert_eq!(list(&mut vault, &[]), before, "the same version in use, once");
    let (bytes, receipt) = done(vault.owner_answer(verbs::SAVE, &save_args(file), home()), &verbs::SAVE);
    let again: Saved = decode(&bytes);
    assert_eq!((again.skill, again.wrote, receipt.word), (saved.skill, false, Some(receipt_words::DUPLICATE)), "an exact duplicate writes nothing");
    assert_eq!(list(&mut vault, &[SkillState::InUse, SkillState::Candidate, SkillState::Replaced]).len(), 1);
    assert_eq!(get(&mut vault, saved.skill).seen.state, SkillState::InUse);
}

/// The undo each write declares is true: archive takes a version out of use and restore brings it back; a reject
/// keeps the row as evidence.
#[test]
fn archive_and_restore_undo_each_other_and_a_rejected_candidate_is_kept_as_evidence() {
    use pack_skills::forms::{FilePart, Moved, SaveArgs, VersionArgs};
    let mut vault = installed();
    let saved: Saved = vault.owner(verbs::SAVE, &save_args(skill_file("triage-inbox", "Read the newest ten.")), home());
    let version = VersionArgs { skill: saved.skill };
    let archived: Moved = vault.owner(verbs::ARCHIVE, &version, home());
    assert_eq!(archived.state, SkillState::Archived);
    assert!(list(&mut vault, &[]).is_empty(), "an archived version is not in use");
    let restored: Moved = vault.owner(verbs::RESTORE, &version, home());
    assert_eq!((restored.state, list(&mut vault, &[]).len()), (SkillState::InUse, 1));
    assert_eq!(refused(vault.owner_answer(verbs::ADMIT, &version, home())).word, words::NOT_IN_LIFE, "a version in use is not admitted again");
    assert_eq!(refused(vault.owner_answer(verbs::MARK_STALE, &version, home())).word, words::NOT_IN_LIFE, "a caller's word makes no version stale");

    // The undo of a save that replaced a version: the archive gives the name back to the version it replaced.
    let later: Saved = vault.owner(verbs::SAVE, &save_args(crate::gate::skill_file_at("triage-inbox", "1.0.1", "Read the newest two.")), home());
    let undone: Moved = vault.owner(verbs::ARCHIVE, &VersionArgs { skill: later.skill }, home());
    assert_eq!((undone.state, undone.other), (SkillState::Archived, Some(saved.skill)));
    assert_eq!(list(&mut vault, &[]).iter().map(|seen| seen.skill).collect::<Vec<_>>(), [saved.skill], "the earlier version is in use again");

    let with_code = SaveArgs { files: vec![FilePart { path: "scripts/sort.sh".into(), bytes: b"sort\n".to_vec() }], ..save_args(skill_file("sort-piles", "Run the script.")) };
    let candidate: Saved = vault.owner(verbs::SAVE, &with_code, home());
    let rejected: Moved = vault.owner(verbs::REJECT, &VersionArgs { skill: candidate.skill }, home());
    assert_eq!(rejected.state, SkillState::Rejected);
    assert_eq!(get(&mut vault, candidate.skill).seen.state, SkillState::Rejected, "the row is kept");
    let back: Moved = vault.owner(verbs::RESTORE, &VersionArgs { skill: candidate.skill }, home());
    assert_eq!(back.state, SkillState::Candidate);
}

/// Site skills, a filter of `skills.find`: for a page, only a skill whose `site.json` names the page's exact
/// origin is given; a skill with no `site.json` is no site skill.
#[test]
fn find_for_a_page_gives_only_the_site_skill_whose_site_json_names_the_exact_origin() {
    use pack_skills::forms::{FilePart, SaveArgs};
    let mut vault = installed();
    let site = |name: &str, origin: &str| SaveArgs { files: vec![FilePart { path: "site.json".into(), bytes: format!("{{\"origins\":[\"{origin}\"]}}").into_bytes() }], ..save_args(skill_file(name, "Use the search box.")) };
    let _: Saved = vault.owner(verbs::SAVE, &site("shop-search", "https://shop.example"), home());
    let _: Saved = vault.owner(verbs::SAVE, &site("bank-login", "https://bank.example"), home());
    let _: Saved = vault.owner(verbs::SAVE, &save_args(skill_file("triage-inbox", "No site.")), home());
    let on = |vault: &mut proofs_host::Vault, page: &str| -> Vec<String> {
        let found: Vec<SkillFound> = vault.owner(verbs::FIND, &FindArgs { words: String::new(), page: Some(page.to_owned()), task_type: None, count: None }, home());
        found.into_iter().map(|found| found.seen.name).collect()
    };
    assert_eq!(on(&mut vault, "https://shop.example/cart?item=4"), ["shop-search"]);
    assert_eq!(on(&mut vault, "https://bank.example/"), ["bank-login"]);
    assert!(on(&mut vault, "http://shop.example/cart").is_empty(), "another scheme is another origin");
    assert!(on(&mut vault, "https://shop.example.evil.example/").is_empty(), "a longer host is another origin");
    assert!(on(&mut vault, "not a page").is_empty(), "a page that does not read matches no skill");
}
