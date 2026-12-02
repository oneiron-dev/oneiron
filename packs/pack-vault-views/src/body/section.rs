//! The filler of `board.section`: the INBOX section of an agent's board, the reader's slice of activity items as
//! typed rows in the order of their keys (REWRITE of old `crates/oneiron/src/context_board/inbox.rs`). The reader is
//! `cx.for_whom` and the place `cx.place`; the request repeats neither. A read: no row is written, no answer kept,
//! and it may run twice. A cell's text is content of the row at the line's key and of no other row.

use super::activity::walk;
use super::{done, scan_window, section_reason_bytes};
use crate::forms::{Cell, CellValue, Count, Part, SectionAnswer, SectionRequest, TypedRow, WhoFilter};
use crate::verbs;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, View};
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

pub(super) fn fill(cx: &ActContext, view: &dyn View, request: SectionRequest) -> Result<Answer, Refusal> {
    // The section rides the state part: the query part answers no rows and a total of 0.
    if request.part != Part::State {
        return done(&SectionAnswer::default(), Batch::new());
    }
    let (reader, layout, rows_max, bytes) = (cx.for_whom.id, &request.layout, request.rows_max as usize, section_reason_bytes(cx));
    let (mut rows, mut new_rows, mut total, mut new, mut seen) = (Vec::new(), Vec::new(), 0u64, 0u64, 0u64);
    // One fill reads ONE bounded window of the reader's slice past `after` (a position in the order of the keys,
    // which need not stand any more): the rows the board asked for, or the key `views.scan_window` when it is
    // more, so rows the reader is not shown do not empty a fill. The total and the counts are of that window; the
    // board reads on with `after`.
    walk(cx, view, &reader, request.after.as_ref(), Some(scan_window(cx).max(rows_max)), |line, item| {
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
    let counts = vec![
        Count { label: STATUS_NEW.into(), count: new, rows: new_rows },
        Count { label: STATUS_SEEN.into(), count: seen, rows: Vec::new() },
    ];
    done(&SectionAnswer { rows, total, counts }, Batch::new())
}
