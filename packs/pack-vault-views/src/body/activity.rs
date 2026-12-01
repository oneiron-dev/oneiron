//! `views.activity.add` and the three reads over activity items: `views.activity`, `views.agent_inbox`,
//! `views.needs_you`. Ported from old `crates/oneiron/src/inbox/notification.rs` (the stored item), `list.rs`
//! (the page read in windows, and its reader) and `agent_inbox_lens.rs` (the read state is the agent's marks).

use super::{ItemRow, MarkRow, MAX_CONCERNS, MAX_LINE_BYTES, THREAD_BYTES, done, exceptions_first, group_of, item_key, kind, mark_key, no_such_item, page_size, scan_window, writer};
use crate::forms::{ActivityAddArgs, ActivityAdded, ActivityArgs, AgentInboxArgs, Exception, ItemSort, Mark, NeedsYouArgs, ViewItem, ViewPage};
use crate::order::{Line, PageFill, delivered_to, grouped, hides};
use crate::{kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::MemoryCalls;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use core_pack_api::{ActContext, Answer};
use std::collections::BTreeMap;

/// One event of the calling pack as one item. Its key holds what makes it this item (the act's place, the row it is
/// about, the proved producer, the word and the event), so a replayed event finds its row and changes nothing, the
/// readers' marks included (old `stage_notification_in_txn`), and the same event at another place or about another
/// row is another item. The act is shown the row it is about, so it is shown an item about that row at its own
/// place; the batch still expects no row at the key, so a row the act is not shown is never written over.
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
    let key = item_key(&cx.place, &args.about, &cx.actor.id, &args.what, &args.event);
    if view.get(&key).is_some() {
        return done(&ActivityAdded { item: key, written: false }, Batch::new());
    }
    let row = ItemRow { producer: cx.actor.id, what: args.what, event: args.event, line: args.line, concerns: args.concerns, about: args.about };
    let about = row.about.clone();
    let draft = Draft::in_form(key.clone(), kinds::ACTIVITY_ITEM, cx.place, &row)
        .map_err(|_| Refusal::new(words::TOO_LARGE, "the item does not encode as its stored form"))?;
    let batch = memory.put_table_row(view, &kind(&kinds::ACTIVITY_ITEM), &writer(cx, memory), draft, &[about])?;
    Ok(done(&ActivityAdded { item: key.clone(), written: true }, batch.expect(key, Expected::Absent))?.ending_in(words::NOTED))
}

/// The smallest key past `key` in the order of the keys.
fn past(key: &[u8]) -> Vec<u8> {
    [key, &[0]].concat()
}

/// The newest event on one thread, as this act is shown it at its place: the items of a thread stand together under
/// the thread's id, so this reads that thread's rows and no other.
fn newest_event(cx: &ActContext, view: &dyn View, thread: &[u8]) -> Moment {
    let rows = view.scan(&kinds::ACTIVITY_ITEM, thread);
    rows.iter().filter(|(_, row)| row.place.is_inside(&cx.place)).map(|(_, row)| row.stamp.when).max().unwrap_or(Moment(0))
}

/// Walks the lines of `whose` slice at the act's place in the order of the keys past `after`, one window of rows at
/// a time (old `inbox_list`: windows of `INBOX_SCAN_WINDOW` from the cursor, stopped when the page is full), and
/// hands each line with its stored item to `offer` until it answers false. A line is an item delivered to the act's
/// reader and to `whose`, with the mark of `whose` on it (the reader's own; for an agent's slice the agent's); an
/// item that mark hides is passed over.
pub(super) fn walk(cx: &ActContext, view: &dyn View, whose: &Id, after: Option<&RowKey>, mut offer: impl FnMut(Line, ItemRow) -> bool) {
    let (reader, window) = (cx.for_whom.id, scan_window(cx));
    let mut from = after.filter(|key| key.table == kinds::ACTIVITY_ITEM).map_or(Vec::new(), |key| past(&key.key));
    let mut newest: BTreeMap<Vec<u8>, Moment> = BTreeMap::new();
    loop {
        // The view the Gate narrowed gives the items whose reader rule admits this act; the body cuts to its place.
        let rows = view.scan_range(&kinds::ACTIVITY_ITEM, &from, None, window);
        let exhausted = rows.len() < window;
        if let Some((last, _)) = rows.last() {
            from = past(last);
        }
        for (key, row) in rows {
            if row.kind != kinds::ACTIVITY_ITEM || !row.place.is_inside(&cx.place) {
                continue;
            }
            let Ok(item) = row.read_in_form::<ItemRow>() else { continue };
            if !delivered_to(&item.concerns, &reader) || !delivered_to(&item.concerns, whose) {
                continue;
            }
            let thread = key[..key.len().min(THREAD_BYTES)].to_vec();
            let key = RowKey::new(kinds::ACTIVITY_ITEM, key);
            let mark = view.get(&mark_key(whose, &key)).and_then(|r| r.read_in_form::<MarkRow>().ok());
            // "Done" and "later" are held against the newest event on the item's thread, read once for a thread.
            let hidden = mark.as_ref().filter(|m| matches!(m.mark, Mark::Done | Mark::Later)).is_some_and(|m| {
                let newest = *newest.entry(thread).or_insert_with_key(|thread| newest_event(cx, view, thread));
                hides(&m.in_force(), newest, cx.at)
            });
            if hidden {
                continue;
            }
            // A mark that hides nothing any more ("later" passed, "done" before a newer event) shows as no mark.
            let mark = mark.map(|m| m.mark).filter(|m| *m == Mark::Seen);
            let shown = ViewItem { key, sort: ItemSort::Activity, exception: Exception::None, at: row.stamp.when, mark, verbs: vec![verbs::MARK] };
            if !offer(Line { group: group_of(&item.about), item: shown }, item) {
                return;
            }
        }
        if exhausted {
            return;
        }
    }
}

fn answer_page(cx: &ActContext, view: &dyn View, whose: &Id, after: Option<RowKey>, asked: Option<u32>, exceptions: bool) -> Result<Answer, Refusal> {
    let mut fill = PageFill::new(page_size(cx, asked)?);
    walk(cx, view, whose, after.as_ref(), |line, _| fill.offer(line));
    let (lines, next) = fill.finish();
    done(&ViewPage { groups: grouped(lines, exceptions), next }, Batch::new())
}

/// `views.activity`: the reader's items at the act's place, one group per thread or run, newest first on its page.
pub(super) fn read_activity(cx: &ActContext, view: &dyn View, args: ActivityArgs) -> Result<Answer, Refusal> {
    answer_page(cx, view, &cx.for_whom.id, args.after, args.page, false)
}

/// `views.agent_inbox`: the caller's rows cut to one agent, in the same order; the read state is the AGENT's marks
/// (old `agent_inbox_lens.rs`), so the caller's own marks neither hide nor label a line here.
// CHOICE[agent-inbox]: an agent's inbox is one view here; the events of its identity from `channels` are not read yet.
pub(super) fn read_agent_inbox(cx: &ActContext, view: &dyn View, args: AgentInboxArgs) -> Result<Answer, Refusal> {
    answer_page(cx, view, &args.agent, args.after, args.page, false)
}

/// `views.needs_you`: the items that need the reader, exceptions first in each group when the key says so.
// NEED[G15]: open asks with their place and the run that opened them, and proposals by run, are not readable by a
// pack: today the view composes activity items alone.
pub(super) fn read_needs_you(cx: &ActContext, view: &dyn View, args: NeedsYouArgs) -> Result<Answer, Refusal> {
    let exceptions = exceptions_first(cx, args.show.as_ref());
    answer_page(cx, view, &cx.for_whom.id, args.after, args.page, exceptions)
}
