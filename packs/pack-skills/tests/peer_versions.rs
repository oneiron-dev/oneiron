//! A person can edit the shipped workflow without losing the original instructions.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use pack_skills::fork_identity::instruction_body;
use pack_skills::forms::{GetArgs, Got, Role, SaveArgs, Saved, SkillState};
use pack_skills::skill_file::{FileRole, read_skill_file};
use pack_skills::{body, content_hash, declaration, verbs};
use proofs_host::{Build, Vault};

const PEER: &str = include_str!("../../pack-work-planning/skills/team-peer/SKILL.md");

#[test]
fn peer_is_a_content_named_board_workflow() {
    let file = read_skill_file(PEER).unwrap();
    assert_eq!(file.name, "team-peer");
    assert_eq!(file.role, FileRole::Workflow);
    assert_eq!(file.description, "near-identical local jobs at small width");
    assert_eq!(file.version, None);

    let instructions = instruction_body(PEER).unwrap();
    let rule = "No member leads another. Coordinate only on this shared task board.";
    assert!(instructions.lines().any(|line| line == rule));
    for verb in [
        "tasks.list",
        "tasks.get",
        "tasks.take",
        "tasks.finish",
        "tasks.give_back",
    ] {
        assert!(instructions.contains(verb), "missing board verb {verb}");
    }
}

#[test]
fn a_persons_edit_replaces_but_preserves_the_shipped_text() {
    let skills = declaration();
    core_pack::validate(&skills).unwrap();
    let mut vault = Vault::open(Build::default().with_pack(skills.clone(), body()));
    vault.install(&skills);
    let place = Place::whole_world(Id::of(Purpose::new("pack_skills.tests"), &[b"peer"]));

    let edited = format!("{PEER}\nInclude the batch id in each result.\n");
    let [first, second] = [PEER, edited.as_str()].map(|text| {
        let args = SaveArgs {
            file: text.to_owned(),
            ..SaveArgs::default()
        };
        let saved: Saved = vault.owner(verbs::SAVE, &args, place);
        assert!(saved.wrote);
        assert_eq!(saved.state, SkillState::InUse);
        assert_eq!(saved.hash, content_hash(text, &[]));
        saved
    });
    assert_ne!(first.skill, second.skill);
    assert_ne!(first.hash, second.hash);

    for (saved, state, text) in [
        (first, SkillState::Replaced, PEER),
        (second, SkillState::InUse, edited.as_str()),
    ] {
        let args = GetArgs {
            skill: saved.skill,
            text: true,
        };
        let got: Got = vault.owner(verbs::GET, &args, place);
        assert_eq!(got.seen.skill, saved.skill);
        assert_eq!(got.seen.hash, saved.hash);
        assert_eq!(got.seen.name, "team-peer");
        assert_eq!(got.seen.role, Role::Workflow);
        assert_eq!(got.seen.state, state);
        assert!(!got.seen.protected);
        assert_eq!(got.text.as_deref(), Some(text));
    }
}
