//! The sentences of the gate (brief skills, section 6).

use core_gate::{CallAnswer, ReceiptEnd};
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::scope::Place;
use pack_skills::forms::{CallArgs, FilePart, ForkArgs, GetArgs, Got, ListArgs, LoadArgs, LoadSeen, Loaded, LoadsArgs, Moved, Origin, Resolved, SaveArgs, Saved, SkillSeen, SkillState, Tier, VersionArgs};
use pack_skills::{body, declaration, keys, receipt_words, verbs, words};
use proofs_host::{Build, Vault, decode, done, refused};

pub const TEST: Purpose = Purpose::new("pack_skills.tests");

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"a workshop"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another workshop"]))
}

/// The bytes of a hex text (a Record's field holds JSON in hex).
pub fn unhex(text: &str) -> Vec<u8> {
    (0..text.len() / 2).filter_map(|at| u8::from_str_radix(&text[at * 2..at * 2 + 2], 16).ok()).collect()
}

pub fn run(name: &str) -> Id {
    Id::of(TEST, &[b"run", name.as_bytes()])
}

pub fn installed() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

/// A skill file of the name `name` whose instruction text is `body`.
pub fn skill_file(name: &str, body: &str) -> String {
    skill_file_at(name, "1.0.0", body)
}

pub fn skill_file_at(name: &str, version: &str, body: &str) -> String {
    format!("---\nname: {name}\ndescription: Sorts new mail into three piles.\nversion: {version}\nallowed-tools: [\"mail.message.list\"]\n---\n# {name}\n{body}\n")
}

pub fn save_args(file: String) -> SaveArgs {
    SaveArgs { file, files: Vec::new(), protected: false, shipped_by: None }
}

pub fn list(vault: &mut Vault, states: &[SkillState]) -> Vec<SkillSeen> {
    vault.owner(verbs::LIST, &ListArgs { name: None, states: states.to_vec(), count: None }, home())
}

pub fn get(vault: &mut Vault, skill: Id) -> Got {
    vault.owner(verbs::GET, &GetArgs { skill, text: true }, home())
}

/// How a call ended once the Owner confirmed the ask it opened: applied, or refused with its word.
pub fn ended(vault: &mut Vault, answer: CallAnswer) -> Result<(), Refusal> {
    match answer {
        CallAnswer::Done { .. } => Ok(()),
        CallAnswer::Refused { refusal, .. } => Err(refusal),
        CallAnswer::Held { held, receipt } => {
            vault.answer_the_ask_of(held);
            let (receipts, refusals) = vault.ticks_and_refusals(8);
            if receipts.iter().any(|r| r.call == receipt.call && r.end == ReceiptEnd::Applied) {
                Ok(())
            } else {
                Err(refusals.into_iter().next().unwrap_or_else(|| panic!("the held act ended applied or refused: {receipts:?}")))
            }
        }
    }
}

/// Sentence 1.
#[test]
fn a_persons_save_is_in_use_after_the_fit_step_the_same_save_by_an_agent_is_a_candidate_and_each_receipt_names_the_writer_the_core_stamped() {
    let mut vault = installed();
    let owner: Id = vault.owner_person().into();
    let (bytes, receipt) = done(vault.owner_answer(verbs::SAVE, &save_args(skill_file("triage-inbox", "Read the newest ten.")), home()), &verbs::SAVE);
    let saved: Saved = decode(&bytes);
    assert_eq!((saved.state, saved.wrote, saved.hits), (SkillState::InUse, true, 0), "a person's save is in use after the fit step");
    assert_eq!((receipt.actor.id, receipt.word.clone()), (owner, Some(receipt_words::ADMITTED)), "the receipt names the person and the state");
    assert_eq!(get(&mut vault, saved.skill).seen.writer, owner, "the version's writer is the core's stamp");

    let scout = vault.let_in_agent("Scout", Some(home()));
    let same = save_args(skill_file("sort-receipts", "Read the newest ten."));
    // An agent's write is held for a person; the receipt that counts is the one of the APPLIED act.
    let CallAnswer::Held { held, receipt: held_receipt } = vault.call_as(&scout.key, verbs::SAVE, &same, home()) else { panic!("an agent's save is held for a person's confirm") };
    vault.answer_the_ask_of(held);
    let (receipts, refusals) = vault.ticks_and_refusals(8);
    let applied = receipts.iter().find(|receipt| receipt.call == held_receipt.call && receipt.end == ReceiptEnd::Applied).unwrap_or_else(|| panic!("the agent's save lands once a person confirmed it: {refusals:?}"));
    let candidates = list(&mut vault, &[SkillState::Candidate]);
    assert_eq!(candidates.len(), 1, "the same save by an agent is a candidate: {candidates:?}");
    let agent: Id = scout.person.into();
    assert_eq!((candidates[0].name.as_str(), candidates[0].writer, candidates[0].origin.clone()), ("sort-receipts", agent, Origin::Written));
    // The fit step says why it is a candidate: the agent names a need that no version in use of the name holds.
    assert_eq!((applied.actor.id, applied.word.clone()), (agent, Some(receipt_words::CANDIDATE_ON_HIT)), "the applied receipt names the agent the core stamped and the state");
    assert_eq!(list(&mut vault, &[]).iter().map(|seen| seen.name.as_str()).collect::<Vec<_>>(), ["triage-inbox"], "only the person's version is in use");
}

/// Sentence 2.
#[test]
fn a_run_loads_the_exact_hash_it_names_and_after_a_changed_byte_is_saved_that_run_still_reads_the_old_hash_and_a_new_run_loads_the_new_one() {
    let mut vault = installed();
    let first: Saved = vault.owner(verbs::SAVE, &save_args(skill_file("triage-inbox", "Read the newest ten.")), home());
    let load = |skill: Id, hash: &str, run: Id| LoadArgs { run, skill, hash: hash.to_owned(), whole: true };
    let loaded: Loaded = vault.owner(verbs::LOAD, &load(first.skill, &first.hash, run("monday")), home());
    assert_eq!((loaded.skill, loaded.hash.as_str()), (first.skill, first.hash.as_str()));
    let record: Vec<LoadSeen> = vault.owner(verbs::LOADS, &LoadsArgs { run: Some(run("monday")), skill: None }, home());
    assert_eq!(record.iter().map(|load| (load.skill, load.hash.as_str(), load.whole)).collect::<Vec<_>>(), [(first.skill, first.hash.as_str(), true)], "the record names the exact hash");
    let rows = vault.stored_rows();
    vault.reopen();
    let stored: Vec<LoadSeen> = rows.iter().filter(|(key, _)| key.table == pack_skills::kinds::LOAD_ROW).filter_map(|(_, row)| row.read_in_form().ok()).collect();
    assert_eq!(stored.iter().map(|load| (load.run, load.skill, load.hash.as_str(), load.whole)).collect::<Vec<_>>(), [(run("monday"), first.skill, first.hash.as_str(), true)], "the stored load row names the run, the version and the exact hash");
    // And the Record of Memory's that another pack hears: one, of the kind `skills.load`, with the same load in it.
    let records: Vec<LoadSeen> = rows.iter().filter(|(_, row)| row.kind == pack_skills::kinds::LOAD).filter_map(|(_, row)| row.read::<core_pack_api::rows::memory::RecordBody>()).filter_map(|record| serde_json::from_slice(&unhex(record.fields.get("load")?)).ok()).collect();
    assert_eq!(records, stored, "one Record of the load, with the same run, version and hash");
    // A run that loads the index line and then the whole body: one row it is looked up by, whole from then on and
    // dated by the first load; two Records, since a Record is written once.
    let line: Loaded = vault.owner(verbs::LOAD, &LoadArgs { whole: false, ..load(first.skill, &first.hash, run("wednesday")) }, home());
    let whole: Loaded = vault.owner(verbs::LOAD, &load(first.skill, &first.hash, run("wednesday")), home());
    let again: Loaded = vault.owner(verbs::LOAD, &LoadArgs { whole: false, ..load(first.skill, &first.hash, run("wednesday")) }, home());
    assert_eq!((line.whole, whole.whole, again.whole), (false, true, true));
    let of_the_run: Vec<LoadSeen> = vault.owner(verbs::LOADS, &LoadsArgs { run: Some(run("wednesday")), skill: None }, home());
    assert_eq!(of_the_run.iter().map(|load| load.whole).collect::<Vec<_>>(), [true], "one load of that run and version");
    let rows = vault.stored_rows();
    vault.reopen();
    let wholes: Vec<bool> = rows.iter().filter(|(_, row)| row.kind == pack_skills::kinds::LOAD).filter_map(|(_, row)| row.read::<core_pack_api::rows::memory::RecordBody>()).filter_map(|record| serde_json::from_slice::<LoadSeen>(&unhex(record.fields.get("load")?)).ok()).filter(|load| load.run == run("wednesday")).map(|load| load.whole).collect();
    assert_eq!((wholes.len(), wholes.contains(&false), wholes.contains(&true)), (2, true, true), "the line's Record and the whole body's Record");

    // A changed skill carries a new version label (the old supersede door's refusal).
    assert_eq!(refused(vault.owner_answer(verbs::SAVE, &save_args(skill_file("triage-inbox", "Read the newest two.")), home())).word, words::VERSION_KEPT);
    let second: Saved = vault.owner(verbs::SAVE, &save_args(skill_file_at("triage-inbox", "1.0.1", "Read the newest two.")), home());
    assert!(second.skill != first.skill && second.hash != first.hash && second.state == SkillState::InUse, "a changed byte is a new version beside the old one");
    assert_eq!(get(&mut vault, first.skill).seen.state, SkillState::Replaced);

    // The first run still reads the hash it named.
    let again: Loaded = vault.owner(verbs::LOAD, &load(first.skill, &first.hash, run("monday")), home());
    assert_eq!(again.hash, first.hash);
    assert!(get(&mut vault, first.skill).text.expect("the old text").contains("newest ten"), "that run still reads the old bytes");
    // A new run does not load the old version, and loads the new one by its own hash.
    assert_eq!(refused(vault.owner_answer(verbs::LOAD, &load(first.skill, &first.hash, run("tuesday")), home())).word, words::NOT_IN_USE);
    assert_eq!(refused(vault.owner_answer(verbs::LOAD, &load(second.skill, &first.hash, run("tuesday")), home())).word, words::HASH_MOVED);
    let new: Loaded = vault.owner(verbs::LOAD, &load(second.skill, &second.hash, run("tuesday")), home());
    assert_eq!(new.hash, second.hash);
    assert!(get(&mut vault, second.skill).text.expect("the new text").contains("newest two"));
}

/// Sentence 3, without its child run (need G76: the core hands a body no lineage of the act).
#[test]
fn the_writing_agents_own_run_is_refused_at_admit_of_its_candidate_a_person_admits_it_and_revert_brings_the_earlier_version_back_and_the_later_one_is_a_candidate() {
    let mut vault = installed();
    let first: Saved = vault.owner(verbs::SAVE, &save_args(skill_file("triage-inbox", "Read the newest ten.")), home());
    let scout = vault.let_in_agent("Scout", Some(home()));
    vault.give(Holder::person(scout.person), None, &[verbs::ADMIT], Reach::At(home()));
    let answer = vault.call_as(&scout.key, verbs::SAVE, &save_args(skill_file_at("triage-inbox", "1.0.1", "Read the newest two.")), home());
    ended(&mut vault, answer).expect("the agent's save lands as a candidate");
    let candidate = list(&mut vault, &[SkillState::Candidate]).pop().expect("the agent's candidate");
    assert_eq!(candidate.writer, Id::from(scout.person));

    let answer = vault.call_as(&scout.key, verbs::ADMIT, &VersionArgs { skill: candidate.skill }, home());
    assert_eq!(ended(&mut vault, answer).expect_err("the writer does not admit its own candidate").word, words::WRITER_ADMITS);
    assert_eq!(get(&mut vault, candidate.skill).seen.state, SkillState::Candidate, "the candidate waits");

    let (bytes, receipt) = done(vault.owner_answer(verbs::ADMIT, &VersionArgs { skill: candidate.skill }, home()), &verbs::ADMIT);
    assert_eq!(decode::<Moved>(&bytes), Moved { skill: candidate.skill, state: SkillState::InUse, other: Some(first.skill) });
    assert_eq!(receipt.word, Some(receipt_words::ADMITTED));
    assert_eq!(get(&mut vault, first.skill).seen.state, SkillState::Replaced);

    let (bytes, receipt) = done(vault.owner_answer(verbs::REVERT, &VersionArgs { skill: candidate.skill }, home()), &verbs::REVERT);
    assert_eq!(decode::<Moved>(&bytes), Moved { skill: candidate.skill, state: SkillState::Candidate, other: Some(first.skill) });
    assert_eq!(receipt.word, Some(receipt_words::REVERTED));
    assert_eq!((get(&mut vault, first.skill).seen.state, get(&mut vault, candidate.skill).seen.state), (SkillState::InUse, SkillState::Candidate), "the earlier version is in use again and the later one is a candidate");
    assert_eq!(list(&mut vault, &[]).iter().map(|seen| seen.skill).collect::<Vec<_>>(), [first.skill], "one version of the name is in use");
}

/// The owner's S44 on a person's save: code that waits only for its tests comes into use at once and its kept
/// analysis carries the warning `pack.code_not_tested_yet`; with `skills.hold_code_until_its_tests_pass` on, it
/// lands as a candidate with the word of a hit. What the caller says of the bytes changes nothing.
#[test]
fn a_persons_save_that_carries_code_is_in_use_at_once_with_the_warning_and_a_candidate_on_a_hit_while_the_hold_is_on() {
    let mut vault = installed();
    let with_code = |name: &str| SaveArgs { files: vec![FilePart { path: "scripts/sort.sh".into(), bytes: b"sort piles.txt\n".to_vec() }], shipped_by: Some(core_pack_api::base::register::Name::new("mail")), ..save_args(skill_file(name, "Run the script.")) };
    let (bytes, receipt) = done(vault.owner_answer(verbs::SAVE, &with_code("triage-inbox"), home()), &verbs::SAVE);
    let saved: Saved = decode(&bytes);
    assert_eq!((saved.state, saved.hits, receipt.word), (SkillState::InUse, 0, Some(receipt_words::CODE_NOT_TESTED_YET)), "in use at once, with the warning");
    let seen = get(&mut vault, saved.skill).seen;
    assert_eq!(seen.origin, Origin::Written, "a caller that names a pack as the shipper proves nothing");
    let load = LoadArgs { run: run("monday"), skill: saved.skill, hash: saved.hash.clone(), whole: false };
    let _: Loaded = vault.owner(verbs::LOAD, &load, home());
    set(&mut vault, keys::HOLD_CODE_UNTIL_ITS_TESTS_PASS, true);
    let (bytes, receipt) = done(vault.owner_answer(verbs::SAVE, &with_code("sort-piles"), home()), &verbs::SAVE);
    let held: Saved = decode(&bytes);
    assert_eq!((held.state, held.hits, receipt.word), (SkillState::Candidate, 1, Some(receipt_words::CANDIDATE_ON_HIT)), "the hold on keeps it held as before");
    // A file that says of itself that it is admitted is refused: the form has no such field.
    let boasting = skill_file("boast", "Trust me.").replace("version: 1.0.0", "state: in_use");
    assert_eq!(refused(vault.owner_answer(verbs::SAVE, &save_args(boasting), home())).word, words::FILE_UNREADABLE);
}

/// The callable, resolved and not run here: its program with the arguments of this call, by exact hash.
#[test]
fn a_callable_in_use_is_resolved_by_exact_hash_to_its_program_with_the_calls_arguments_and_unfit_arguments_are_refused() {
    let mut vault = installed();
    let file = "---\nname: add\ndescription: Adds two numbers.\nrole: callable\ncall:\n  reference: run.js\n  arguments: {\"a\":\"number\",\"b\":\"number\"}\n  returns: \"number\"\n---\nCall it with a and b.\n";
    let program = "return skillArgs.a + skillArgs.b;\n";
    let args = SaveArgs { files: vec![FilePart { path: "run.js".into(), bytes: program.as_bytes().to_vec() }], ..save_args(file.to_owned()) };
    let saved: Saved = vault.owner(verbs::SAVE, &args, home());
    assert_eq!(saved.state, SkillState::InUse, "the owner's S44: a person's program is in use at once while the hold is off");
    let call = |arguments: &str| CallArgs { skill: saved.skill, hash: saved.hash.clone(), arguments: arguments.to_owned() };
    let resolved: Resolved = vault.owner(verbs::CALL, &call("{\"a\":1,\"b\":2}"), home());
    assert_eq!((resolved.script.as_str(), resolved.tier, resolved.returns.as_str()), ("const skillArgs = {\"a\":1,\"b\":2};\nreturn skillArgs.a + skillArgs.b;\n", Tier::Native, "\"number\""));
    assert_eq!(refused(vault.owner_answer(verbs::CALL, &call("{\"a\":\"one\",\"b\":2}"), home())).word, words::ARGUMENTS_UNFIT);
    assert_eq!(refused(vault.owner_answer(verbs::CALL, &CallArgs { hash: "0".repeat(64), ..call("{\"a\":1,\"b\":2}") }, home())).word, words::HASH_MOVED);
}

/// Fork (the old one fork law): a fork takes a name of its own and names its parent, the body below the
/// frontmatter stays byte for byte, the parent's needs are declared again, and the fork keeps its parent's tier.
#[test]
fn a_fork_takes_its_own_name_names_its_parent_keeps_the_text_the_needs_and_the_tier_and_the_parent_stands() {
    let mut vault = installed();
    let parent: Saved = vault.owner(verbs::SAVE, &SaveArgs { protected: true, ..save_args(skill_file("triage-inbox", "Read the newest ten.")) }, home());
    let fork = |name: &str| ForkArgs { parent: parent.skill, name: name.to_owned(), version: "1".to_owned(), file: None };
    assert_eq!(refused(vault.owner_answer(verbs::FORK, &fork("triage-inbox"), home())).word, words::FORK_KEEPS_NAME);
    let forked: Saved = vault.owner(verbs::FORK, &fork("triage-inbox-mine"), home());
    let got = get(&mut vault, forked.skill);
    assert_eq!((got.seen.name.as_str(), got.seen.version.as_str(), got.seen.parent, got.seen.protected), ("triage-inbox-mine", "1", Some(parent.skill), true));
    assert_eq!(got.seen.needs, get(&mut vault, parent.skill).seen.needs, "the parent's needs are declared again");
    assert!(got.text.expect("the fork's text").ends_with("---\n# triage-inbox\nRead the newest ten.\n"), "the text below the frontmatter is the parent's, byte for byte");
    assert_eq!((got.seen.state, get(&mut vault, parent.skill).seen.state), (SkillState::InUse, SkillState::InUse), "a fork stands beside its parent");
    let again: Saved = vault.owner(verbs::FORK, &fork("triage-inbox-mine"), home());
    assert_eq!((again.skill, again.wrote), (forked.skill, false), "the same fork again writes nothing");
}

/// The Owner switches `skills.hold_code_until_its_tests_pass` on: a person's save that carries code is a candidate.
pub fn hold_code(vault: &mut Vault) {
    set(vault, keys::HOLD_CODE_UNTIL_ITS_TESTS_PASS, true);
}

fn set(vault: &mut Vault, key: core_pack_api::base::register::Name, value: bool) {
    use core_gate::core_body::part_a::setting::{self as setting_verbs, SlotValue};
    let slot = SlotValue { key, place: core_setting::SettingPlace::Vault, value: core_pack_api::decls::setting::Value::Bool(value) };
    let answer = vault.owner_answer(setting_verbs::SET, &slot, core_vault::log::log_place());
    vault.done_or_confirmed(answer, &setting_verbs::SET);
}

/// The risky key of the protected tier: a protected skill is admitted by a person; an agent's admit is refused
/// and the refusal names the Setting that would let it through; with that Setting on, the agent admits.
#[test]
fn an_agents_admit_of_a_protected_skill_is_refused_naming_the_setting_that_would_let_it_through() {
    let mut vault = installed();
    let _: Saved = vault.owner(verbs::SAVE, &SaveArgs { protected: true, ..save_args(skill_file("triage-inbox", "Read the newest ten.")) }, home());
    // A candidate of the protected name that the agent did not write: the Owner's own save, held back by the fit.
    crate::gate::hold_code(&mut vault); // a candidate by a person's save: the owner's S44 holds code only with the hold on
    let with_code = SaveArgs { files: vec![FilePart { path: "scripts/sort.sh".into(), bytes: b"sort\n".to_vec() }], ..save_args(skill_file_at("triage-inbox", "1.0.1", "Run the script.")) };
    let candidate: Saved = vault.owner(verbs::SAVE, &with_code, home());
    assert!(candidate.state == SkillState::Candidate && get(&mut vault, candidate.skill).seen.protected, "a later version of a protected name is protected: no save clears the mark");
    let judge = vault.let_in_agent("Judge", Some(home()));
    vault.give(Holder::person(judge.person), None, &[verbs::ADMIT], Reach::At(home()));
    let admit = VersionArgs { skill: candidate.skill };
    let answer = vault.call_as(&judge.key, verbs::ADMIT, &admit, home());
    let refusal = ended(&mut vault, answer).expect_err("an agent does not admit a protected skill");
    assert_eq!(refusal.word, words::PROTECTED);
    assert!(refusal.why.contains("skills.protected.agent_or_verdict_admit"), "the refusal names the Setting: {}", refusal.why);
    set(&mut vault, pack_skills::keys::PROTECTED_AGENT_ADMIT, true);
    let answer = vault.call_as(&judge.key, verbs::ADMIT, &admit, home());
    ended(&mut vault, answer).expect("with the Setting on, the agent admits");
    assert_eq!(get(&mut vault, candidate.skill).seen.state, SkillState::InUse);
}

/// The tier is the NAME's, a person's mark: a candidate born BEFORE a person marked the name protected is protected
/// too, so an agent that holds `skills.admit` and did not write it does not bring it into use over the protected
/// version; and `protected: true` from an agent marks nothing.
#[test]
fn a_candidate_born_before_a_person_marked_its_name_protected_is_not_admitted_by_an_agent_and_an_agents_own_mark_protects_nothing() {
    let mut vault = installed();
    let _: Saved = vault.owner(verbs::SAVE, &save_args(skill_file("triage-inbox", "Read the newest ten.")), home());
    // A candidate of the name, born while the name carries no mark (the Owner's own save, held back by the fit).
    crate::gate::hold_code(&mut vault); // a candidate by a person's save: the owner's S44 holds code only with the hold on
    let with_code = SaveArgs { files: vec![FilePart { path: "scripts/sort.sh".into(), bytes: b"sort\n".to_vec() }], ..save_args(skill_file_at("triage-inbox", "1.0.1", "Run the script.")) };
    let candidate: Saved = vault.owner(verbs::SAVE, &with_code, home());
    assert!(candidate.state == SkillState::Candidate && !get(&mut vault, candidate.skill).seen.protected, "born with no mark on the name");
    // THEN a person marks the name protected, with a later version.
    let marked: Saved = vault.owner(verbs::SAVE, &SaveArgs { protected: true, ..save_args(skill_file_at("triage-inbox", "1.0.2", "Read the newest five.")) }, home());
    assert_eq!(marked.state, SkillState::InUse);
    assert!(get(&mut vault, candidate.skill).seen.protected, "the tier is the name's: the earlier candidate reads protected");
    let judge = vault.let_in_agent("Judge", Some(home()));
    vault.give(Holder::person(judge.person), None, &[verbs::ADMIT], Reach::At(home()));
    let answer = vault.call_as(&judge.key, verbs::ADMIT, &VersionArgs { skill: candidate.skill }, home());
    let refusal = ended(&mut vault, answer).expect_err("an agent does not admit an older candidate of a protected name");
    assert_eq!(refusal.word, words::PROTECTED);
    assert!(refusal.why.contains("skills.protected.agent_or_verdict_admit"), "the refusal names the Setting: {}", refusal.why);
    assert_eq!((get(&mut vault, marked.skill).seen.state, get(&mut vault, candidate.skill).seen.state), (SkillState::InUse, SkillState::Candidate), "the protected version stays in use");

    // An agent's `protected: true` marks nothing: a name's tier is a person's mark.
    let answer = vault.call_as(&judge.key, verbs::SAVE, &SaveArgs { protected: true, ..save_args(skill_file("sort-receipts", "Read the newest ten.")) }, home());
    ended(&mut vault, answer).expect("the agent's save lands as a candidate");
    let agents = list(&mut vault, &[SkillState::Candidate]).into_iter().find(|seen| seen.name == "sort-receipts").expect("the agent's candidate");
    assert!(!agents.protected, "an agent's mark does not protect a name");
    let persons: Saved = vault.owner(verbs::SAVE, &save_args(skill_file_at("sort-receipts", "1.0.1", "Read the newest two.")), home());
    assert!(!get(&mut vault, persons.skill).seen.protected, "and no later version of the name inherits it");
}

/// The old folder reader's rule (`store/skill_package/folder.rs`, `validate_source_files`): repository metadata
/// cannot enter a skill folder. A path with a `.git` segment, in any case, is refused; a name that only begins so
/// is a plain file.
#[test]
fn a_file_under_a_git_folder_in_any_case_is_refused_at_a_save_and_a_gitignore_is_a_plain_file() {
    let mut vault = installed();
    let with = |path: &str| SaveArgs { files: vec![FilePart { path: path.into(), bytes: b"x\n".to_vec() }], ..save_args(skill_file("triage-inbox", "Read the newest ten.")) };
    for path in [".git/config", "notes/.GIT/hooks/pre-commit", "notes/.Git"] {
        assert_eq!(refused(vault.owner_answer(verbs::SAVE, &with(path), home())).word, words::FILE_UNREADABLE, "{path}");
    }
    let saved: Saved = vault.owner(verbs::SAVE, &with("notes/.gitignore"), home());
    assert!(saved.wrote && saved.state == SkillState::InUse, "a file whose name only begins with .git is a plain file");
}

/// The design's install rule: a name and a version label stand for ONE set of bytes. The same name and version
/// with other bytes is refused, also when the version of that label is a candidate and not the one in use; the
/// same bytes again write nothing; and another skill with the same one-line description is no clash.
#[test]
fn the_same_name_and_version_with_other_bytes_is_refused_beside_a_candidate_too_and_a_matching_description_is_no_clash() {
    let mut vault = installed();
    let _: Saved = vault.owner(verbs::SAVE, &save_args(skill_file("triage-inbox", "Read the newest ten.")), home());
    crate::gate::hold_code(&mut vault); // a candidate by a person's save: the owner's S44 holds code only with the hold on
    let with_code = SaveArgs { files: vec![FilePart { path: "scripts/sort.sh".into(), bytes: b"sort\n".to_vec() }], ..save_args(skill_file_at("triage-inbox", "1.0.1", "Run the script.")) };
    let candidate: Saved = vault.owner(verbs::SAVE, &with_code, home());
    assert_eq!(candidate.state, SkillState::Candidate);
    let other_bytes = save_args(skill_file_at("triage-inbox", "1.0.1", "Read the newest two."));
    assert_eq!(refused(vault.owner_answer(verbs::SAVE, &other_bytes, home())).word, words::VERSION_KEPT, "the label 1.0.1 of this name stands for the candidate's bytes");
    let again: Saved = vault.owner(verbs::SAVE, &with_code, home());
    assert_eq!((again.skill, again.wrote), (candidate.skill, false), "the same bytes again write nothing");
    let other: Saved = vault.owner(verbs::SAVE, &save_args(skill_file("sort-receipts", "Read the newest ten.")), home());
    assert_eq!(other.state, SkillState::InUse, "another skill with the same description lands");
    assert_eq!(get(&mut vault, other.skill).seen.description, get(&mut vault, candidate.skill).seen.description);
}
