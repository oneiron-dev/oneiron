//! The entry that fills the context board's port `board.section`, against the REAL board: the board builds a
//! frame, calls this pack's entry through the port, and the section is read in the frame the caller is handed.

use crate::gate::{TEST, home, save_args, skill_file};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_context_board::forms::{BuildArgs, Frame, Part};
use pack_skills::board_section as spelt;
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

/// The forms this pack spells again are the board's own, byte for byte: one request and one answer.
#[test]
fn the_forms_of_the_boards_port_spelt_in_this_pack_are_the_boards_own_byte_for_byte() {
    use pack_context_board::forms as board;
    let key = RowKey::by_id(TABLE_ENTITY, Id::of(TEST, &[b"a row"]));
    let theirs = board::SectionRequest { part: board::Part::Query, message: Some("seeds".into()), budget_tokens: 400, rows_max: 7, after: Some(key.clone()), layout: board::SectionLayoutState { folded: true, keep: vec![key.clone()], who: Some(board::WhoFilter::Class(board::ActorClass::Agent)), status: vec!["in_use".into()] } };
    let ours = spelt::SectionRequest { part: spelt::Part::Query, message: Some("seeds".into()), budget_tokens: 400, rows_max: 7, after: Some(key.clone()), layout: spelt::SectionLayoutState { folded: true, keep: vec![key.clone()], who: Some(spelt::WhoFilter::Class(spelt::ActorClass::Agent)), status: vec!["in_use".into()] } };
    assert_eq!(postcard::to_allocvec(&ours).unwrap(), postcard::to_allocvec(&theirs).unwrap());
    let cells = |text: &str| (text.to_owned(), 7i64, true, key.clone(), Id::of(TEST, &[b"a person"]), verbs::GET);
    let (text, int, flag, row, person, word) = cells("a skill");
    let theirs = board::SectionAnswer {
        rows: vec![board::TypedRow { key: key.clone(), cells: vec![board::Cell { label: "skill".into(), value: board::CellValue::Text(text.clone()) }, board::Cell { label: "n".into(), value: board::CellValue::Int(int) }, board::Cell { label: "f".into(), value: board::CellValue::Flag(flag) }, board::Cell { label: "r".into(), value: board::CellValue::Row(row.clone()) }, board::Cell { label: "p".into(), value: board::CellValue::Person(person) }, board::Cell { label: "w".into(), value: board::CellValue::Word(word.clone()) }], verbs: vec![verbs::GET, verbs::LOAD], pinned: true }],
        total: 3,
        counts: vec![board::Count { label: "in_use".into(), count: 3, rows: vec![key.clone()] }],
    };
    let ours = spelt::SectionAnswer {
        rows: vec![spelt::TypedRow { key: key.clone(), cells: vec![spelt::Cell { label: "skill".into(), value: spelt::CellValue::Text(text) }, spelt::Cell { label: "n".into(), value: spelt::CellValue::Int(int) }, spelt::Cell { label: "f".into(), value: spelt::CellValue::Flag(flag) }, spelt::Cell { label: "r".into(), value: spelt::CellValue::Row(row) }, spelt::Cell { label: "p".into(), value: spelt::CellValue::Person(person) }, spelt::Cell { label: "w".into(), value: spelt::CellValue::Word(word) }], verbs: vec![verbs::GET, verbs::LOAD], pinned: true }],
        total: 3,
        counts: vec![spelt::Count { label: "in_use".into(), count: 3, rows: vec![key] }],
    };
    assert_eq!(postcard::to_allocvec(&ours).unwrap(), postcard::to_allocvec(&theirs).unwrap());
    assert_eq!((spelt::PORT, spelt::FILL), (pack_context_board::port::SECTION, pack_context_board::port::FILL));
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
