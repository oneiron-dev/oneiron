//! `views.activity.add` and the three reads over activity items: `views.activity`, `views.agent_inbox`,
//! `views.needs_you`. Ported from old `crates/oneiron/src/inbox/notification.rs` (the stored item) and `list.rs`
//! (the page and its reader).

use super::{ItemRow, MarkRow, MAX_CONCERNS, MAX_LINE_BYTES, done, exceptions_first, group_of, item_key, kind, mark_key, no_such_item, page_size, writer};
use crate::forms::{ActivityAddArgs, ActivityAdded, ActivityArgs, AgentInboxArgs, Exception, GroupCursor, ItemSort, NeedsYouArgs, ViewItem, ViewPage};
use crate::order::{Line, delivered_to, grouped, hides, page};
use crate::{kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::MemoryCalls;
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ActContext, Answer};

/// One event of the calling pack as one item. Its id comes from the producer (the proved actor) and the event, so
/// a replayed event finds its row and changes nothing, the readers' marks included (old `stage_notification_in_txn`).
pub(super) fn add(cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: ActivityAddArgs) -> Result<Answer, Refusal> {
    if args.line.len() > MAX_LINE_BYTES {
        return Err(Refusal::new(words::TOO_LARGE, format!("a line holds at most {MAX_LINE_BYTES} bytes")));
    }
    if args.concerns.len() > MAX_CONCERNS {
        return Err(Refusal::new(words::TOO_LARGE, format!("an item names at most {MAX_CONCERNS} people")));
    }
    // The row it is about must be shown to this act: its readers are the item's readers.
    if memory.read_row(view, &args.about).is_none() {
        return Err(no_such_item());
    }
    let key = item_key(&cx.actor.id, &args.what, &args.event);
    if view.get(&key).is_some() {
        return done(&ActivityAdded { item: key, written: false }, Batch::new());
    }
    let row = ItemRow { producer: cx.actor.id, what: args.what, event: args.event, line: args.line, concerns: args.concerns, about: args.about };
    let about = row.about.clone();
    let draft = Draft::in_form(key.clone(), kinds::ACTIVITY_ITEM, cx.place, &row)
        .map_err(|_| Refusal::new(words::TOO_LARGE, "the item does not encode as its stored form"))?;
    let batch = memory.put_table_row(view, &kind(&kinds::ACTIVITY_ITEM), &writer(cx), draft, &[about])?;
    done(&ActivityAdded { item: key, written: true }, batch)
}

/// The lines a reader is given at the act's place: items delivered to `slice_of` (the reader, or the agent whose
/// slice is read), each with the READER's own mark; an item the reader's mark hides is left out.
pub(super) fn lines(cx: &ActContext, view: &dyn View, reader: &Id, slice_of: &Id) -> Vec<Line> {
    // The view the Gate narrowed gives the items whose reader rule admits this act; the body cuts to its place.
    view.scan(&kinds::ACTIVITY_ITEM, b"")
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::ACTIVITY_ITEM && row.place.is_inside(&cx.place))
        .filter_map(|(key, row)| {
            let key = RowKey::new(kinds::ACTIVITY_ITEM, key);
            let item: ItemRow = row.read_in_form().ok()?;
            if !delivered_to(&item.concerns, slice_of) || !delivered_to(&item.concerns, reader) {
                return None;
            }
            let at = row.stamp.when;
            let mark = view.get(&mark_key(reader, &key)).and_then(|r| r.read_in_form::<MarkRow>().ok());
            if mark.as_ref().is_some_and(|m| hides(&m.in_force(), at, cx.at)) {
                return None;
            }
            // A mark that hides nothing any more ("later" passed, "done" before a newer event) shows as no mark.
            let mark = mark.map(|m| m.mark).filter(|m| *m == crate::forms::Mark::Seen);
            let group = group_of(&item.about);
            Some(Line { group, item: ViewItem { key, sort: ItemSort::Activity, exception: Exception::None, at, mark, verbs: vec![verbs::MARK] } })
        })
        .collect()
}

fn answer_page(cx: &ActContext, lines: Vec<Line>, after: Option<GroupCursor>, asked: Option<u32>, exceptions: bool) -> Result<Answer, Refusal> {
    let size = page_size(cx, asked)?;
    let total = lines.len() as u64;
    let (groups, next) = page(grouped(lines, exceptions), after, size);
    done(&ViewPage { groups, total, next }, Batch::new())
}

/// `views.activity`: the reader's items at the act's place, one group per thread or run, newest first.
pub(super) fn read_activity(cx: &ActContext, view: &dyn View, args: ActivityArgs) -> Result<Answer, Refusal> {
    let reader = cx.for_whom.id;
    answer_page(cx, lines(cx, view, &reader, &reader), args.after, args.page, false)
}

/// `views.agent_inbox`: the same rows cut to one agent, in the same order, with the reader's own marks.
// CHOICE[agent-inbox]: an agent's inbox is one view here; the events of its identity from `channels` are not read yet.
pub(super) fn read_agent_inbox(cx: &ActContext, view: &dyn View, args: AgentInboxArgs) -> Result<Answer, Refusal> {
    let reader = cx.for_whom.id;
    answer_page(cx, lines(cx, view, &reader, &args.agent), args.after, args.page, false)
}

/// `views.needs_you`: the items that need the reader, exceptions first in each group when the key says so.
// NEED[G15]: open asks with their place and the run that opened them, and proposals by run, are not readable by a
// pack: today the view composes activity items alone.
pub(super) fn read_needs_you(cx: &ActContext, view: &dyn View, args: NeedsYouArgs) -> Result<Answer, Refusal> {
    let reader = cx.for_whom.id;
    let exceptions = exceptions_first(cx, args.show.as_ref());
    answer_page(cx, lines(cx, view, &reader, &reader), args.after, args.page, exceptions)
}
