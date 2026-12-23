//! The entry that fills the context board's port `board.section`, against the REAL board: the board builds a
//! frame, calls this pack's entry through the port, and the section is read in the frame the caller is handed.

use crate::gate::{TEST, home, save_args, skill_file};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_context_board::forms::{BuildArgs, Frame, Part};
use pack_skills::board_section::{FILL, PORT};
use pack_skills::forms::Saved;
use pack_skills::{PACK, body, declaration, verbs};
use proofs_host::{Build, Vault};

fn with_the_board() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(pack_context_board::declaration(), pack_context_board::body()).with_pack(declaration(), body()));
    vault.install(&pack_context_board::declaration());
    vault.install(&declaration());
    vault
}

fn step(name: &str, part: Part, message: Option<&str>) -> BuildArgs {
    BuildArgs { run: Id::of(TEST, &[b"a run"]), step: Id::of(TEST, &[b"step", name.as_bytes()]), turn: None, part, message: message.map(str::to_owned), budget_tokens: None, base: None, filler: Some(PACK) }
}

/// The port this pack fills and its operation are the board's own, by name.
#[test]
fn the_port_this_pack_fills_and_its_operation_are_the_boards_own_names() {
    assert_eq!((PORT, FILL), (pack_context_board::port::SECTION, pack_context_board::port::FILL));
}

/// The board section of found skills: the real board builds the query part of a frame for a turn's message, and
/// the section `skills` shows the skill in use that the message finds, by its row; a candidate and a skill the
/// message does not find are not shown; the state part holds no section of skills.
#[test]
fn the_real_board_builds_a_frame_whose_skills_section_shows_the_skill_in_use_that_the_turns_message_finds() {
    let mut vault = with_the_board();
    let found: Saved = vault.owner(verbs::SAVE, &save_args(skill_file("plant-seeds", "Sow the seeds in March.")), home());
    // The core's search finds a row by any word it shares with the message: this one shares none in its name and
    // its text (and the pack's own bookkeeping of a version is no word the search meets).
    let _other: Saved = vault.owner(verbs::SAVE, &save_args(skill_file("triage-inbox", "Read ten.")), home());
    crate::gate::hold_code(&mut vault); // a candidate by a person's save: the owner's S44 holds code only with the hold on
    let with_code = pack_skills::forms::SaveArgs { files: vec![pack_skills::forms::FilePart { path: "scripts/sow.sh".into(), bytes: b"sow\n".to_vec() }], ..save_args(skill_file("order-seeds", "Order the seeds in January.")) };
    let candidate: Saved = vault.owner(verbs::SAVE, &with_code, home());
    assert_eq!(candidate.state, pack_skills::forms::SkillState::Candidate);

    let frame: Frame = vault.owner(pack_context_board::verbs::FRAME_BUILD, &step("one", Part::Query, Some("what about the seeds?")), home());
    let section = frame.sections.iter().find(|section| section.key == "skills").unwrap_or_else(|| panic!("the frame holds the section of skills: {:?}", frame.sections.iter().map(|s| &s.key).collect::<Vec<_>>()));
    assert_eq!((section.part, section.total), (Part::Query, 1), "one skill in use is found by the message");
    let rows: Vec<RowKey> = section.lines.iter().filter_map(|line| line.row.clone()).collect();
    assert_eq!(rows, [RowKey::by_id(TABLE_ENTITY, found.skill)], "the line is about the version's own row, read again by the board");
    let text = frame.query_text.clone().unwrap_or_default();
    assert!(text.contains("plant-seeds") && !text.contains("order-seeds") && !text.contains("triage-inbox"), "the found skill in use, and no other: {text}");
    assert!(text.contains("skill=\"plant-seeds: Sorts new mail into three piles.\"") && text.contains("verbs=skills.get,skills.load"), "the one line of the skill as quoted data, and the verbs its row offers: {text}");

    let state: Frame = vault.owner(pack_context_board::verbs::FRAME_BUILD, &step("two", Part::State, None), home());
    assert!(state.sections.iter().all(|section| section.key != "skills"), "the section rides the query part");
}
