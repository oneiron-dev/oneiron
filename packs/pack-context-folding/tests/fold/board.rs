//! The port `board.section` of the LANDED context board, filled by this pack, and the board's forms this pack
//! spells again, compared byte for byte with the board's own crate.

use crate::set_up::{run};
use core_pack_api::rows::store::RowKey;
use pack_context_board::forms as board;
use pack_context_folding::forms::board_forms as ours;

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
