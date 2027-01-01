//! The sentences of the gate (brief skills, section 6).

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordBody, TABLE_ENTITY};
use core_pack_api::rows::store::{Row, RowKey};
use core_pack_api::rows::scope::Place;
use pack_skills::forms::*;
use pack_skills::{body, declaration, keys, verbs, words};
use proofs_host::{Build, Vault, refused};

pub const TEST: Purpose = Purpose::new("pack_skills.tests");

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"a workshop"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another workshop"]))
}

pub fn load_record(row: &Row) -> LoadSeen {
    let record = row.read::<RecordBody>().expect("load Record");
    let bytes = core_pack_api::base::hex::decode_vec(&record.fields["load"]).unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

pub fn run(name: &str) -> Id {
    Id::of(TEST, &[b"run", name.as_bytes()])
}

pub fn installed() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

pub fn skill_file(name: &str, body: &str) -> String {
    skill_file_at(name, "1.0.0", body)
}

pub fn skill_file_at(name: &str, version: &str, body: &str) -> String {
    format!("---\nname: {name}\ndescription: Sorts new mail into three piles.\nversion: {version}\nallowed-tools: [\"mail.message.list\"]\n---\n# {name}\n{body}\n")
}

pub fn save_args(file: String) -> SaveArgs {
    SaveArgs { file, ..Default::default() }
}

pub fn save_text(vault: &mut Vault, name: &str, text: &str) -> Saved {
    vault.owner(verbs::SAVE, &save_args(skill_file(name, text)), home())
}

pub fn part(path: &str, bytes: &[u8]) -> FilePart {
    FilePart {
        path: path.into(),
        bytes: bytes.to_vec(),
    }
}

pub fn trial_args(campaign: Id, skill: &Saved, case: RowKey, output: RowKey) -> RecordOutputArgs {
    RecordOutputArgs {
        campaign,
        skill: skill.skill,
        case,
        output,
        measures: Vec::new(),
    }
}

pub fn key(saved: &Saved) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, saved.skill)
}

pub fn version(skill: Id) -> VersionArgs {
    VersionArgs { skill, replaced_by: None }
}

pub fn fork(parent: &Saved, also: Option<&Saved>, name: &str) -> ForkArgs {
    ForkArgs {
        parent: parent.skill,
        name: name.into(),
        version: "1".into(),
        file: None,
        files: None,
        also: also.map(|one| one.skill),
    }
}

pub fn admit(v: &mut Vault, saved: &Saved) {
    assert_eq!(saved.state, SkillState::Candidate);
    let moved: Moved = v.owner(verbs::ADMIT, &version(saved.skill), home());
    assert_eq!(moved.state, SkillState::InUse);
}

pub fn add_numbers(name: &str) -> SaveArgs {
    let file = format!("---\nname: {name}\ndescription: Adds two numbers.\nrole: callable\ncall:\n  reference: run.js\n  arguments: {{\"a\":\"number\",\"b\":\"number\"}}\n  returns: \"number\"\n---\nCall it with a and b.\n");
    let program = part("run.js", b"return skillArgs.a + skillArgs.b;\n");
    SaveArgs { files: vec![program], ..save_args(file) }
}

pub fn call(saved: &Saved, arguments: &str) -> CallArgs {
    CallArgs { skill: saved.skill, hash: saved.hash.clone(), arguments: arguments.into() }
}

pub fn list(vault: &mut Vault, states: &[SkillState]) -> Vec<SkillSeen> {
    vault.owner(verbs::LIST, &ListArgs { name: None, states: states.to_vec(), count: None }, home())
}

pub fn load(saved: &Saved, day: &str) -> LoadArgs {
    LoadArgs {
        skill: saved.skill,
        hash: saved.hash.clone(),
        run: run(day),
        whole: true,
    }
}

pub fn whole_read(skill: Id) -> GetArgs {
    GetArgs { skill, text: true }
}

pub fn get(vault: &mut Vault, skill: Id) -> Got {
    vault.owner(verbs::GET, &whole_read(skill), home())
}

#[test]
fn skills_save_records_written_from_and_mark_stale_transitions_when_source_gone() {
    use core_gate::core_body::part_a::memory::DELETE;

    let mut vault = installed();
    let source_key = vault.keep_record("Read the newest ten messages first.", home());
    let args = SaveArgs {
        written_from: vec![source_key.clone()],
        ..save_args(skill_file("triage-inbox", "Read the newest ten."))
    };
    let saved: Saved = vault.owner(verbs::SAVE, &args, home());
    assert_eq!(saved.state, SkillState::InUse);
    let version = version(saved.skill);
    let live = vault.owner_answer(verbs::MARK_STALE, &version, home());
    assert_eq!(refused(live).word, words::NOT_IN_LIFE);

    // A delete removes the source alone. An erase would take the derived skill with it.
    let delete = vault.call_at(None, DELETE, &source_key, home());
    vault.done_or_confirmed(delete, &DELETE);
    let stale: Moved = vault.owner(verbs::MARK_STALE, &version, home());
    assert_eq!(stale.state, SkillState::Stale);
    assert_eq!(get(&mut vault, saved.skill).seen.state, SkillState::Stale);

    let restored: Moved = vault.owner(verbs::RESTORE, &version, home());
    assert_eq!(restored.state, saved.state);
    assert_eq!(get(&mut vault, saved.skill).seen.state, saved.state);
    let accepted = vault.owner_answer(verbs::MARK_STALE, &version, home());
    assert_eq!(refused(accepted).word, words::NOT_IN_LIFE);
}

#[test]
fn skills_save_bounds_sources_before_deduplication_and_refuses_empty_keys() {
    use core_pack_api::rows::memory::TABLE_RECORD;
    use pack_skills::forms::SAVE_SOURCES_AT_MOST;

    let mut vault = installed();
    let mut args = save_args(skill_file("sort-receipts", "Sort by date."));
    args.written_from = vec![RowKey::new(TABLE_RECORD, Vec::new())];
    let empty = vault.owner_answer(verbs::SAVE, &args, home());
    assert_eq!(refused(empty).word, words::INPUT_UNREADABLE);

    let source = vault.keep_record("Sort the receipts by date.", home());
    args.written_from = vec![source; SAVE_SOURCES_AT_MOST + 1];
    let too_many = vault.owner_answer(verbs::SAVE, &args, home());
    assert_eq!(refused(too_many).word, words::PAST_CEILING);

    args.written_from.pop().unwrap();
    let saved: Saved = vault.owner(verbs::SAVE, &args, home());
    assert!(saved.wrote);
}

#[test]
fn a_callable_in_use_is_resolved_by_exact_hash_to_its_program_with_the_calls_arguments_and_unfit_arguments_are_refused() {
    let mut vault = installed();
    let saved: Saved = vault.owner(verbs::SAVE, &add_numbers("add"), home());
    assert_eq!(saved.state, SkillState::InUse);
    let call = |arguments: &str| call(&saved, arguments);
    let resolved: Resolved = vault.owner(verbs::CALL, &call("{\"a\":1,\"b\":2}"), home());
    assert_eq!((resolved.script.as_str(), resolved.tier, resolved.returns.as_str()), ("const skillArgs = {\"a\":1,\"b\":2};\nreturn skillArgs.a + skillArgs.b;\n", Tier::Native, "\"number\""));
    assert_eq!(refused(vault.owner_answer(verbs::CALL, &call("{\"a\":\"one\",\"b\":2}"), home())).word, words::ARGUMENTS_UNFIT);
    assert_eq!(refused(vault.owner_answer(verbs::CALL, &CallArgs { hash: "0".repeat(64), ..call("{\"a\":1,\"b\":2}") }, home())).word, words::HASH_MOVED);
}

#[test]
fn a_fork_takes_its_own_name_names_its_parent_keeps_the_text_the_needs_and_the_tier_and_the_parent_stands() {
    let mut vault = installed();
    let parent: Saved = vault.owner(verbs::SAVE, &SaveArgs { protected: true, ..save_args(skill_file("triage-inbox", "Read the newest ten.")) }, home());
    let fork = |name: &str| fork(&parent, None, name);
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

pub fn hold_code(vault: &mut Vault) {
    vault.put_setting(keys::HOLD_CODE_UNTIL_ITS_TESTS_PASS, Value::Bool(true));
}

// Guards: an agent admit must not replace the protected in-use version.
#[test]
fn an_agents_admit_of_a_protected_skill_is_refused() {
    use core_pack_api::decls::grant::{Holder, Reach};
    let mut vault = installed();
    let protected: Saved = vault.owner(verbs::SAVE, &SaveArgs { protected: true, ..save_args(skill_file("triage-inbox", "Read the newest ten.")) }, home());
    hold_code(&mut vault);
    vault.put_setting(keys::PROTECTED_AGENT_ADMIT, Value::Bool(false));
    let with_code = SaveArgs { files: vec![FilePart { path: "scripts/sort.sh".into(), bytes: b"sort\n".to_vec() }], ..save_args(skill_file_at("triage-inbox", "1.0.1", "Run the script.")) };
    let candidate: Saved = vault.owner(verbs::SAVE, &with_code, home());
    assert!(candidate.state == SkillState::Candidate && get(&mut vault, candidate.skill).seen.protected, "a later version of a protected name is a protected candidate");
    let judge = vault.let_in_agent("Judge", Some(home()));
    vault.give(Holder::person(judge.person), None, &[verbs::ADMIT], Reach::At(home()));
    let answer = vault.call_as(&judge.key, verbs::ADMIT, &version(candidate.skill), home());
    let (refusal, _) = vault.settled(answer).expect_err("no protected admit by agent");
    assert_eq!(refusal.word, words::PROTECTED);
    assert!(refusal.why.contains("skills.protected.agent_or_verdict_admit"), "the refusal names the setting: {}", refusal.why);
    assert_eq!((get(&mut vault, protected.skill).seen.state, get(&mut vault, candidate.skill).seen.state), (SkillState::InUse, SkillState::Candidate), "the protected version stays in use");
}

#[test]
fn fork_unchanged_skill_with_metadata_requires_round_trips_without_duplicate_capability() {
    let mut vault = installed();
    let cases = [
        ("meta-inline", r#"metadata: {"requires":{"bins":["git"],"env":["API_KEY"],"mcp":["github"]}}"#),
        ("meta-yaml", r#"requires-bins: ["jq"]
metadata:
  requires:
    bins: git
    anyBins: ["curl", "wget"]
    env: ["TOKEN"]
    mcp: ["srv"]"#),
        ("meta-vendor", r#"metadata:
  openclaw: {"requires":{"bins":["rg"],"env":["OPENCLAW_KEY"],"mcp":["tools"]}}"#),
    ];
    for (name, metadata) in cases {
        let source = format!("---\nname: {name}\ndescription: Sort mail.\nversion: 1.0.0\n{metadata}\n---\nSort.\n");
        let expected = pack_skills::skill_file::read_skill_file(&source).unwrap().needs;
        let parent: Saved = vault.owner(verbs::SAVE, &save_args(source), home());
        let mut args = fork(&parent, None, &format!("{name}-fork"));
        args.version = "2.0.0".into();
        let forked: Saved = vault.owner(verbs::FORK, &args, home());
        let got = get(&mut vault, forked.skill);
        assert_eq!(got.seen.needs, get(&mut vault, parent.skill).seen.needs, "{name}");
        let parsed = pack_skills::skill_file::read_skill_file(&got.text.unwrap()).unwrap();
        assert_eq!(parsed.needs, expected, "{name}");
    }
}
