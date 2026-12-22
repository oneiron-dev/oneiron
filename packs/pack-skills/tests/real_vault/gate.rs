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

fn set(vault: &mut Vault, key: core_pack_api::base::register::Name, value: bool) {
    use core_gate::core_body::part_a::setting::{self as setting_verbs, SlotValue};
    let slot = SlotValue { key, place: core_setting::SettingPlace::Vault, value: core_pack_api::decls::setting::Value::Bool(value) };
    let answer = vault.owner_answer(setting_verbs::SET, &slot, core_vault::log::log_place());
    vault.done_or_confirmed(answer, &setting_verbs::SET);
}
