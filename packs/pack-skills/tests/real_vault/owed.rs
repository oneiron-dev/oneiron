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
    // A skill is found by its name and its text, never by a word of the pack's own bookkeeping of it (its role,
    // its origin, the fit's analysis).
    let by_bookkeeping: Vec<SkillFound> = vault.owner(verbs::FIND, &find("knowledge written permission caller hold code-free"), home());
    assert!(by_bookkeeping.is_empty(), "found by the pack's own bookkeeping: {by_bookkeeping:?}");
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
    // And a member of the skill's own place, by the role preset: she lists, finds and loads it.
    let bea = vault.let_in("Bea", Some(home())).key;
    let (bytes, _) = done(vault.call_as(&bea, verbs::LIST, &all, home()), &verbs::LIST);
    assert_eq!(decode::<Vec<SkillSeen>>(&bytes).iter().map(|seen| seen.skill).collect::<Vec<_>>(), [saved.skill], "a member of the place lists it");
    let (bytes, _) = done(vault.call_as(&bea, verbs::FIND, &find("heron"), home()), &verbs::FIND);
    assert_eq!(decode::<Vec<SkillFound>>(&bytes).len(), 1, "and finds it");
    let answer = vault.call_as(&bea, verbs::LOAD, &load, home());
    crate::gate::ended(&mut vault, answer).expect("and loads it");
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
        let rows = vault.stored_rows().into_iter().filter(|(key, row)| ([kinds::STATE, kinds::LOAD_ROW, kinds::FILE].contains(&key.table) && holds(&key.key, &id)) || row.kind == kinds::LOAD).map(|(_, row)| row.kind.as_str().to_owned()).collect();
        vault.reopen();
        rows
    };
    let holding = |vault: &mut proofs_host::Vault, value: &[u8]| -> Vec<String> {
        let tables = vault.tables_holding(value);
        vault.reopen();
        tables
    };
    let mut stand = of_the_pack(&mut vault);
    stand.sort();
    assert_eq!(stand, ["skills.file", "skills.load", "skills.load_row", "skills.state"], "a file row, a load's Record and its row, and a state row stand for the version");
    assert!(!holding(&mut vault, b"curlew.txt").is_empty(), "the file's path is stored");
    assert!(!holding(&mut vault, b"sandpiper").is_empty() && !holding(&mut vault, saved.hash.as_bytes()).is_empty(), "the text and the hash are stored");
    assert!(!vault.large_bytes_holding(b"a curlew of a file").is_empty(), "the file's large bytes are stored");
    vault.reopen();

    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, saved.skill), home());
    let bytes_left = vault.large_bytes_holding(b"a curlew of a file");
    vault.reopen();
    assert!(bytes_left.is_empty(), "large bytes of the erased version's file are left: {bytes_left:?}");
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

    crate::gate::hold_code(&mut vault); // a candidate by a person's save: the owner's S44 holds code only with the hold on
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

/// Design choice 9 on two machines of one vault: each brings another candidate of one name into use before they
/// meet; after the exchange both machines answer alike: the version both saw is in use and both newcomers are
/// candidates; one admit by a person then settles the rows on both.
#[test]
fn when_two_machines_each_admitted_another_candidate_the_version_both_saw_stays_in_use_and_both_newcomers_are_candidates() {
    use core_gate::CallAnswer;
    use core_grant::Reach;
    use core_pack_api::decls::grant::Holder;
    use pack_skills::forms::{FilePart, GetArgs, Got, Moved, SaveArgs, VersionArgs};
    let mut first = installed();
    let both_saw: Saved = first.owner(verbs::SAVE, &save_args(skill_file("triage-inbox", "Read the newest ten.")), home());
    let candidate = |first: &mut proofs_host::Vault, version: &str| -> Saved {
        crate::gate::hold_code(first); // a candidate by a person's save: the owner's S44 holds code only with the hold on
        let with_code = SaveArgs { files: vec![FilePart { path: "scripts/sort.sh".into(), bytes: version.as_bytes().to_vec() }], ..save_args(crate::gate::skill_file_at("triage-inbox", version, "Run the script.")) };
        first.owner(verbs::SAVE, &with_code, home())
    };
    let (here, there) = (candidate(&mut first, "1.0.1"), candidate(&mut first, "1.0.2"));
    let bea = first.let_in("Bea", Some(home()));
    // A member's role preset holds `skills.get` and the core's read on the paired second machine too, once that
    // machine was opened again after the copy that brought the pack in; the admit is an admin's power, given her
    // by name.
    first.give(Holder::person(bea.person), None, &[verbs::ADMIT], Reach::At(home()));
    // The Owner's row "reversible work never asks": Bea's admit on the second machine, where the Owner holds no
    // key to answer an ask with, then goes on.
    first.never_ask_for_reversible_work();
    let mut second = first.pair_a_second_machine();
    first.give_a_full_copy(&mut second);
    second.reopen();

    // Before they meet again: the Owner admits one candidate on the first machine, Bea the other on the second.
    let _: Moved = first.owner(verbs::ADMIT, &VersionArgs { skill: here.skill }, home());
    let on_the_second = second.call_as(&bea.key, verbs::ADMIT, &VersionArgs { skill: there.skill }, home());
    assert!(matches!(on_the_second, CallAnswer::Done { .. }), "Bea's admit on the second machine: {on_the_second:?}");
    first.exchange_with(&mut second);

    for machine in [&mut first, &mut second] {
        let states = [both_saw.skill, here.skill, there.skill].map(|skill| {
            let (bytes, _) = done(machine.call_as(&bea.key, verbs::GET, &GetArgs { skill, text: false }, home()), &verbs::GET);
            decode::<Got>(&bytes).seen.state
        });
        assert_eq!(states, [SkillState::InUse, SkillState::Candidate, SkillState::Candidate], "the version both saw is in use, both newcomers are candidates");
    }
    // One admit by a person writes it down: that newcomer is in use, the other steps back, on both machines.
    let settled: Moved = first.owner(verbs::ADMIT, &VersionArgs { skill: here.skill }, home());
    assert_eq!((settled.state, settled.other), (SkillState::InUse, Some(both_saw.skill)));
    first.exchange_with(&mut second);
    for machine in [&mut first, &mut second] {
        let states = [both_saw.skill, here.skill, there.skill].map(|skill| {
            let (bytes, _) = done(machine.call_as(&bea.key, verbs::GET, &GetArgs { skill, text: false }, home()), &verbs::GET);
            decode::<Got>(&bytes).seen.state
        });
        assert_eq!(states, [SkillState::Replaced, SkillState::InUse, SkillState::Candidate], "one version of the name is in use, on both machines");
    }
}

/// The lead's ruling on the second mend: the row a load is looked up by is written from the version AND from the
/// load's Record, so an erase of that ONE Record takes the row: `skills.loads` no longer answers it, no stored row
/// names that run's load, and the same run's later load of the version meets the key the erase closed and is
/// refused with the pack's word for an erased load. Another run's load of the version stands.
#[test]
fn an_erase_of_one_loads_record_takes_the_row_it_is_looked_up_by_and_that_runs_next_load_of_the_version_is_refused_as_erased() {
    use core_pack_api::rows::memory::RecordBody;
    use pack_skills::forms::{LoadSeen, LoadsArgs};
    let mut vault = installed();
    let saved: Saved = vault.owner(verbs::SAVE, &save_args(skill_file("triage-inbox", "Read the newest ten.")), home());
    let (monday, tuesday) = (run("monday"), run("tuesday"));
    let load = |run| LoadArgs { run, skill: saved.skill, hash: saved.hash.clone(), whole: false };
    let _: Loaded = vault.owner(verbs::LOAD, &load(monday), home());
    let _: Loaded = vault.owner(verbs::LOAD, &LoadArgs { whole: true, ..load(monday) }, home());
    let _: Loaded = vault.owner(verbs::LOAD, &load(tuesday), home());
    let of_run = |vault: &mut proofs_host::Vault, run| -> Vec<RowKey> {
        let records = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::LOAD).filter(|(_, row)| row.read::<RecordBody>().and_then(|record| serde_json::from_slice::<LoadSeen>(&crate::gate::unhex(record.fields.get("load")?)).ok()).is_some_and(|seen| seen.run == run)).map(|(key, _)| key).collect();
        vault.reopen();
        records
    };
    let records = of_run(&mut vault, monday);
    assert_eq!(records.len(), 2, "monday's line and whole body: two Records");
    vault.erase(&records[0], home());

    let loads = |vault: &mut proofs_host::Vault, run| -> Vec<LoadSeen> { vault.owner(verbs::LOADS, &LoadsArgs { run: Some(run), skill: None }, home()) };
    assert_eq!(loads(&mut vault, monday), Vec::new(), "the erased load is not answered");
    assert_eq!(loads(&mut vault, tuesday).len(), 1, "another run's load stands");
    // Every stored row but the erase's own mark and the Gate's receipt lines, which keep the ids each call was
    // handed (the run's id was the caller's input to every load and to the read of the loads).
    let run_bytes = monday.to_stored();
    let naming: Vec<String> = vault
        .stored_rows()
        .into_iter()
        .filter(|(key, row)| !["memory.erase_mark", "gate.receipt_line"].contains(&row.kind.as_str()) && (holds(&key.key, &run_bytes) || holds(&row.body, &run_bytes)))
        .map(|(key, row)| format!("{} ({})", key.table, row.kind))
        .collect();
    vault.reopen();
    assert!(naming.is_empty(), "rows that still name the erased load's run: {naming:?}");
    let refusal = refused(vault.owner_answer(verbs::LOAD, &load(monday), home()));
    assert_eq!(refusal.word, words::LOAD_ERASED, "the run's later load meets the closed key: {refusal:?}");
    let _: Loaded = vault.owner(verbs::LOAD, &load(tuesday), home());
}

/// An agent's save is held by the Gate for a person before it lands. An erase of that version leaves no word of
/// it either: not in what the Gate kept of the held act.
#[test]
fn an_erase_of_a_version_an_agent_saved_through_a_held_act_leaves_no_word_of_it() {
    let mut vault = installed();
    let scout = vault.let_in_agent("Scout", Some(home()));
    let answer = vault.call_as(&scout.key, verbs::SAVE, &save_args(skill_file("count-plovers", "Count the plover on the shingle.")), home());
    assert!(matches!(answer, core_gate::CallAnswer::Held { .. }), "an agent's save is held for a person: {answer:?}");
    crate::gate::ended(&mut vault, answer).expect("it lands after the person's yes");
    let candidate = list(&mut vault, &[SkillState::Candidate]).pop().expect("the agent's candidate");
    let holding = |vault: &mut proofs_host::Vault, value: &[u8]| -> Vec<String> {
        let tables = vault.tables_holding(value);
        vault.reopen();
        tables
    };
    assert!(!holding(&mut vault, b"plover").is_empty(), "the text is stored");
    vault.erase(&RowKey::by_id(TABLE_ENTITY, candidate.skill), home());
    for words in [b"plover".as_slice(), b"shingle", candidate.hash.as_bytes()] {
        let held = holding(&mut vault, words);
        assert!(held.is_empty(), "rows that still hold {:?} of the erased version: {held:?}", String::from_utf8_lossy(words));
    }
}

/// The invariant of the life, walked through every move in one vault: after each step the name has one version in
/// use at most, and it is the one the step names.
#[test]
fn after_every_move_of_a_walk_through_the_life_the_name_has_one_version_in_use_at_most() {
    use pack_skills::forms::{FilePart, Moved, SaveArgs, VersionArgs};
    let mut vault = installed();
    let in_use = |vault: &mut proofs_host::Vault| -> Vec<core_pack_api::base::fingerprint::Id> { list(vault, &[]).into_iter().map(|seen| seen.skill).collect() };
    let step = |vault: &mut proofs_host::Vault, verb, skill| -> Moved { vault.owner(verb, &VersionArgs { skill }, home()) };
    let first: Saved = vault.owner(verbs::SAVE, &save_args(skill_file("triage-inbox", "Read the newest ten.")), home());
    assert_eq!(in_use(&mut vault), [first.skill]);
    let second: Saved = vault.owner(verbs::SAVE, &save_args(crate::gate::skill_file_at("triage-inbox", "1.0.1", "Read the newest two.")), home());
    assert_eq!(in_use(&mut vault), [second.skill], "a person's new version replaces the one in use");
    crate::gate::hold_code(&mut vault); // a candidate by a person's save: the owner's S44 holds code only with the hold on
    let with_code = SaveArgs { files: vec![FilePart { path: "scripts/sort.sh".into(), bytes: b"sort\n".to_vec() }], ..save_args(crate::gate::skill_file_at("triage-inbox", "1.0.2", "Run the script.")) };
    let third: Saved = vault.owner(verbs::SAVE, &with_code, home());
    assert_eq!(in_use(&mut vault), [second.skill], "a candidate changes nothing");
    step(&mut vault, verbs::ADMIT, third.skill);
    assert_eq!(in_use(&mut vault), [third.skill]);
    step(&mut vault, verbs::REVERT, third.skill);
    assert_eq!(in_use(&mut vault), [second.skill], "a revert brings the earlier one back");
    step(&mut vault, verbs::ARCHIVE, second.skill);
    assert_eq!(in_use(&mut vault), [first.skill], "an archive gives the name back to the version it replaced");
    assert_eq!(step(&mut vault, verbs::RESTORE, second.skill).state, SkillState::Candidate, "restored beside a version in use: a candidate");
    assert_eq!(in_use(&mut vault), [first.skill]);
    step(&mut vault, verbs::ADMIT, second.skill);
    assert_eq!(in_use(&mut vault), [second.skill]);
    step(&mut vault, verbs::REJECT, third.skill);
    step(&mut vault, verbs::RESTORE, third.skill);
    assert_eq!(in_use(&mut vault), [second.skill], "a reject and its restore touch no version in use");
    step(&mut vault, verbs::ARCHIVE, second.skill);
    assert_eq!(in_use(&mut vault), [first.skill]);
    step(&mut vault, verbs::ARCHIVE, first.skill);
    assert!(in_use(&mut vault).is_empty(), "the last version archived: the name has none in use");
    assert_eq!(step(&mut vault, verbs::RESTORE, first.skill).state, SkillState::InUse, "restored with no other in use: in use again");
    assert_eq!(in_use(&mut vault), [first.skill]);
    // A move the life does not have is refused and changes nothing.
    assert_eq!(refused(vault.owner_answer(verbs::REVERT, &VersionArgs { skill: third.skill }, home())).word, words::NOT_IN_LIFE);
    assert_eq!(in_use(&mut vault), [first.skill]);
}

/// Where a version stands and its files are read by the readers of the VERSION, not by everyone in its place: both
/// kinds are declared read by the readers of their sources, and on disk the row of where a version stands and the
/// row of each file name the version as their source (Memory's lineage), at its birth and after a move, and so
/// does the row a load is looked up by.
#[test]
fn where_a_version_stands_and_each_of_its_files_is_a_row_written_from_the_version_and_read_by_its_readers() {
    use core_pack_api::rows::store::ReaderRule;
    let declared = pack_skills::declaration();
    let readers = |kind| declared.kinds.iter().find(|declared| declared.name == kind).expect("declared").readers.clone();
    assert_eq!([kinds::STATE, kinds::FILE, kinds::LOAD_ROW].map(readers), [ReaderRule::ReadersOfSources, ReaderRule::ReadersOfSources, ReaderRule::ReadersOfSources]);

    let mut vault = installed();
    let with_a_file = pack_skills::forms::SaveArgs { files: vec![pack_skills::forms::FilePart { path: "notes/curlew.txt".into(), bytes: b"a curlew of a file".to_vec() }], ..save_args(skill_file("triage-inbox", "Sort the sandpiper mail first.")) };
    let saved: Saved = vault.owner(verbs::SAVE, &with_a_file, home());
    let _: Loaded = vault.owner(verbs::LOAD, &LoadArgs { run: run("monday"), skill: saved.skill, hash: saved.hash.clone(), whole: true }, home());
    let id = saved.skill.to_stored();
    // The lineage rows that name the version: one for each row written from it, keyed by that row's own key.
    let written_from_it = |vault: &mut proofs_host::Vault| -> Vec<&'static str> {
        let rows = vault.stored_rows();
        vault.reopen();
        let lineage: Vec<_> = rows.iter().filter(|(key, row)| key.table.as_str() == "memory.lineage" && holds(&row.body, &id)).collect();
        [("state", b"/state".as_slice()), ("file", b"/file/"), ("load", b"/load/")].into_iter().filter(|(_, part)| lineage.iter().any(|(key, _)| holds(&key.key, &[id.as_slice(), part].concat()))).map(|(what, _)| what).collect()
    };
    assert_eq!(written_from_it(&mut vault), ["state", "file", "load"], "at its birth and its first load");
    let _: pack_skills::forms::Moved = vault.owner(verbs::ARCHIVE, &pack_skills::forms::VersionArgs { skill: saved.skill }, home());
    assert_eq!(written_from_it(&mut vault), ["state", "file", "load"], "and after a move of its life");
}
