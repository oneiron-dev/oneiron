//! `views.activity.add` and the three reads over activity items: `views.activity`, `views.agent_inbox`,
//! `views.needs_you`. Ported from old `crates/oneiron/src/inbox/notification.rs` (the stored item), `list.rs`
//! (the page read in windows, and its reader) and `agent_inbox_lens.rs` (the read state is the agent's marks).

use super::{
    ItemRow, MAX_CONCERNS, MAX_LINE_BYTES, MarkRow, THREAD_BYTES, done, exceptions_first, group_of,
    item_key, kind, mark_key, no_such_item, page_size, scan_window, writer,
};
use crate::forms::{
    ActivityAddArgs, ActivityAdded, ActivityArgs, AgentInboxArgs, Exception, ItemSort, Mark,
    NeedsYouArgs, ViewItem, ViewPage,
};
use crate::order::{Line, PageFill, delivered_to, grouped, hides};
use crate::{kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::MemoryCalls;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use std::collections::BTreeMap;

/// One event of the calling pack as one item. Its key holds what makes it this item (the act's place, the row it is
/// about, the proved producer, the word and the event), so a replayed event finds its row and changes nothing, the
/// readers' marks included (old `stage_notification_in_txn`), and the same event at another place or about another
/// row is another item. The act is shown the row it is about, so it is shown an item about that row at its own
/// place; the batch still expects no row at the key, so a row the act is not shown is never written over.
pub(super) fn add(
    cx: &ActContext,
    view: &dyn View,
    memory: &dyn MemoryCalls,
    args: ActivityAddArgs,
) -> Result<Answer, Refusal> {
    // Taken apart whole: a field added to the form stops this build.
    let ActivityAddArgs {
        about,
        what,
        event,
        line,
        concerns,
    } = args;
    if line.len() > MAX_LINE_BYTES {
        return Err(Refusal::new(
            words::TOO_LARGE,
            format!("a line holds at most {MAX_LINE_BYTES} bytes"),
        ));
    }
    if concerns.len() > MAX_CONCERNS {
        return Err(Refusal::new(
            words::TOO_LARGE,
            format!("an item names at most {MAX_CONCERNS} people"),
        ));
    }
    // The row it is about must be shown to this act: its readers are the item's readers.
    if memory.read_row(view, &about).is_none() {
        return Err(no_such_item());
    }
    let key = item_key(&cx.place, &about, &cx.actor.id, &what, &event);
    if view.get(&key).is_some() {
        return done(
            &ActivityAdded {
                item: key,
                written: false,
            },
            Batch::new(),
        );
    }
    let row = ItemRow {
        producer: cx.actor.id,
        what,
        event,
        line,
        concerns,
        about,
    };
    let about = row.about.clone();
    let draft =
        Draft::in_form(key.clone(), kinds::ACTIVITY_ITEM, cx.place, &row).map_err(|_| {
            Refusal::new(
                words::TOO_LARGE,
                "the item does not encode as its stored form",
            )
        })?;
    let batch = memory.put_table_row(
        view,
        &kind(&kinds::ACTIVITY_ITEM),
        &writer(cx, memory),
        draft,
        &[about],
    )?;
    Ok(done(
        &ActivityAdded {
            item: key.clone(),
            written: true,
        },
        batch.expect(key, Expected::Absent),
    )?
    .ending_in(words::NOTED))
}

/// The smallest key past `key` in the order of the keys.
fn past(key: &[u8]) -> Vec<u8> {
    [key, &[0]].concat()
}

/// The thread's bytes at the head of an item's key.
pub(super) fn thread_of(key: &[u8]) -> &[u8] {
    &key[..key.len().min(THREAD_BYTES)]
}

/// The newest event on one thread among the items this act is shown at its place AND `reader` is delivered: an
/// event addressed to another person is not theirs and lifts no mark of theirs. `reader` is the one whose mark is
/// held against it, and nobody else: the read of a slice and the write of its mark count the same events. The
/// items of a thread stand together under the thread's id, so this reads that thread's rows and no other.
pub(super) fn newest_event(cx: &ActContext, view: &dyn View, thread: &[u8], reader: &Id) -> Moment {
    let rows = view.scan(&kinds::ACTIVITY_ITEM, thread);
    let given = rows.iter().filter(|(_, row)| {
        row.kind == kinds::ACTIVITY_ITEM
            && row.place.is_inside(&cx.place)
            && row
                .read_in_form::<ItemRow>()
                .is_ok_and(|item| delivered_to(&item.concerns, reader))
    });
    given
        .map(|(_, row)| row.stamp.when)
        .max()
        .unwrap_or(Moment(0))
}

/// A kept mark as every view shows it, and as `views.mark` compares it: "seen" stands; a "done" or a "later"
/// stands while it hides its item (`hides`) and is no mark once it gave way. One rule for the read and the write,
/// so the same rows give the same state to both. `newest` is asked only for a mark that can hide.
pub(super) fn in_force(
    kept: Option<MarkRow>,
    now: Moment,
    newest: impl FnOnce() -> Moment,
) -> Option<MarkRow> {
    let kept = kept?;
    let stands = match kept.mark {
        Mark::Seen => true,
        Mark::Unmarked => false,
        Mark::Done | Mark::Later => hides(&kept.kept(), newest(), now),
    };
    stands.then_some(kept)
}

/// Walks the lines of `whose` slice at the act's place in the order of the keys past `after`, a window of rows at a
/// time (old `inbox_list`: windows of `INBOX_SCAN_WINDOW` from the cursor, stopped when the page is full), and
/// hands each line with its stored item to `offer` until it answers false or the slice ends. `ceiling`: the most
/// stored rows one walk reads; true is answered when it stopped the walk and a row lies past it. A line is an item
/// delivered to the act's reader and to `whose`, with the mark of `whose` on it (the reader's own; for an agent's
/// slice the agent's, held against the events delivered to the agent); an item that mark hides is passed over.
pub(super) fn walk(
    cx: &ActContext,
    view: &dyn View,
    whose: &Id,
    after: Option<&RowKey>,
    ceiling: usize,
    mut offer: impl FnMut(Line, ItemRow) -> bool,
) -> bool {
    let (readers, window) = ([cx.for_whom.id, *whose], scan_window(cx));
    let mut from = after.map_or(Vec::new(), |key| past(&key.key));
    let mut newest: BTreeMap<Vec<u8>, Moment> = BTreeMap::new();
    let mut read = 0usize;
    loop {
        // The view the Gate narrowed gives the items whose reader rule admits this act; the body cuts to its place.
        let asked = window.min(ceiling - read);
        let rows = view.scan_range(&kinds::ACTIVITY_ITEM, &from, None, asked);
        let exhausted = rows.len() < asked;
        read += rows.len();
        if let Some((last, _)) = rows.last() {
            from = past(last);
        }
        for (key, row) in rows {
            if row.kind != kinds::ACTIVITY_ITEM || !row.place.is_inside(&cx.place) {
                continue;
            }
            let Ok(item) = row.read_in_form::<ItemRow>() else {
                continue;
            };
            if !readers
                .iter()
                .all(|reader| delivered_to(&item.concerns, reader))
            {
                continue;
            }
            let thread = thread_of(&key).to_vec();
            let key = RowKey::new(kinds::ACTIVITY_ITEM, key);
            let kept = view
                .get(&mark_key(whose, &key))
                .and_then(|r| r.read_in_form::<MarkRow>().ok());
            // "Done" and "later" are held against the newest event on the item's thread that is delivered to the
            // mark's reader (the rule `views.mark` writes by), read once for a thread.
            let mark = in_force(kept, cx.at, || {
                *newest
                    .entry(thread)
                    .or_insert_with_key(|thread| newest_event(cx, view, thread, whose))
            });
            // A "done" or a "later" in force hides the item; one that gave way shows as no mark.
            if mark.as_ref().is_some_and(|m| m.mark != Mark::Seen) {
                continue;
            }
            let shown = ViewItem {
                key,
                sort: ItemSort::Activity,
                exception: Exception::None,
                at: row.stamp.when,
                mark: mark.map(|m| m.mark),
                verbs: vec![verbs::MARK],
            };
            if !offer(
                Line {
                    group: group_of(&item.about),
                    item: shown,
                },
                item,
            ) {
                return false;
            }
        }
        if exhausted {
            return false;
        }
        if read >= ceiling {
            return !view
                .scan_range(&kinds::ACTIVITY_ITEM, &from, None, 1)
                .is_empty();
        }
    }
}

/// A cursor is a position among the items: one that names another table is refused, never read as the start.
pub(super) fn cursor_of_items(after: Option<&RowKey>) -> Result<(), Refusal> {
    match after {
        Some(key) if key.table != kinds::ACTIVITY_ITEM => Err(Refusal::new(
            words::INPUT_UNREADABLE,
            format!("`after` names a row of {}, not an item", key.table),
        )),
        _ => Ok(()),
    }
}

fn answer_page(
    cx: &ActContext,
    view: &dyn View,
    whose: &Id,
    after: Option<RowKey>,
    asked: Option<u32>,
    exceptions: bool,
) -> Result<Answer, Refusal> {
    cursor_of_items(after.as_ref())?;
    let mut fill = PageFill::new(page_size(cx, asked)?);
    // A page stops the walk when it is full: no ceiling of rows cuts it (old #5059).
    walk(cx, view, whose, after.as_ref(), usize::MAX, |line, _| {
        fill.offer(line)
    });
    let (lines, next) = fill.finish();
    done(
        &ViewPage {
            groups: grouped(lines, exceptions),
            next,
        },
        Batch::new(),
    )
}

/// `views.activity`: the reader's items at the act's place, one group per thread or run, newest first on its page.
pub(super) fn read_activity(
    cx: &ActContext,
    view: &dyn View,
    args: ActivityArgs,
) -> Result<Answer, Refusal> {
    answer_page(cx, view, &cx.for_whom.id, args.after, args.page, false)
}

/// `views.agent_inbox`: the caller's rows cut to one agent, in the same order; the read state is the AGENT's marks
/// (old `agent_inbox_lens.rs`), so the caller's own marks neither hide nor label a line here.
///
/// Reading one's own inbox follows the proved `for_whom`, even on a nested call. Reading another
/// inbox requires a direct call with Owner access. Refuse before inspecting the target's marks.
// NEED[VIEWS-N6]: the class of the id NAMED (a human or an agent) is not readable by a pack, so the Owner who names
// a person's id is answered that person's slice (he opens every row of the vault).
// CHOICE[agent-inbox]: an agent's inbox is one view here; the events of its identity from `channels` are not read yet.
pub(super) fn read_agent_inbox(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    args: AgentInboxArgs,
) -> Result<Answer, Refusal> {
    if args.agent != cx.for_whom.id && (core.called_by_a_body() || !core.grant_basis().is_granted())
    {
        return Err(Refusal::new(
            words::NOT_YOUR_MARK,
            "an inbox is read by its own reader, and another reader's by the Owner alone",
        ));
    }
    answer_page(cx, view, &args.agent, args.after, args.page, false)
}

/// `views.needs_you`: the items that need the reader, exceptions first in each group when the key says so.
// NEED[G15]: open asks with their place and the run that opened them, and proposals by run, are not readable by a
// pack: today the view composes activity items alone.
pub(super) fn read_needs_you(
    cx: &ActContext,
    view: &dyn View,
    args: NeedsYouArgs,
) -> Result<Answer, Refusal> {
    let exceptions = exceptions_first(cx, args.show.as_ref());
    answer_page(cx, view, &cx.for_whom.id, args.after, args.page, exceptions)
}
