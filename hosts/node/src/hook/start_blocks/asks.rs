//! The open asks of a start: one line an ask, with the identifier and the effect that `checkin.answer` takes, for each
//! ask a block of the view keeps of those `checkin.open_asks` answers. A folded block says how many there are, and the
//! read that gives them.
//!
//! A start says that an ask is gone only when no ask of the person's stands open under its id. One the view leaves out,
//! and one that found no room, is neither delivered nor gone: a later start shows it.

use super::super::frame::Unit;
use super::super::{Part, Unread, text_of, view};
use super::{Answer, Block, Page};
use serde_json::Value;
use std::collections::BTreeSet;

pub(super) const READ: &str = "checkin.open_asks";
/// The call that gives the asks again.
const CALL: &str = "checkin.open_asks null";
/// The group of an ask in the start's fit and in its cursor.
const GROUP: &str = "ask";

/// Shows the asks of the block `at`; `shown`: those a block before it has shown.
pub(super) fn show(
    at: usize,
    block: &mut Block,
    shown: &mut BTreeSet<String>,
    page: &mut Page<'_>,
) {
    let id = |ask: &Value| text_of(&ask["ask"]);
    let all = match &block.answer {
        Answer::Read(Value::Array(asks)) => asks,
        Answer::Unread(why) => return page.unread.push(Unread::of("your open asks", why)),
        Answer::Read(_) | Answer::Words(_) | Answer::Nothing => return,
    };
    if let Some(board) = &mut page.board {
        board.complete.insert(GROUP);
        let open = all.iter().map(|ask| format!("{GROUP}:{}", id(ask)));
        board.still.extend(open);
    }
    let kept = block.keeps(all.iter().filter(|ask| !shown.contains(&id(ask))));
    let from = page.lines.len();
    if block.folded && !kept.is_empty() {
        let asks = format!("- your {} open asks: {}", kept.len(), view::call(CALL));
        page.add(at, vec![view::line(asks)], |lines| {
            Unit::new("asks", &block.id.0, lines, CALL.into())
        });
    }
    for ask in kept.iter().filter(|_| !block.folded) {
        page.add(at, vec![line(ask)], |lines| {
            Unit::new(GROUP, &id(ask), lines, CALL.into()).state(ask)
        });
    }
    let n = page.lines.len() - from;
    if n > 0 {
        let what = format!("your {n} open asks");
        let part = Part::of(&page.lines[from], n, what, READ, "null", None);
        page.parts.push(part);
    }
    shown.extend(kept.iter().map(|ask| id(ask)));
    (block.rows, block.kept) = (all.len(), kept.len());
}

fn line(ask: &Value) -> String {
    view::line(format!(
        "- open ask {} ({}), asked by {}, on rung {}; checkin.answer takes it with the effect {}",
        view::thing(text_of(&ask["ask"])),
        text_of(&ask["class"]),
        view::person(text_of(&ask["asker"])),
        text_of(&ask["rung"]),
        view::thing(text_of(&ask["effect"]))
    ))
}
