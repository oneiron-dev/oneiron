//! The filler of `board.section` through the Gate: the reader's slice as typed rows, called as the board calls.

use crate::*;
use pack_vault_views::forms::{ActorClass, Cell, CellValue, Count, Part, SectionAnswer, SectionLayoutState, SectionRequest, TypedRow, WhoFilter};
use core_pack_api::rows::scope::Moment;

fn request(part: Part) -> SectionRequest {
    SectionRequest { part, message: None, budget_tokens: 1_000, rows_max: 16, after: None, layout: SectionLayoutState::default() }
}

/// One fill counts the reader's WHOLE slice, whatever the key `views.scan_window` says (it sets the rows one read
/// takes, never what is shown): the total and the counts are the section's in every fill, and the board reads on
/// with `after` to every row once.
#[test]
fn a_fill_of_the_section_counts_the_whole_slice_whatever_the_window_and_after_reads_on_to_every_row_once() {
    let mut v = vault();
    let window = v.set(None, pack_vault_views::keys::SCAN_WINDOW, core_pack_api::decls::setting::Value::Int(2));
    settle(&mut v, window, setting_row(pack_vault_views::keys::SCAN_WINDOW));
    let mut items = Vec::new();
    for n in 0..5u8 {
        let about = note(&mut v, &format!("note {n}"), home());
        items.push(add(&mut v, &add_args(&about, &[n], "line", vec![]), home()).item);
    }
    items.sort();
    let (mut read, mut after, mut fills) = (Vec::new(), None, 0);
    loop {
        let answer: SectionAnswer = v.owner(crate::board_caller::ASK, &SectionRequest { rows_max: 2, after: after.clone(), ..request(Part::State) }, home());
        assert_eq!((answer.total, answer.counts[0].count, answer.counts.len()), (5, 5, 2), "every fill counts the five rows of the slice, in windows of two, and no count says the walk was cut");
        if answer.rows.is_empty() {
            break;
        }
        after = answer.rows.last().map(|row| row.key.clone());
        read.extend(answer.rows.into_iter().map(|row| row.key));
        fills += 1;
    }
    assert_eq!((read, fills), (items, 3), "five rows in three fills, each row once, in the order of the keys");
}

/// The port's two forms are the board crate's own, byte for byte: a request and an answer that use every field
/// and a case of each enum written by this crate read as the board's types, and the board's bytes of them are this
/// crate's bytes.
#[test]
fn the_request_and_the_answer_of_the_boards_section_are_the_board_crates_own_forms_byte_for_byte() {
    use pack_context_board::forms as board;
    let key = RowKey::new(Name::new("views.activity_item"), vec![1, 2]);
    let request = SectionRequest {
        part: Part::Query,
        message: Some("hi".into()),
        budget_tokens: 1_200,
        rows_max: 16,
        after: Some(key.clone()),
        layout: SectionLayoutState { folded: true, keep: vec![key.clone()], who: Some(WhoFilter::Class(ActorClass::Agent)), status: vec!["new".into()] },
    };
    let ours = postcard::to_allocvec(&request).expect("plain data");
    let theirs: board::SectionRequest = postcard::from_bytes(&ours).expect("the board reads this crate's request");
    assert_eq!(postcard::to_allocvec(&theirs).expect("plain data"), ours, "the request, byte for byte");
    let answer = SectionAnswer {
        rows: vec![TypedRow {
            key: key.clone(),
            cells: vec![Cell { label: "at".into(), value: CellValue::At(Moment(7)) }, Cell { label: "line".into(), value: CellValue::Text("x".into()) }],
            verbs: vec![verbs::MARK],
            pinned: true,
        }],
        total: 3,
        counts: vec![Count { label: "new".into(), count: 2, rows: vec![key] }],
    };
    let ours = postcard::to_allocvec(&answer).expect("plain data");
    let theirs: board::SectionAnswer = postcard::from_bytes(&ours).expect("the board reads this crate's answer");
    assert_eq!(postcard::to_allocvec(&theirs).expect("plain data"), ours, "the answer, byte for byte");
}
