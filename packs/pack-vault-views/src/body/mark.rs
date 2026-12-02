//! `views.mark`: the reader's own mark on one item. Ported from old `crates/oneiron/src/inbox/list.rs`
//! (`inbox_mark`): only an item this reader is shown and delivered may be marked, else it answers as one never
//! delivered; a mark that is already in force writes nothing, nor does a "seen" over a mark that hides; every other
//! reader's marks are untouched. "In force"
//! is what the views show this reader (`in_force`), not the kept row: a "done" that gave way to a newer event is
//! no mark, so setting it again writes, with a new `set_at`.

use super::activity::{in_force, newest_event, thread_of};
use super::{ItemRow, MarkRow, done, kind, mark_key, no_such_item, writer};
use crate::forms::{Mark, MarkArgs, Marked};
use crate::order::delivered_to;
use crate::{kinds, words};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::MemoryCalls;
use core_pack_api::rows::store::{Batch, Draft, View};
use core_pack_api::{ActContext, Answer};

pub(super) fn mark(cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: MarkArgs) -> Result<Answer, Refusal> {
    let reader = cx.for_whom.id;
    if args.reader != reader {
        return Err(Refusal::new(words::NOT_YOUR_MARK, "a reader sets and reads their own marks only"));
    }
    // NEED[G15]: an open ask or a proposal is not readable by a pack; only an activity item can be marked today.
    if args.item.table != kinds::ACTIVITY_ITEM {
        return Err(no_such_item());
    }
    // The item as the act's view gives it (its reader rule), cut to the act's place: a row out of reach is not there.
    let item: ItemRow = view
        .get(&args.item)
        .filter(|row| row.kind == kinds::ACTIVITY_ITEM && row.place.is_inside(&cx.place))
        .and_then(|row| row.read_in_form().ok())
        .ok_or_else(no_such_item)?;
    if !delivered_to(&item.concerns, &reader) {
        return Err(no_such_item());
    }
    let key = mark_key(&reader, &args.item);
    // The mark the reader was shown on this item: the same rule the views read it by.
    let row = view.get(&key);
    let stands = row.is_some();
    let kept = row.and_then(|r| r.read_in_form::<MarkRow>().ok());
    let before = in_force(kept, cx.at, || newest_event(cx, view, thread_of(&args.item.key), &reader));
    let (before_mark, before_until) = before.as_ref().map_or((Mark::Unmarked, None), |m| (m.mark, m.until));
    // A "later" with no end would hide the item as "done" does: it is refused (the reader names until when).
    if args.mark == Mark::Later && args.until.is_none() {
        return Err(Refusal::new(words::LATER_NEEDS_UNTIL, "a later mark names until when"));
    }
    let until = if args.mark == Mark::Later { args.until } else { None };
    // Old `inbox_mark` (inbox/list.rs): a "seen" over an acknowledged row writes nothing, so a "seen" a client sends
    // as it draws never takes back a "done" or a "later" that hides the item: the answer names the mark that stands.
    if args.mark == Mark::Seen && matches!(before_mark, Mark::Done | Mark::Later) {
        return done(&Marked { item: args.item, mark: before_mark, before: before_mark, before_until }, Batch::new());
    }
    let answer = Marked { item: args.item.clone(), mark: args.mark, before: before_mark, before_until };
    // Already what the reader is shown: nothing is written. One case writes still: taking back a mark that gave way
    // but is kept, so that no change of the thread's events can bring it into force again.
    if (before_mark, before_until) == (args.mark, until) && !(args.mark == Mark::Unmarked && stands) {
        return done(&answer, Batch::new());
    }
    if args.mark == Mark::Unmarked {
        return Ok(done(&answer, Batch::new().delete(key))?.ending_in(words::MARKED));
    }
    let row = MarkRow { reader, item: args.item.clone(), mark: args.mark, until, set_at: cx.at };
    let draft = Draft::in_form(key, kinds::MARK, cx.place, &row).map_err(|_| no_such_item())?;
    // A source is a row of Memory's: the mark names the row its item is about, so an erase of that row takes the item
    // and every mark on it in one erase.
    Ok(done(&answer, memory.put_table_row(view, &kind(&kinds::MARK), &writer(cx, memory), draft, &[item.about])?)?.ending_in(words::MARKED))
}
