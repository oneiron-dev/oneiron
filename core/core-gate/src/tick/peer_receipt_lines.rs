//! Row arrivals-name-no-peer-receipt-rows: the lines that stayed on this machine
//! (`gate.receipt_line_here`) and name a row of the Gate's own receipts leave the store a page a
//! tick. The builds before the row wrote one for every row of every receipt that came in from
//! another machine. The receipts themselves, and the line of every other row, stand.
//!
//! What is owed, what a page costs and when the log is compacted are as [`super::standing_access`]
//! says of the access records: looked for from the start, once, after an open and after an archive
//! was brought in; a vault that holds none is not written to; a page is one commit, however many
//! read the feed, for a line that left is the Gate's own to each of them
//! ([`super::standing_access::is_own`]). No commit names a receipt's row any more
//! (`commit::receipt::changed`), so none of these lines comes in behind the walk.
//!
//! The two works take turns. A reader of the feed passes a commit that has another behind it by a
//! commit of its own, so in a tick in which a page of the access records left, none leaves here.
//!
//! The marker [`WORK_PEER_RECEIPT_LINES`] is owed in the first commit that takes a page out and is
//! cleared once the log was compacted behind the last, so a stop between the two still compacts
//! after the next open.

use super::waits::{FEED_PAGE, FEED_READER};
use super::{CoreCommit, Pass, land};
use crate::Gate;
use crate::commit::ReceiptLine;
use crate::kinds::{
    TABLE_RECEIPT_LINE_HERE, WORK_PEER_RECEIPT_LINES, WORK_STANDING_ACCESS, is_receipt_kind,
};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Op, RowKey, View};
use std::collections::BTreeMap;
use std::sync::atomic::Ordering;

/// The most lines one tick looks at here, so the most it takes out. With the few rows of its
/// receipt a page stays below the page of the tick's own reader of the feed, so that this reader
/// looks it through whole.
const PAGE: usize = FEED_PAGE - FEED_PAGE / 16;

/// How far the removal is in this open Gate.
#[derive(Default)]
pub(crate) struct PeerReceiptLines {
    left: Left,
    /// The newest commit when no such line stood any more: the feed up to it may name lines that left.
    through: u64,
    /// The readers of the feed that looked further than their cursors stand, and how far.
    looked: BTreeMap<Vec<u8>, u64>,
}

impl PeerReceiptLines {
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
    /// The lines from this key of their table on.
    Lines { from: Vec<u8> },
    /// No line. The log and the image before it still carry them: compacted at this tick's upkeep.
    Carriers,
    /// No line, and the log is compacted; but a reader held the feed then (a paired machine that is
    /// behind), and the feed, which names every line that left, is in the image. The image is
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

/// True for a line that names a row of the Gate's own receipts, told by the one list of their kinds.
fn names_a_receipts_row(line: &ReceiptLine) -> bool {
    is_receipt_kind(&line.kind) || is_receipt_kind(&line.key.table)
}

/// The moves of the cursors to where their readers looked, for a commit that lands now.
fn places(gate: &mut Gate, at: Moment) -> Vec<Op> {
    let looked = std::mem::take(&mut gate.peer_receipt_lines.looked);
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

/// The drain of [`WORK_PEER_RECEIPT_LINES`]: one page, in one commit.
pub(super) fn take_a_page_out(gate: &mut Gate, pass: &mut Pass<'_>) {
    let Left::Lines { from } = gate.peer_receipt_lines.left.clone() else {
        return;
    };
    // No read depends on this work, so a line that waits at the door is answered first. And one page
    // leaves in a tick: where it was one of the access records, this work goes on in the next.
    let door = gate.door_waiting.as_ref();
    let door_waits = door.is_some_and(|waits| waits.load(Ordering::SeqCst));
    let mut landed = pass.report.receipts.iter();
    if door_waits || landed.any(|receipt| receipt.verb == WORK_STANDING_ACCESS) {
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
    let mut lines = view.scan_range(&TABLE_RECEIPT_LINE_HERE, &from, None, PAGE + 1);
    // The line behind the page is where the next tick goes on. With none this page is the last, and
    // the tick that takes the last line out knows that it did.
    let next = if lines.len() > PAGE {
        lines.pop()
    } else {
        None
    };
    let mut left = next.map_or(Left::Carriers, |(from, _)| Left::Lines { from });
    let mut page = Batch::new();
    for (key, row) in lines {
        let line = row.read::<ReceiptLine>();
        if line.as_ref().is_some_and(names_a_receipts_row) {
            page = page.delete(RowKey::new(TABLE_RECEIPT_LINE_HERE, key));
        }
    }
    let owed = !view.markers(&WORK_PEER_RECEIPT_LINES).is_empty();
    drop(view);
    let taken_out = page.wants.len();
    if taken_out > 0 {
        if !pass.take() {
            return;
        }
        if !owed {
            page = page.owe(WORK_PEER_RECEIPT_LINES, Vec::new());
        }
        let mut page = CoreCommit::new(gate, WORK_PEER_RECEIPT_LINES, b"page").batch(page);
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
        gate.peer_receipt_lines.through = gate.seq();
        if taken_out == 0 && !owed {
            left = Left::Nothing;
        }
    }
    pass.report.more |= matches!(left, Left::Lines { .. });
    gate.peer_receipt_lines.left = left;
}

/// The part of the Store's upkeep before the prune of the feed: no line stands any more, and a
/// reader that looked through the last page has its cursor before it. One commit moves them all, so
/// that the prune lets the feed of the last page go too.
pub(super) fn pass_the_last_page(gate: &mut Gate, pass: &mut Pass<'_>) {
    let place = &gate.peer_receipt_lines;
    let behind = |reader: &Vec<u8>| {
        let cursor = gate.store.cursor(reader);
        cursor.is_some_and(|cursor| cursor.through < place.through)
    };
    let gone = matches!(place.left, Left::Carriers | Left::FeedInTheImage);
    if !gone || !place.looked.keys().any(behind) {
        return;
    }
    let mut passed = CoreCommit::new(gate, WORK_PEER_RECEIPT_LINES, b"passed");
    passed.arrived = places(gate, pass.times.recording);
    match land(gate, passed, pass.times) {
        Ok(done) => pass.landed(done),
        Err(r) => pass.refuse(r),
    }
}

/// The part of the Store's upkeep after the prune of the feed: at the tick that took the last line
/// out the log is compacted at once, whatever its size, and the marker is cleared. When a reader
/// held the feed of the lines that left, the image was written with it: the marker stays, and the
/// same is done once more when the feed was let go.
pub(super) fn compact_behind_the_last(gate: &mut Gate, pass: &mut Pass<'_>) {
    let let_go = gate.store.feed_pruned_through() >= gate.peer_receipt_lines.through;
    match gate.peer_receipt_lines.left {
        Left::Carriers => {}
        Left::FeedInTheImage if let_go => {}
        _ => return,
    }
    // Respect N4=B receipt retention policy across compaction: `retain_with_compaction` preserves
    // all stored v2 proofs and place openings; `explicit_unavailable` writes explicit unavailability
    // tombstones before pruning proofs below the compaction horizon (never silently faking verification).
    if gate.group_commit_policy().retention
        == crate::tables::ReceiptRetentionPolicy::ExplicitUnavailable
        && gate.peer_receipt_lines.through > 0
        && let Err(r) =
            gate.compact_group_proofs_under_policy(gate.peer_receipt_lines.through, pass.times)
    {
        return pass.refuse(r);
    }
    if let Err(r) = crate::commit::compact_leaving_no_older(gate) {
        return pass.refuse(r);
    }
    if !let_go {
        gate.peer_receipt_lines.left = Left::FeedInTheImage;
        return;
    }
    // Before the marker's clear: one that does not land is left to the next open, never compacted for
    // at every tick.
    gate.peer_receipt_lines.left = Left::Nothing;
    let mut compacted = CoreCommit::new(gate, WORK_PEER_RECEIPT_LINES, b"compacted");
    for marker in gate.store.markers(&WORK_PEER_RECEIPT_LINES) {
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

/// Scrubs local receipt-line and place-opening derivatives bound to `erased` rows, keeping
/// non-erased v2 receipt proofs intact while ensuring erased derivatives never linger locally.
pub(crate) fn scrub_erased_derivatives(
    gate: &mut Gate,
    erased: &[RowKey],
    times: crate::types::Times,
) -> Result<usize, core_base::register::Refusal> {
    if erased.is_empty() {
        return Ok(0);
    }
    let view = gate.store.snapshot();
    let erased_set: std::collections::BTreeSet<&RowKey> = erased.iter().collect();
    let mut batch = Batch::new();
    let mut affected_places: std::collections::BTreeSet<(
        crate::types::ReceiptId,
        core_rows::scope::Place,
    )> = std::collections::BTreeSet::new();

    for (raw_key, row) in view.scan(&TABLE_RECEIPT_LINE_HERE, b"") {
        if let Some(line) = row.read::<ReceiptLine>()
            && erased_set.contains(&line.key)
        {
            affected_places.insert((line.receipt, row.place));
            batch = batch.delete(RowKey::new(TABLE_RECEIPT_LINE_HERE, raw_key));
        }
    }
    for (_, row) in view.scan(&crate::kinds::TABLE_RECEIPT_LINE, b"") {
        if let Some(line) = row.read::<ReceiptLine>()
            && erased_set.contains(&line.key)
        {
            affected_places.insert((line.receipt, row.place));
        }
    }
    for (receipt_id, place) in &affected_places {
        for (raw_key, opening_row) in view.scan(
            &crate::commit::TABLE_RECEIPT_PLACE_OPENING,
            &receipt_id.0.to_stored(),
        ) {
            if opening_row.place == *place {
                batch = batch.delete(RowKey::new(
                    crate::commit::TABLE_RECEIPT_PLACE_OPENING,
                    raw_key,
                ));
            }
        }
    }
    drop(view);

    let scrubbed = batch.wants.len();
    if scrubbed > 0 {
        let commit = CoreCommit::new(gate, WORK_PEER_RECEIPT_LINES, b"scrub_erased").batch(batch);
        land(gate, commit, times)?;
    }
    if !affected_places.is_empty() {
        let pairs: Vec<_> = affected_places.into_iter().collect();
        gate.record_erased_receipt_places(&pairs);
    }
    Ok(scrubbed)
}
