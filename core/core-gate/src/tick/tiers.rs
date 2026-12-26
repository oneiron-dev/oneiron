//! The tick's step for the tiers (objective 52, row `a-program-names-the-tier-of-a-thing`, piece A1: a large file
//! moves): THE MOVER. It walks the rows that use large files a page at a time, asks the core's port `store.tier_of`
//! of each page ([`crate::tier_of::ask`]: the one pack in force that fills it names the pairs, a packing and a
//! place, each thing is to be kept at), and moves each file it is told of by the Store's one way to move
//! (`WriteHandle::move_large`: every copy written, read back and hashed, switched in the list, then the old bytes
//! removed). It knows no pack and no tier's name.
//!
//! A row may use more large files than one, and it is kept at a tier only when EVERY file of it that may move is
//! there. The port is told one list of pairs for the row: those of its LEAST MOVED file ([`thing_of`]). A row told
//! other pairs has every file moved that is not at them, and a pass cut short (the budget, a line at the door) asks
//! the page again: the files it left are then the least moved. A file with a copy missing and a good one to write
//! it from is taken as the least moved before the last.
//!
//! Nobody fills the port: nothing is walked and nothing moves (the word index an ask was told is being made is made
//! all the same, [`texts::make_by_need`]). The ask refused (a policy that fails or never ends,
//! a held act, an answer that does not read): nothing moves and nothing is lost, and [`Gate::tiers_last_refused`]
//! says why. A thing told a pair the Store keeps no copy as stays as it is kept. Large bytes that more than one
//! use holds stay as they are kept: two things could name them two tiers.
//!
//! Piece A3, copies and the cold unit. A tier of several pairs keeps one copy for each pair, each a file of its
//! own. THE PORT IS TOLD THE PAIRS THE LIST NAMES, whether each copy opened at its last read or not: a thing stands
//! at its tier by its list, however it came there (a pin or the policy), and a copy that went bad takes it to no
//! other. A COPY THAT COUNTS AS MISSING (it did not open at a read, or a piece of it did not), beside a good one to
//! write it from, MAKES THE MOVER WRITE THE THING AGAIN, in whichever of a row's files it is ([`lacks_a_copy`]): at
//! the pairs the row is told, and at those the list names where the port told it no others. It is moved by the one
//! way to move like any other: every copy is written from the good one, read back and hashed, and only after the
//! switch the old files go. A missing copy is never a reason to remove or drop anything, and a round whose ask was
//! refused writes none again. A large file told a pair of ONE UNIT is a unit of its own, packed as the pair says;
//! the bodies of the rows of a project are gathered into one ([`texts`]). A unit of which a thing was opened wakes
//! whole at the next tick (`Store::wake_units`).
//!
//! The mover's own reads are no use of a thing: it reads through the Store's door for large bytes, which marks
//! no use, and it is handed no row's body. What it tells the port of a thing's time since its last use is the
//! core's own last use of it ([`crate::tier_of::last_use_of`]), which the acts that open the thing feed.

pub mod texts;

use super::Pass;
use crate::Gate;
use crate::tier_of::{Mover, copies_for, pair_kept, same_pairs};
use core_base::register::Refusal;
use core_pack_api::tier_of::{Asked, Pair, Space, Spot, Thing};
use core_rows::scope::Moment;
use core_rows::store::{BlobHash, RowKey, View};
use core_store::{CopyKept, CopyPair, LargeKept, Snapshot};
use std::collections::BTreeMap;

/// How many things one page of the walk asks the port of.
const PAGE_THINGS: usize = 64;
/// A round of the walk begins this long after the one before it ended, and this long after the open, on the
/// recording clock: the walk is background work, and a thing's age is counted in days.
pub(crate) const ROUND_MS: u64 = 60 * 60 * 1000;

/// Where the walk over the things that have large files stands. Memory of this open Gate only: after an open the
/// walk begins again.
#[derive(Default)]
pub(crate) struct Walk {
    /// The last row of the page before this one; `None`: the next page is the first of a round.
    after: Option<RowKey>,
    /// No round begins before this moment; `None` until the first tick after the open.
    next_round: Option<u64>,
    /// Why the last ask of the port moved nothing, when it was refused.
    refused: Option<Refusal>,
    /// The second walk, over every row kept as a row: a long text moves, and the word index (piece A2).
    texts: texts::TextWalk,
}

/// The files of one row that may move, in the order the mover takes them, each with the pairs it is kept at.
pub(crate) type Files = Vec<(BlobHash, Vec<Pair>)>;

/// What the port told of one page, and the files of the page's rows.
pub(crate) struct Told<'a> {
    pub(crate) files: &'a BTreeMap<RowKey, Files>,
    pub(crate) things: Vec<(RowKey, Vec<Pair>)>,
}

impl Mover for Told<'_> {
    fn told(&mut self, thing: &RowKey, pairs: &[Pair]) {
        self.things.push((thing.clone(), pairs.to_vec()));
    }

    fn keeps_elsewhere(&self, thing: &RowKey, pairs: &[Pair]) -> bool {
        let elsewhere = |(_, kept): &(BlobHash, Vec<Pair>)| !same_pairs(kept, pairs);
        self.files
            .get(thing)
            .is_some_and(|files| files.iter().any(elsewhere))
    }
}

impl Gate {
    /// Why the mover's last ask of `store.tier_of` moved nothing, when it was refused (a policy that failed or
    /// never ended, an answer that does not read); `None` once an ask was answered.
    pub fn tiers_last_refused(&self) -> Option<&Refusal> {
        self.tier_walk.refused.as_ref()
    }
}

/// The pairs a large file is kept at, as the list names them: one for each copy, also for one that counts as
/// missing. The file stands at its tier by its list; the mover writes a missing copy again ([`lacks_a_copy`]).
fn pairs_of(kept: &LargeKept) -> Vec<Pair> {
    let copies = kept.copies.iter();
    copies.map(|copy| pair_kept(&copy.pair)).collect()
}

/// True when one of `copies` counts as missing and another is good to write it from: the mover writes the thing
/// again, every copy. With no good copy there is nothing to write from, and the thing stays as the list names it.
fn lacks_a_copy(copies: &[CopyKept]) -> bool {
    let missing = copies.iter().filter(|copy| copy.missing).count();
    0 < missing && missing < copies.len()
}

/// The copies to write for one file kept as `kept`, given what the port told its row (if anything):
/// moves when the file's multiset of pairs differs from what it was told, else rewrites all listed
/// copies when one counts as missing beside a good copy.
pub(crate) fn copies_to_move(
    kept: &LargeKept,
    told: Option<&(Vec<Pair>, Vec<CopyPair>)>,
) -> Option<Vec<CopyPair>> {
    match told {
        Some((pairs, copies)) if !same_pairs(&pairs_of(kept), pairs) => Some(copies.clone()),
        _ if lacks_a_copy(&kept.copies) => Some(kept.copies.iter().map(|copy| copy.pair).collect()),
        _ => None,
    }
}

/// The thing the row at `key` is for the port, with the files of it that may move: its kind, its bytes not
/// packed, its age, the time since its last use, its World and project and the pairs it is kept at, which are
/// those of its LEAST MOVED file (of every file, where all are at one tier): one that lies as it was staged,
/// else the first that lacks a copy ([`lacks_a_copy`]), else the last. The mover takes a row's files in their
/// order, so a pass cut short left the last where they were, and a file added to the row lies as it was staged;
/// a copy may go missing in any of them. `None` for a row that is gone, or none of whose files may move.
fn thing_of(
    gate: &Gate,
    view: &Snapshot,
    key: &RowKey,
    hashes: &[BlobHash],
    now: Moment,
) -> Option<(Thing, Files)> {
    let row = view.get(key)?;
    let (mut bytes, mut staged, mut lacking, mut files) = (0, None, None, Files::new());
    for hash in hashes {
        if gate.store.blob_uses(hash) != 1 {
            continue;
        }
        let Some(large) = gate.store.large_kept(hash) else {
            continue;
        };
        bytes += large.plain_bytes;
        if !large.listed {
            staged.get_or_insert(files.len());
        }
        if lacks_a_copy(&large.copies) {
            lacking.get_or_insert(files.len());
        }
        files.push((*hash, pairs_of(&large)));
    }
    let least_moved = staged.or(lacking).or(files.len().checked_sub(1))?;
    let kept = files[least_moved].1.clone();
    let age_ms = now.0.saturating_sub(row.stamp.when.0);
    let thing = Thing {
        key: key.clone(),
        kind: row.kind.clone(),
        bytes,
        age_ms,
        unused_ms: unused_ms(gate, key, age_ms, now),
        place: row.place,
        kept,
        file: true,
        made_from_rows: false,
    };
    Some((thing, files))
}

/// Since the last use of the thing at `key`, in milliseconds: since an act was last handed it or wrote it, as the
/// core keeps it ([`crate::tier_of::last_use_of`], fed by the acts that open it), also through a close and an
/// open. The mover, a pass over the whole vault and a check are no use; a thing the core keeps no use of is
/// unused since it was made.
fn unused_ms(gate: &Gate, key: &RowKey, age_ms: u64, now: Moment) -> u64 {
    let used = crate::tier_of::last_use_of(gate, key);
    used.map_or(age_ms, |used| now.0.saturating_sub(used.0))
}

/// Each place's size and fill, as far as a Setting of this machine bounds it: memory by `store.memory_bytes`. A
/// place no Setting bounds is told with size 0 (the policy runs early at no such place); the folder's own disk is
/// not measured here.
fn spaces(gate: &Gate) -> Vec<Space> {
    use crate::tables::{Bytes, bytes_in_force, keys};
    let view = gate.store.snapshot();
    let size = match bytes_in_force(&view, &gate.tables.keys, &keys::MEMORY_BYTES, gate.machine) {
        Bytes::Most(bytes) => bytes,
        Bytes::Free | Bytes::Default => 0,
    };
    let held = gate.store.pages_held().map_or(0, |held| {
        held.page_bytes + held.first_key_bytes + held.filter_bytes + held.dictionary_bytes
    });
    let space = |spot, size, fill| Space { spot, size, fill };
    vec![space(Spot::Memory, size, held), space(Spot::Folder, 0, 0)]
}

/// The step: first the word index made again where an ask was told it is being made ([`texts::make_by_need`],
/// whoever fills the port), then one page of the walk over the rows that use large files, and one of the walk over
/// every row ([`texts`]), each when its round is due or under way.
pub(super) fn move_tiers(gate: &mut Gate, pass: &mut Pass<'_>) {
    // THE WHOLE UNIT WAKES: the first thing opened of a unit came at once, with its one piece; here the rest of the
    // unit is read, so the next thing of it asks the disk for nothing. A piece that does not open is told at the
    // read of its thing, not here.
    if pass.has_budget() {
        let _ = gate.store.wake_units();
    }
    texts::make_by_need(gate, pass);
    move_files(gate, pass);
    texts::move_texts(gate, pass);
}

/// One page of the walk over the rows that use large files, when a round is due or under way.
fn move_files(gate: &mut Gate, pass: &mut Pass<'_>) {
    let now = pass.times.recording;
    let next_round = *gate
        .tier_walk
        .next_round
        .get_or_insert(now.0.saturating_add(ROUND_MS));
    if gate.tier_walk.after.is_none() && now.0 < next_round {
        return;
    }
    // Exactly one pack in force fills the port, or nobody is asked: then nothing is walked.
    if !pass.has_budget() || crate::tier_of::fillers(gate) != 1 {
        return;
    }
    let view = gate.store.snapshot();
    let rows = view.rows_with_blobs(gate.tier_walk.after.as_ref(), PAGE_THINGS);
    let mut files: BTreeMap<RowKey, Files> = BTreeMap::new();
    let mut things = Vec::new();
    for (key, hashes) in &rows {
        if let Some((thing, moving)) = thing_of(gate, &view, key, hashes, now) {
            files.insert(key.clone(), moving);
            things.push(thing);
        }
    }
    drop(view);
    // Where the walk goes on: after this page, or with the next round once the last page is done.
    let after = match rows.len() == PAGE_THINGS {
        true => rows.last().map(|(key, _)| key.clone()),
        false => None,
    };
    let walked_on = |gate: &mut Gate, pass: &mut Pass<'_>| {
        match &after {
            Some(_) => pass.report.more = true,
            None => gate.tier_walk.next_round = Some(now.0.saturating_add(ROUND_MS)),
        }
        gate.tier_walk.after = after.clone();
    };
    if things.is_empty() {
        return walked_on(gate, pass);
    }
    let asked = Asked {
        things,
        spaces: spaces(gate),
    };
    let mut told = Told {
        files: &files,
        things: Vec::new(),
    };
    gate.tier_walk.refused = crate::tier_of::ask(gate, &asked, &mut told, pass.times).err();
    if gate.tier_walk.refused.is_some() {
        // Nothing moves and nothing is lost, and no copy is written again on an answer that does not read: the
        // walk goes on, and the next round asks again.
        return walked_on(gate, pass);
    }
    // The copies each row is told. A row told a pair the Store keeps no copy as stays as it is kept, like one the
    // port told nothing of.
    let told = told.things.into_iter();
    let told: BTreeMap<RowKey, (Vec<Pair>, Vec<CopyPair>)> = told
        .filter_map(|(key, pairs)| copies_for(&pairs).map(|copies| (key, (pairs, copies))))
        .collect();
    for (key, moving) in &files {
        let told = told.get(key);
        for (hash, _) in moving {
            // The file as the Store keeps it now. Not at the pairs its row is told: it moves there. At them, or
            // its row told none: where it lacks a copy it is written again at the pairs the list names.
            let Some(kept) = gate.store.large_kept(hash) else {
                continue;
            };
            let Some(copies) = copies_to_move(&kept, told) else {
                continue;
            };
            if !pass.take() {
                // The budget ran out, or a line waits at the door: this page is asked again at the next tick, and
                // the files of this row that did not move are told then as its least moved.
                return;
            }
            match gate.writer.handle.move_large(hash, &copies, now) {
                Ok(_) => pass.drained(1),
                Err(refusal) => pass.refuse(refusal),
            }
        }
    }
    walked_on(gate, pass);
}
