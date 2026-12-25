//! Row standing-access-rows-leave-the-store: the records of the Owner's reads that stand from the
//! builds that wrote one for each read (`memory.owner_access`), and the lines of receipts that name
//! one (`gate.receipt_line_here`), leave the store a page a tick. No other row is touched.
//!
//! What is owed is what stood when this Gate opened, or came in with an archive
//! ([`Gate::bring_in_archive`]): after each of the two the tick looks from the start, once, and a
//! vault that holds none is not written to. How far it got is memory of the open Gate: a stop loses
//! the place and no more, and the next open looks from the start again.
//!
//! The lines go first, then the records. The delete of a record is named by no line
//! (`commit::receipt::changed`), so none comes in behind the walk, and the tick that takes the last
//! record out knows that it did.
//!
//! A page costs one commit, however many read the feed. Each commit leaves a receipt and its
//! signature for good, and every pack that hears is a reader: with a commit of each reader for each
//! page, a large vault would keep megabytes of receipts of this work. So a reader of the tick that
//! finds only the Gate's own in what it read ([`is_own`]) commits nothing and says how far it
//! looked ([`StandingAccess::looked_through`]); the commit of the next page takes its cursor along,
//! and one commit behind the last page takes them all ([`pass_the_last_page`]).
//!
//! The marker [`WORK_STANDING_ACCESS`] is owed in the first commit that takes a page out and is
//! cleared once the log was compacted behind the last, so a stop between the two still compacts
//! after the next open.

use super::waits::{FEED_PAGE, FEED_READER};
use super::{CoreCommit, Pass, land};
use crate::Gate;
use crate::commit::ReceiptLine;
use crate::kinds::{TABLE_RECEIPT_LINE_HERE, WORK_STANDING_ACCESS, is_receipt_kind};
use core_rows::memory::TABLE_OWNER_ACCESS;
use core_rows::scope::Moment;
use core_rows::store::{Batch, FeedEntry, Op, RowKey, View};
use std::collections::BTreeMap;
use std::sync::atomic::Ordering;

/// The most rows one tick looks at here, so the most it takes out: about 60 ms of one core in a
/// release build, nearly all of it the commit. With the few rows of its receipt a page stays below
/// the page of the tick's own reader of the feed, so that this reader looks it through whole.
const PAGE: usize = FEED_PAGE - FEED_PAGE / 16;

/// How far the removal is in this open Gate.
#[derive(Default)]
pub(crate) struct StandingAccess {
    left: Left,
    /// The newest commit when no row stood any more: the feed up to it may name rows that left.
    through: u64,
    /// The readers of the feed that looked further than their cursors stand, and how far.
    looked: BTreeMap<Vec<u8>, u64>,
}

impl StandingAccess {
    /// `reader` looked the feed through up to the commit `through`, found only the Gate's own in it,
    /// and moves its cursor by no commit of its own: the next commit of this work moves it there.
    pub(super) fn looked_through(&mut self, reader: Vec<u8>, through: u64) {
        if self.left != Left::Nothing {
            self.looked.insert(reader, through);
        }
    }
}

/// What is left to do.
#[derive(Clone, PartialEq, Eq)]
enum Left {
    /// The lines from this key of their table on, then the records.
    Lines { from: Vec<u8> },
    /// The records.
    Records,
    /// No row. The log and the image before it still carry them: compacted at this tick's upkeep.
    Carriers,
    /// No row, and the log is compacted; but a reader held the feed then (a paired machine that is
    /// behind), and the feed, which names every row that left, is in the image. The image is
    /// written once more when the feed is let go.
    FeedInTheImage,
    /// Nothing, until the next open.
    Nothing,
}

impl Default for Left {
    fn default() -> Left {
        Left::Lines { from: Vec::new() }
    }
}

/// True for a change of the feed that is the Gate's own and tells a reader nothing: a row of a
/// receipt, a row of the short numbers, or an access record that left. (A tick numbers the older rows
/// after its readers of the feed have read, so with those rows counted as news the next tick would
/// commit once more, with nothing due.)
pub(super) fn is_own(change: &FeedEntry) -> bool {
    let record_left = change.deleted && change.key.table == TABLE_OWNER_ACCESS;
    let of_the_numbers = super::model_ids::keeps_numbers(&change.key);
    record_left
        || of_the_numbers
        || is_receipt_kind(&change.kind)
        || crate::kinds::is_run_measure_kind(&change.kind)
        || crate::kinds::is_session_private_kind(&change.kind)
}

/// The moves of the cursors to where their readers looked, for a commit that lands now.
fn places(gate: &mut Gate, at: Moment) -> Vec<Op> {
    let looked = std::mem::take(&mut gate.standing_access.looked);
    let ahead = looked.into_iter().filter(|(reader, through)| {
        let cursor = gate.store.cursor(reader);
        cursor.is_some_and(|cursor| cursor.through < *through)
    });
    let moved = ahead.map(|(reader, through)| Op::Acknowledge {
        reader,
        through,
        at,
    });
    moved.collect()
}

/// The drain of [`WORK_STANDING_ACCESS`]: one page, in one commit.
pub(super) fn take_a_page_out(gate: &mut Gate, pass: &mut Pass<'_>) {
    let from = match &gate.standing_access.left {
        Left::Lines { from } => Some(from.clone()),
        Left::Records => None,
        Left::Carriers | Left::FeedInTheImage | Left::Nothing => return,
    };
    // No read depends on this work, so a line that waits at the door is answered first.
    let door = gate.door_waiting.as_ref();
    if door.is_some_and(|waits| waits.load(Ordering::SeqCst)) {
        pass.report.more = true;
        return;
    }
    // While more than a page waits for the tick's own reader of the feed, that reader goes first (its
    // step passes the page in this tick and says `more`): what a tick takes out is then looked
    // through in the same tick, and the feed of it is pruned before the image is written.
    let waiting = gate.store.read_feed(FEED_READER, FEED_PAGE);
    if waiting.is_ok_and(|page| page.through < gate.seq()) {
        return;
    }
    let view = gate.store.snapshot();
    let mut page = Batch::new();
    let mut looked = 0;
    let mut left = Left::Records;
    if let Some(from) = from {
        let lines = view.scan_range(&TABLE_RECEIPT_LINE_HERE, &from, None, PAGE);
        looked = lines.len();
        if let Some((last, _)) = lines.last().filter(|_| looked == PAGE) {
            // The key right after the last one.
            let from = [last.as_slice(), &[0]].concat();
            left = Left::Lines { from };
        }
        for (key, row) in lines {
            let line = row.read::<ReceiptLine>();
            if line.is_some_and(|line| line.key.table == TABLE_OWNER_ACCESS) {
                page = page.delete(RowKey::new(TABLE_RECEIPT_LINE_HERE, key));
            }
        }
    }
    if left == Left::Records {
        let room = PAGE - looked;
        let records = view.scan_range(&TABLE_OWNER_ACCESS, &[], None, room + 1);
        if records.len() <= room {
            left = Left::Carriers;
        }
        for (key, _) in records.into_iter().take(room) {
            page = page.delete(RowKey::new(TABLE_OWNER_ACCESS, key));
        }
    }
    let owed = !view.markers(&WORK_STANDING_ACCESS).is_empty();
    drop(view);
    let taken_out = page.wants.len();
    if taken_out > 0 {
        if !pass.take() {
            return;
        }
        if !owed {
            page = page.owe(WORK_STANDING_ACCESS, Vec::new());
        }
        let mut page = CoreCommit::new(gate, WORK_STANDING_ACCESS, b"page").batch(page);
        page.arrived = places(gate, pass.times.recording);
        match land(gate, page, pass.times) {
            Ok(done) => {
                pass.landed(done);
                pass.drained(taken_out);
            }
            // The place stays: the next tick takes the same page.
            Err(r) => return pass.refuse(r),
        }
    }
    if left == Left::Carriers {
        gate.standing_access.through = gate.seq();
        if taken_out == 0 && !owed {
            left = Left::Nothing;
        }
    }
    pass.report.more |= matches!(left, Left::Lines { .. } | Left::Records);
    gate.standing_access.left = left;
}

/// The part of the Store's upkeep before the prune of the feed: no row stands any more, and a
/// reader that looked through the last page has its cursor before it. One commit moves them all, so
/// that the prune lets the feed of the last page go too.
pub(super) fn pass_the_last_page(gate: &mut Gate, pass: &mut Pass<'_>) {
    let place = &gate.standing_access;
    let behind = |reader: &Vec<u8>| {
        let cursor = gate.store.cursor(reader);
        cursor.is_some_and(|cursor| cursor.through < place.through)
    };
    let gone = matches!(place.left, Left::Carriers | Left::FeedInTheImage);
    if !gone || !place.looked.keys().any(behind) {
        return;
    }
    let mut passed = CoreCommit::new(gate, WORK_STANDING_ACCESS, b"passed");
    passed.arrived = places(gate, pass.times.recording);
    match land(gate, passed, pass.times) {
        Ok(done) => pass.landed(done),
        Err(r) => pass.refuse(r),
    }
}

/// The part of the Store's upkeep after the prune of the feed: at the tick that took the last row
/// out the log is compacted at once, whatever its size, as an erase's sweep does, and the marker is
/// cleared. When a reader held the feed of the rows that left, the image was written with it: the
/// marker stays, and the same is done once more when the feed was let go.
pub(super) fn compact_behind_the_last(gate: &mut Gate, pass: &mut Pass<'_>) {
    let let_go = gate.store.feed_pruned_through() >= gate.standing_access.through;
    match gate.standing_access.left {
        Left::Carriers => {}
        Left::FeedInTheImage if let_go => {}
        _ => return,
    }
    if let Err(r) = crate::commit::compact_leaving_no_older(gate) {
        return pass.refuse(r);
    }
    if !let_go {
        gate.standing_access.left = Left::FeedInTheImage;
        return;
    }
    // Before the marker's clear: one that does not land is left to the next open, never compacted for
    // at every tick.
    gate.standing_access.left = Left::Nothing;
    let mut compacted = CoreCommit::new(gate, WORK_STANDING_ACCESS, b"compacted");
    for marker in gate.store.markers(&WORK_STANDING_ACCESS) {
        compacted = compacted.clear(marker);
    }
    match land(gate, compacted, pass.times) {
        Ok(done) => {
            pass.landed(done);
            pass.drained(1);
        }
        Err(r) => pass.refuse(r),
    }
}
