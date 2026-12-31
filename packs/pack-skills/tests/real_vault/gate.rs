//! The sentences of the gate (brief skills, section 6).

use core_gate::{CallAnswer, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Place;
use pack_skills::forms::{CallArgs, FilePart, ForkArgs, GetArgs, Got, ListArgs, Resolved, SaveArgs, Saved, SkillSeen, SkillState, Tier};
use pack_skills::{body, declaration, keys, verbs, words};
use proofs_host::{Build, Vault, refused};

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
    SaveArgs {
        file,
        files: Vec::new(),
        protected: false,
        shipped_by: None,
        written_from: Vec::new(),
    }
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

#[test]
fn skills_save_records_written_from_and_mark_stale_transitions_when_source_gone() {
    use core_gate::core_body::part_a::memory::DELETE;
    use pack_skills::forms::{Moved, VersionArgs};
    use proofs_host::openings::at;

    let mut vault = installed();
    let source_key = vault.keep_record("Read the newest ten messages first.", home());
    let args = SaveArgs {
        written_from: vec![source_key.clone()],
        ..save_args(skill_file("triage-inbox", "Read the newest ten."))
    };
    let saved: Saved = vault.owner(verbs::SAVE, &args, home());
    assert_eq!(saved.state, SkillState::InUse);
    let version = VersionArgs {
        skill: saved.skill,
        replaced_by: None,
    };
    let live = vault.owner_answer(verbs::MARK_STALE, &version, home());
    assert_eq!(refused(live).word, words::NOT_IN_LIFE);

    // A delete removes the source alone. An erase would take the derived skill with it.
    let delete = vault.owner_frame(DELETE, at(home(), &source_key), home());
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
    use core_pack_api::rows::store::RowKey;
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
    let fork = |name: &str| ForkArgs {
        parent: parent.skill,
        name: name.to_owned(),
        version: "1".to_owned(),
        file: None,
        files: None,
        also: None,
    };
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

pub fn set(vault: &mut Vault, key: core_pack_api::base::register::Name, value: bool) {
    use core_gate::core_body::part_a::setting::{self as setting_verbs, SlotValue};
    let slot = SlotValue { key, place: core_setting::SettingPlace::Vault, value: core_pack_api::decls::setting::Value::Bool(value) };
    let answer = vault.owner_answer(setting_verbs::SET, &slot, core_vault::log::log_place());
    vault.done_or_confirmed(answer, &setting_verbs::SET);
}

// Guards: an agent admit must not replace the protected in-use version.
#[test]
fn an_agents_admit_of_a_protected_skill_is_refused() {
    use core_pack_api::decls::grant::{Holder, Reach};
    use pack_skills::forms::VersionArgs;
    let mut vault = installed();
    let protected: Saved = vault.owner(verbs::SAVE, &SaveArgs { protected: true, ..save_args(skill_file("triage-inbox", "Read the newest ten.")) }, home());
    hold_code(&mut vault);
    set(&mut vault, keys::PROTECTED_AGENT_ADMIT, false);
    let with_code = SaveArgs { files: vec![FilePart { path: "scripts/sort.sh".into(), bytes: b"sort\n".to_vec() }], ..save_args(skill_file_at("triage-inbox", "1.0.1", "Run the script.")) };
    let candidate: Saved = vault.owner(verbs::SAVE, &with_code, home());
    assert!(candidate.state == SkillState::Candidate && get(&mut vault, candidate.skill).seen.protected, "a later version of a protected name is a protected candidate");
    let judge = vault.let_in_agent("Judge", Some(home()));
    vault.give(Holder::person(judge.person), None, &[verbs::ADMIT], Reach::At(home()));
    let answer = vault.call_as(
        &judge.key,
        verbs::ADMIT,
        &VersionArgs {
            skill: candidate.skill,
            replaced_by: None,
        },
        home(),
    );
    let refusal = ended(&mut vault, answer).expect_err("an agent does not admit a protected skill");
    assert_eq!(refusal.word, words::PROTECTED);
    assert!(refusal.why.contains("skills.protected.agent_or_verdict_admit"), "the refusal names the setting: {}", refusal.why);
    assert_eq!((get(&mut vault, protected.skill).seen.state, get(&mut vault, candidate.skill).seen.state), (SkillState::InUse, SkillState::Candidate), "the protected version stays in use");
}

#[test]
fn fork_unchanged_skill_with_metadata_requires_round_trips_without_duplicate_capability() {
    let mut vault = installed();
    let cases = [
        (
            "meta-inline",
            concat!(
                "---\n",
                "name: meta-inline\n",
                "description: Uses inline metadata requires.\n",
                "version: 1.0.0\n",
                "metadata: {\"requires\": {\"bins\": [\"git\"], \"env\": [\"API_KEY\"], ",
                "\"mcp\": [\"github\"]}}\n",
                "---\n",
                "Body inline.\n",
            ),
        ),
        (
            "meta-yaml",
            concat!(
                "---\n",
                "name: meta-yaml\n",
                "description: Uses nested metadata requires plus flat bin.\n",
                "version: 1.0.0\n",
                "requires-bins: [\"jq\"]\n",
                "metadata:\n",
                "  requires:\n",
                "    bins: git\n",
                "    anyBins: [\"curl\", \"wget\"]\n",
                "    env: [\"TOKEN\"]\n",
                "    mcp: [\"srv\"]\n",
                "---\n",
                "Body yaml.\n",
            ),
        ),
        (
            "meta-vendor",
            concat!(
                "---\n",
                "name: meta-vendor\n",
                "description: Uses vendor metadata requires.\n",
                "version: 1.0.0\n",
                "metadata:\n",
                "  openclaw: {\"requires\": {\"bins\": [\"rg\"], \"env\": [\"OPENCLAW_KEY\"], ",
                "\"mcp\": [\"tools\"]}}\n",
                "---\n",
                "Body vendor.\n",
            ),
        ),
    ];
    for (name, source) in cases {
        let parent: Saved = vault.owner(verbs::SAVE, &save_args(source.to_owned()), home());
        let parent_got = get(&mut vault, parent.skill);
        let fork_args = ForkArgs {
            parent: parent.skill,
            name: format!("{name}-fork"),
            version: "2.0.0".to_owned(),
            file: None,
            files: None,
            also: None,
        };
        let forked: Saved = vault.owner(verbs::FORK, &fork_args, home());
        let forked_got = get(&mut vault, forked.skill);
        assert_eq!(
            forked_got.seen.needs,
            parent_got.seen.needs,
            "{name}: needs preserved across unchanged fork"
        );
        let expected = pack_skills::skill_file::read_skill_file(source)
            .expect("source SKILL.md reads");
        let fork_text = forked_got.text.as_deref().expect("fork text");
        let parsed = pack_skills::skill_file::read_skill_file(fork_text)
            .expect("forked SKILL.md must round-trip without duplicate capability");
        assert_eq!(
            parsed.needs,
            expected.needs,
            "{name}: reparsed fork matches parent needs"
        );
    }
}
