//! The filler of `board.section`: the INBOX section of an agent's board, the reader's slice of activity items as
//! typed rows in the order of `views.agent_inbox` (REWRITE of old `crates/oneiron/src/context_board/inbox.rs`). The
//! reader is `cx.for_whom` and the place `cx.place`; the request repeats neither. A read: no row is written.

use super::activity::lines;
use super::{ItemRow, done};
use crate::forms::{Cell, CellValue, Count, Mark, Part, SectionAnswer, SectionRequest, TypedRow, WhoFilter};
use crate::order::grouped;
use crate::verbs;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::MemoryCalls;
use core_pack_api::rows::store::{Batch, View};
use core_pack_api::{ActContext, Answer};

/// The state tokens the section's counts label its rows with.
pub const STATUS_NEW: &str = "new";
pub const STATUS_SEEN: &str = "seen";

pub(super) fn fill(cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, request: SectionRequest) -> Result<Answer, Refusal> {
    // The section rides the state part: the query part answers no rows and a total of 0.
    if request.part != Part::State {
        return done(&SectionAnswer::default(), Batch::new());
    }
    let reader = cx.for_whom.id;
    let ordered: Vec<_> = grouped(lines(cx, view, memory, &reader, &reader), false).into_iter().flat_map(|g| g.items).collect();
    let total = ordered.len() as u64;
    let status = |mark: &Option<Mark>| if mark.is_some() { STATUS_SEEN } else { STATUS_NEW };
    let new_rows: Vec<_> = ordered.iter().filter(|i| i.mark.is_none()).map(|i| i.key.clone()).collect();
    let counts = vec![
        Count { label: STATUS_NEW.into(), count: new_rows.len() as u64, rows: new_rows },
        Count { label: STATUS_SEEN.into(), count: ordered.iter().filter(|i| i.mark.is_some()).count() as u64, rows: Vec::new() },
    ];
    let start = request.after.as_ref().and_then(|after| ordered.iter().position(|i| &i.key == after)).map_or(0, |p| p + 1);
    let layout = &request.layout;
    let rows = ordered
        .into_iter()
        .skip(start)
        .filter(|i| !layout.folded || layout.keep.contains(&i.key))
        .filter(|i| layout.status.is_empty() || layout.status.iter().any(|s| s == status(&i.mark)))
        .filter_map(|i| {
            let item: ItemRow = view.get(&i.key)?.read_in_form().ok()?;
            let shown = match &layout.who {
                None => true,
                Some(WhoFilter::Mine) => item.concerns.contains(&reader),
                Some(WhoFilter::Actor(id)) => item.producer == *id,
                // The class of a producer and a group of people are not kept on an item: such a filter shows none.
                Some(WhoFilter::Class(_)) | Some(WhoFilter::Group(_)) => false,
            };
            shown.then(|| TypedRow {
                key: i.key.clone(),
                cells: vec![
                    Cell { label: "what".into(), value: CellValue::Word(item.what) },
                    Cell { label: "at".into(), value: CellValue::At(i.at) },
                    Cell { label: "status".into(), value: CellValue::Text(status(&i.mark).into()) },
                    // Words of this item's own row only (the board's rule for a cell's text).
                    Cell { label: "line".into(), value: CellValue::Text(item.line) },
                    Cell { label: "about".into(), value: CellValue::Row(item.about) },
                ],
                verbs: vec![verbs::MARK],
                pinned: false,
            })
        })
        .take(request.rows_max as usize)
        .collect();
    done(&SectionAnswer { rows, total, counts }, Batch::new())
}
