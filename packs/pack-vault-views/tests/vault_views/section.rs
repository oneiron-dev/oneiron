//! The filler of `board.section` through the Gate: the reader's slice as typed rows, called as the board calls.

use crate::*;
use pack_vault_views::forms::{CellValue, Part, SectionAnswer, SectionLayoutState, SectionRequest};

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
