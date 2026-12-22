//! The entry that fills the context board's port `board.section`, against the REAL board: the forms this pack
//! spells again are the board's own, and the board reaches the entry through the port.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_talk::board_section as spelt;
use pack_talk::{verbs};

const TEST: Purpose = Purpose::new("talk.board_test");

#[test]
fn the_forms_of_the_boards_port_spelt_in_this_pack_are_the_boards_own_byte_for_byte() {
    use pack_context_board::forms as board;
    let key = RowKey::by_id(TABLE_ENTITY, Id::of(TEST, &[b"a row"]));
    let person = Id::of(TEST, &[b"a person"]);
    let theirs = board::SectionRequest { part: board::Part::State, message: Some("the room".into()), budget_tokens: 400, rows_max: 7, after: Some(key.clone()), layout: board::SectionLayoutState { folded: true, keep: vec![key.clone()], who: Some(board::WhoFilter::Actor(person)), status: vec!["complete".into()] } };
    let ours = spelt::SectionRequest { part: spelt::Part::State, message: Some("the room".into()), budget_tokens: 400, rows_max: 7, after: Some(key.clone()), layout: spelt::SectionLayoutState { folded: true, keep: vec![key.clone()], who: Some(spelt::WhoFilter::Actor(person)), status: vec!["complete".into()] } };
    assert_eq!(postcard::to_allocvec(&ours).unwrap(), postcard::to_allocvec(&theirs).unwrap());
    let theirs = board::SectionAnswer {
        rows: vec![board::TypedRow { key: key.clone(), cells: vec![board::Cell { label: "turn".into(), value: board::CellValue::Row(key.clone()) }, board::Cell { label: "by".into(), value: board::CellValue::Person(person) }, board::Cell { label: "at".into(), value: board::CellValue::At(core_pack_api::rows::scope::Moment(9)) }, board::Cell { label: "n".into(), value: board::CellValue::Int(2) }, board::Cell { label: "f".into(), value: board::CellValue::Flag(true) }, board::Cell { label: "t".into(), value: board::CellValue::Text("x".into()) }, board::Cell { label: "w".into(), value: board::CellValue::Word(verbs::READ_TURN) }], verbs: vec![verbs::READ_TURN], pinned: false }],
        total: 3,
        counts: vec![board::Count { label: "complete".into(), count: 3, rows: vec![key.clone()] }],
    };
    let ours = spelt::SectionAnswer {
        rows: vec![spelt::TypedRow { key: key.clone(), cells: vec![spelt::Cell { label: "turn".into(), value: spelt::CellValue::Row(key.clone()) }, spelt::Cell { label: "by".into(), value: spelt::CellValue::Person(person) }, spelt::Cell { label: "at".into(), value: spelt::CellValue::At(core_pack_api::rows::scope::Moment(9)) }, spelt::Cell { label: "n".into(), value: spelt::CellValue::Int(2) }, spelt::Cell { label: "f".into(), value: spelt::CellValue::Flag(true) }, spelt::Cell { label: "t".into(), value: spelt::CellValue::Text("x".into()) }, spelt::Cell { label: "w".into(), value: spelt::CellValue::Word(verbs::READ_TURN) }], verbs: vec![verbs::READ_TURN], pinned: false }],
        total: 3,
        counts: vec![spelt::Count { label: "complete".into(), count: 3, rows: vec![key] }],
    };
    assert_eq!(postcard::to_allocvec(&ours).unwrap(), postcard::to_allocvec(&theirs).unwrap());
    assert_eq!((spelt::PORT, spelt::FILL), (pack_context_board::port::SECTION, pack_context_board::port::FILL));
}
