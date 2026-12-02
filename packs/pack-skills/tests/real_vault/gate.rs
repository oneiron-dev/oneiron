//! The sentences of the gate (brief skills, section 6).

use core_gate::{CallAnswer, ReceiptEnd};
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::scope::Place;
use pack_skills::forms::{CallArgs, FilePart, ForkArgs, GetArgs, Got, ListArgs, LoadArgs, LoadSeen, Loaded, LoadsArgs, Moved, Origin, Resolved, SaveArgs, Saved, SkillSeen, SkillState, Tier, VersionArgs};
use pack_skills::{body, declaration, receipt_words, verbs, words};
use proofs_host::{Build, Vault, decode, done, refused};

pub const TEST: Purpose = Purpose::new("pack_skills.tests");

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"a workshop"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another workshop"]))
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
    let answer = vault.call_as(&scout.key, verbs::SAVE, &same, home());
    let agents_receipt = match &answer {
        CallAnswer::Done { receipt, .. } | CallAnswer::Held { receipt, .. } => receipt.clone(),
        other => panic!("the agent's save is taken: {other:?}"),
    };
    ended(&mut vault, answer).expect("the agent's save lands once a person confirmed it");
    let candidates = list(&mut vault, &[SkillState::Candidate]);
    assert_eq!(candidates.len(), 1, "the same save by an agent is a candidate: {candidates:?}");
    let agent: Id = scout.person.into();
    assert_eq!((candidates[0].name.as_str(), candidates[0].writer, candidates[0].origin.clone()), ("sort-receipts", agent, Origin::Written));
    assert_eq!(agents_receipt.actor.id, agent, "the receipt of the agent's save names the agent");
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

/// The fit step's own hit, with no hub: a save that carries code lands as a candidate with the word of a hit,
/// and what the caller says of the bytes changes nothing. (Sentence 9 itself needs bytes taken from a hub.)
#[test]
fn a_save_that_carries_code_lands_as_a_candidate_with_the_word_of_a_hit_whatever_the_sender_says_of_it() {
    let mut vault = installed();
    let with_code = SaveArgs { files: vec![FilePart { path: "scripts/sort.sh".into(), bytes: b"sort piles.txt\n".to_vec() }], shipped_by: Some(core_pack_api::base::register::Name::new("mail")), ..save_args(skill_file("triage-inbox", "Run the script.")) };
    let (bytes, receipt) = done(vault.owner_answer(verbs::SAVE, &with_code, home()), &verbs::SAVE);
    let saved: Saved = decode(&bytes);
    assert_eq!((saved.state, saved.hits, receipt.word), (SkillState::Candidate, 1, Some(receipt_words::CANDIDATE_ON_HIT)));
    assert_eq!(get(&mut vault, saved.skill).seen.origin, Origin::Written, "a caller that names a pack as the shipper proves nothing");
    assert!(list(&mut vault, &[]).is_empty(), "a candidate is not in use");
    let load = LoadArgs { run: run("monday"), skill: saved.skill, hash: saved.hash.clone(), whole: false };
    assert_eq!(refused(vault.owner_answer(verbs::LOAD, &load, home())).word, words::NOT_IN_USE, "and it does not load");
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
    assert_eq!(saved.state, SkillState::Candidate, "code waits while skills.fit.code_lands_in_use is off");
    let call = |arguments: &str| CallArgs { skill: saved.skill, hash: saved.hash.clone(), arguments: arguments.to_owned() };
    assert_eq!(refused(vault.owner_answer(verbs::CALL, &call("{\"a\":1,\"b\":2}"), home())).word, words::NOT_IN_USE);
    let _: Moved = vault.owner(verbs::ADMIT, &VersionArgs { skill: saved.skill }, home());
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
