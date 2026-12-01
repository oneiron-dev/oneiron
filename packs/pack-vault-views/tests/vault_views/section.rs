//! The filler of `board.section` through the Gate: the reader's slice as typed rows, called as the board calls.

use crate::*;
use pack_vault_views::forms::{ActorClass, Cell, CellValue, Count, Part, SectionAnswer, SectionLayoutState, SectionRequest, TypedRow, WhoFilter};
use core_pack_api::rows::scope::Moment;

fn request(part: Part) -> SectionRequest {
    SectionRequest { part, message: None, budget_tokens: 1_000, rows_max: 16, after: None, layout: SectionLayoutState::default() }
}

/// The section holds the reader's own items as typed rows keyed by the item (a row the board's view gives through
/// the reader rule), the query part answers none, and a reader the item does not name gets an empty section.
#[test]
fn the_board_section_answers_the_readers_own_items_as_typed_rows_and_nothing_to_a_reader_they_do_not_name() {
    let mut v = vault();
    let owner: Id = v.owner_person().into();
    let about = note(&mut v, "the seed order", home());
    let item = add(&mut v, &add_args(&about, b"e1", "a note was written", vec![owner]), home()).item;

    let answer: SectionAnswer = v.owner(crate::board_caller::ASK, &request(Part::State), home());
    assert_eq!((answer.total, answer.rows.len()), (1, 1));
    assert_eq!(answer.rows[0].key, item);
    assert!(answer.rows[0].cells.iter().any(|c| c.label == "line" && c.value == CellValue::Text("a note was written".into())));
    assert_eq!(answer.counts[0].rows, vec![item], "an unseen item is counted as needing attention");

    let query: SectionAnswer = v.owner(crate::board_caller::ASK, &request(Part::Query), home());
    assert_eq!((query.total, query.rows.len()), (0, 0), "the section rides the state part");

    let ben = v.let_in("Ben", Some(home()));
    let theirs: SectionAnswer = outcome(v.call_as(&ben.key, crate::board_caller::ASK, &request(Part::State), home())).expect("a member asks the board");
    assert_eq!((theirs.total, theirs.rows.len()), (0, 0), "an item that names the owner alone is not in Ben's section");
}

/// The port's two forms against the bytes the board's published names give (postcard, the fields in the order
/// written there, an enum's variants numbered from 0 in the order written): one request and one answer, written
/// out here byte by byte from that page, not from this crate's types. The same comparison with the board's own
/// crate is owed when it has landed (`NOTES.md`).
#[test]
fn the_request_and_the_answer_of_the_boards_section_are_the_published_bytes() {
    let key = RowKey::new(Name::new("views.activity_item"), vec![1, 2]);
    // A row key: its table's name (length, text), then its key (length, bytes).
    let key_bytes: Vec<u8> = [&[19u8][..], b"views.activity_item", &[2, 1, 2]].concat();

    let request = SectionRequest {
        part: Part::Query,
        message: Some("hi".into()),
        budget_tokens: 1_200,
        rows_max: 16,
        after: Some(key.clone()),
        layout: SectionLayoutState { folded: true, keep: vec![key.clone()], who: Some(WhoFilter::Class(ActorClass::Agent)), status: vec!["new".into()] },
    };
    let published: Vec<u8> = [
        &[1u8][..],              // 1. part: Query, the second of `Part { State, Query }`
        &[1, 2], b"hi",          // 2. message: Some, two bytes
        &[0xB0, 0x09],           // 3. budget_tokens: 1200
        &[16],                   // 4. rows_max
        &[1], &key_bytes,        // 5. after: Some(key)
        &[1],                    // 6.1 layout.folded
        &[1], &key_bytes,        // 6.2 layout.keep: one key
        &[1, 2, 1],              // 6.3 layout.who: Some, `Class` the third of four, `Agent` the second of three
        &[1, 3], b"new",         // 6.4 layout.status: one token
    ]
    .concat();
    assert_eq!(postcard::to_allocvec(&request).expect("plain data"), published, "the request, byte for byte");
    assert_eq!(postcard::from_bytes::<SectionRequest>(&published).expect("the published request reads"), request);

    let answer = SectionAnswer {
        rows: vec![TypedRow {
            key: key.clone(),
            cells: vec![Cell { label: "at".into(), value: CellValue::At(Moment(7)) }, Cell { label: "line".into(), value: CellValue::Text("x".into()) }],
            verbs: vec![verbs::MARK],
            pinned: false,
        }],
        total: 3,
        counts: vec![Count { label: "new".into(), count: 2, rows: vec![key] }],
    };
    let published: Vec<u8> = [
        &[1u8][..], &key_bytes,  // 1. rows: one typed row; its key
        &[2],                    //    cells: two
        &[2], b"at", &[3, 7],    //    label, then `At` the fourth of `CellValue`, the moment 7
        &[4], b"line", &[0, 1], b"x", // label, then `Text` the first, one byte
        &[1, 10], b"views.mark", //    verbs: one name
        &[0],                    //    pinned: false
        &[3],                    // 2. total
        &[1],                    // 3. counts: one
        &[3], b"new", &[2],      //    label, count
        &[1], &key_bytes,        //    rows: one key
    ]
    .concat();
    assert_eq!(postcard::to_allocvec(&answer).expect("plain data"), published, "the answer, byte for byte");
    assert_eq!(postcard::from_bytes::<SectionAnswer>(&published).expect("the published answer reads"), answer);
}
