//! The filler of `board.section` through the Gate: the reader's slice as typed rows, called as the board calls.

use crate::*;
use pack_vault_views::forms::{Part, SectionAnswer, SectionLayoutState, SectionRequest};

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
