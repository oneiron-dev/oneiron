//! The filler of `board.section`: the INBOX section of an agent's board, the reader's slice of activity items as
//! typed rows in the order of their keys (REWRITE of old `crates/oneiron/src/context_board/inbox.rs`). The reader is
//! `cx.for_whom` and the place `cx.place`; the request repeats neither. A read: no row is written, no answer kept,
//! and it may run twice. A cell's text is content of the row at the line's key and of no other row.

use super::activity::{cursor_of_items, walk};
use super::{done, section_reason_bytes};
use crate::forms::{Cell, CellValue, Count, Part, SectionAnswer, SectionRequest, TypedRow, WhoFilter};
use crate::verbs;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, RowKey, View};
use core_pack_api::{ActContext, Answer};

/// The state tokens the section's counts label its rows with.
pub const STATUS_NEW: &str = "new";
pub const STATUS_SEEN: &str = "seen";

/// `text` cut to at most `bytes` bytes, at a boundary of a character (old `clip`).
fn clipped(text: String, bytes: usize) -> String {
    let mut end = text.len().min(bytes);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}

/// The most stored rows one fill reads to count its section: a ceiling that keeps the process alive, not a policy.
/// A fill it stopped says so with a count under [`COUNT_CUT_AT`].
pub const FILL_ROWS_CEILING: usize = 65_536;
/// The label of the count a fill adds when the ceiling stopped it: the stored rows it read before it stopped. The
/// total and the other counts are then of those rows, not of the whole section.
pub const COUNT_CUT_AT: &str = "counted_rows_cut_at";

pub(super) fn fill(cx: &ActContext, view: &dyn View, request: SectionRequest) -> Result<Answer, Refusal> {
    // The section rides the state part: the query part answers no rows and a total of 0.
    if request.part != Part::State {
        return done(&SectionAnswer::default(), Batch::new());
    }
    cursor_of_items(request.after.as_ref())?;
    let (reader, layout, rows_max, bytes) = (cx.for_whom.id, &request.layout, request.rows_max as usize, section_reason_bytes(cx));
    let (mut rows, mut new_rows, mut total, mut new, mut seen) = (Vec::new(), Vec::new(), 0u64, 0u64, 0u64);
    // One fill walks the reader's whole slice, window after window: the total and the counts are of the slice (old
    // `context_board/inbox.rs` counted every item of the reader's), and the rows are the first `rows_max` shown
    // ones past `after` (a position in the order of the keys, which need not stand any more). Rows the reader is
    // not shown never empty a fill, however many stand first.
    let past_after = |key: &RowKey| request.after.as_ref().is_none_or(|after| key.key > after.key);
    let cut = walk(cx, view, &reader, None, FILL_ROWS_CEILING, |line, item| {
        let (key, is_seen) = (line.item.key, line.item.mark.is_some());
        total += 1;
        if is_seen {
            seen += 1;
        } else {
            new += 1;
            if new_rows.len() < rows_max {
                new_rows.push(key.clone());
            }
        }
        let status = if is_seen { STATUS_SEEN } else { STATUS_NEW };
        let shown = match &layout.who {
            None => true,
            Some(WhoFilter::Mine) => item.concerns.contains(&reader),
            Some(WhoFilter::Actor(id)) => item.producer == *id,
            // The class of a producer and a group of people are not kept on an item: such a filter shows none.
            Some(WhoFilter::Class(_)) | Some(WhoFilter::Group(_)) => false,
        };
        let wanted = rows.len() < rows_max
            && past_after(&key)
            && (!layout.folded || layout.keep.contains(&key))
            && (layout.status.is_empty() || layout.status.iter().any(|s| s == status));
        if shown && wanted {
            rows.push(TypedRow {
                key,
                cells: vec![
                    Cell { label: "what".into(), value: CellValue::Word(item.what) },
                    Cell { label: "at".into(), value: CellValue::At(line.item.at) },
                    Cell { label: "status".into(), value: CellValue::Text(status.into()) },
                    // Words of this item's own row only (the board's rule for a cell's text), cut as the old row cut a quote.
                    Cell { label: "line".into(), value: CellValue::Text(clipped(item.line, bytes)) },
                    Cell { label: "about".into(), value: CellValue::Row(item.about) },
                ],
                verbs: vec![verbs::MARK],
                pinned: false,
            });
        }
        true
    });
    let mut counts = vec![
        Count { label: STATUS_NEW.into(), count: new, rows: new_rows },
        Count { label: STATUS_SEEN.into(), count: seen, rows: Vec::new() },
    ];
    if cut {
        counts.push(Count { label: COUNT_CUT_AT.into(), count: FILL_ROWS_CEILING as u64, rows: Vec::new() });
    }
    done(&SectionAnswer { rows, total, counts }, Batch::new())
}
