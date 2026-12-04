//! The port `board.section` of the LANDED context board, filled by this pack, and the board's forms this pack
//! spells again, compared byte for byte with the board's own crate.

use crate::set_up::{home, log, mark, marked, run, vault};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::store::RowKey;
use pack_context_board::forms as board;
use pack_context_folding::forms::board_forms as ours;

#[test]
fn a_frame_built_with_the_filler_fold_shows_the_readers_pending_marks_by_handle_and_no_note() {
    let mut vault = vault();
    let turns = log(&mut vault, &["read the seed catalogue", "console of the soil test", "plan the beds"], home());
    let note = "the heirloom bed note stays out of the frame";
    let m = marked(&mut vault, &mark(&turns, 0, 1, None, note, 2), home());
    let step = Id::of(Purpose::new("fold.real_vault_test"), &[b"step one"]);
    let args = board::BuildArgs { run: run(), step, turn: None, part: board::Part::State, message: None, budget_tokens: None, base: None, filler: Some(pack_context_folding::PACK) };
    let frame: board::Frame = vault.owner(pack_context_board::verbs::FRAME_BUILD, &args, home());
    let lines: Vec<&str> = frame.sections.iter().flat_map(|section| section.lines.iter().map(|line| line.text.as_str())).collect();
    assert!(lines.iter().any(|line| line.contains(&format!("f{}", m.fold)) && line.contains("t0–t1")), "the section names the mark by handle and span: {lines:?}");
    assert!(!frame.state_text.contains(note), "no note and no summary text reaches the frame");
}

#[test]
fn the_board_forms_this_pack_spells_again_read_the_bytes_of_the_boards_own_crate() {
    let key = RowKey::new(pack_context_folding::kinds::STUB, b"a key".to_vec());
    let request = board::SectionRequest { part: board::Part::Query, message: Some("seeds?".into()), budget_tokens: 7, rows_max: 3, after: Some(key.clone()), layout: board::SectionLayoutState { folded: true, keep: vec![key.clone()], who: Some(board::WhoFilter::Class(board::ActorClass::Agent)), status: vec!["pending".into()] } };
    let read: ours::SectionRequest = postcard::from_bytes(&postcard::to_allocvec(&request).unwrap()).expect("our request reads the board's bytes");
    assert_eq!(postcard::to_allocvec(&read).unwrap(), postcard::to_allocvec(&request).unwrap());
    let answer = ours::SectionAnswer { rows: vec![ours::TypedRow { key: key.clone(), cells: vec![ours::Cell { label: "fold".into(), value: ours::CellValue::Text("f1".into()) }], verbs: Vec::new(), pinned: false }], total: 1, counts: vec![ours::Count { label: "pending".into(), count: 1, rows: Vec::new() }] };
    let theirs: board::SectionAnswer = postcard::from_bytes(&postcard::to_allocvec(&answer).unwrap()).expect("the board reads our answer");
    assert_eq!(postcard::to_allocvec(&theirs).unwrap(), postcard::to_allocvec(&answer).unwrap());
    let fold = ours::FoldArgs { reader: Some(run()), run: run(), turns: vec![key] };
    let theirs: board::FoldArgs = postcard::from_bytes(&postcard::to_allocvec(&fold).unwrap()).expect("the board reads our fold");
    assert_eq!(postcard::to_allocvec(&theirs).unwrap(), postcard::to_allocvec(&fold).unwrap());
}
