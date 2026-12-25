//! The mover's second walk (objective 52, piece A2 of the cut: a long text moves, and the word index is made
//! again). Beside the walk over the rows that use large files it walks EVERY row kept as a row, a page at a time,
//! and asks the same port of each page: a thing here is the body of one row. The key, the place, the stamp and
//! the kind of a row stay in its page whatever it is told; its body leaves the page for a file of bodies packed as
//! the folder pair it is told (`WriteHandle::move_texts`, the Store's one way to move a text), or comes back.
//!
//! A body in the page of its row is told to the port as kept at ONE pair the core fixes for it ([`IN_PAGE`]): zstd
//! at level 3 in pieces of 64 KiB, in the folder. It is the name the port and the mover share for "in its page"
//! (the pages themselves are packed by the Store's own number); a thing told that pair lies in its page, and one
//! told another folder pair lies in a file of bodies packed so. The pack that names the tiers decides which bodies
//! are too small to move: the mover asks of every body that is not empty, and opens none to ask.
//!
//! When the walk over the rows has gone round, the port is asked ONE more thing: the Store's word index (the
//! inverted index over the documents the list rows give), of a kind under `memory.index.words`, made from rows. Told a pair
//! in memory it is kept, and made again where it was let go; told no pair in memory it is let go, and an ask that
//! needs it is answered from the documents one by one (above [`ONE_BY_ONE_MOST`] of them it ends
//! `store.word_index_being_made`). Only this one answer a round lets it go, a round is an hour after the one before,
//! and an index let go is told to the port as kept where it was last told: the same answer twice changes nothing.
//!
//! The word `store.word_index_being_made` is a promise, and the ask that is told it makes the making due (row
//! `the-word-index-is-made-again-when-an-ask-needs-it`): with the word it leaves the mark "needed", memory of this
//! open Gate as the index let go is (`commit::nothing_unread`; a read writes nothing to the store), and the mover's
//! next step with budget makes the index again before anything else it does ([`make_by_need`]). No round is waited
//! for and the port is not asked: it holds whoever fills the port, and when nobody does. The port is asked at the
//! round's end as before, of an index that is here, and may let it go again. At or below [`ONE_BY_ONE_MOST`] nothing
//! changes: the ask is answered, no mark is left and nothing is made. So a round sees at most one letting go and at
//! most one making by need, and the two never chase each other.
//!
//! Piece A3, copies and the cold unit. A body is kept at EVERY folder pair it is told, one copy for each, in their
//! order (`WriteHandle::move_texts_to`). The port is told every pair the list names for a body, also that of a copy
//! that counts as missing: the body stands at its tier by its list. One that lacks a copy (`lacks_a_copy`: a copy
//! missing, and a good one to write it from) moves like any other, so the copy is written again: at the pairs it is
//! told, and at those the list names where the port told it no others (a page the port refused moves none). Told a
//! pair that packs as ONE UNIT, a body is gathered with every body of its unit told the same pairs: THE UNIT IS THE
//! PROJECT of the row's place, and the World where the place names no project. A unit moves once the round's last
//! page was asked, when a body of it is not kept as told or its bodies lie in more than one file: all of them then
//! move into one file, packed as told. The port tells only a thing that is to be kept otherwise: a body it leaves
//! where it is, kept packed as one unit, is a body of its unit still, so a body that comes to a unit later takes
//! the whole unit into one file with it. A round in which the port refused a page moves no unit, and no body of a
//! unit that lies in one file as told is opened.

use super::{PAGE_THINGS, ROUND_MS, lacks_a_copy, spaces};
use crate::Gate;
use crate::tick::Pass;
use crate::tier_of::{Mover, copies_for, pair_kept};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_pack_api::tier_of::{Asked, Codec, Packing, Pair, Spot, Thing};
use core_rows::scope::Axis;
use core_rows::store::RowKey;
use core_store::{CopyPacking, CopyPair, CopyPlace, PackCodec};
use std::collections::{BTreeMap, BTreeSet};

/// The pair a body in the page of its row is told to the port as kept at.
pub const IN_PAGE: Pair = Pair {
    packing: Packing {
        codec: Codec::Zstd,
        level: 3,
        piece_bytes: 64 * 1024,
        one_unit: false,
    },
    spot: Spot::Folder,
};
/// The pair the word index is told to the port as kept at while it is here: in memory, not packed.
pub const IN_MEMORY: Pair = Pair {
    packing: Packing {
        codec: Codec::Plain,
        level: 0,
        piece_bytes: 0,
        one_unit: false,
    },
    spot: Spot::Memory,
};
/// The kind the word index is told to the port with (the kind of its postings, under `memory.index.words`), and
/// the table of its one thing.
pub const WORD_INDEX: Name = Name::new("memory.index.words.posting");
/// While the word index is let go, an ask reads at most this many documents one by one.
pub const ONE_BY_ONE_MOST: u64 = 1 << 16;

/// The bodies told to move wait until so many bytes of them wait, or so many bodies, or the round's last page
/// is asked: then those told one packing move together, into one file of bodies.
const TOGETHER_BYTES: u64 = 8 * 1024 * 1024;
const TOGETHER_MOST: usize = 4096;

/// Where the walk over the rows stands. Memory of this open Gate only.
#[derive(Default)]
pub(crate) struct TextWalk {
    /// The last row of the page before this one; `None`: the next page is the first of a round.
    after: Option<RowKey>,
    /// True from the first page of a round until its last ask is answered.
    under_way: bool,
    /// No round begins before this moment; `None` until the first tick after the open.
    next_round: Option<u64>,
    /// How many rounds ended since the open.
    rounds: u64,
    /// The word index is let go: the pairs it was told last, and the bytes it held.
    words_away: Option<(Vec<Pair>, u64)>,
    /// The mark "needed": an ask was told `store.word_index_being_made` since the mover last looked, and its next
    /// step with budget makes the word index again ([`make_by_need`]).
    needed: bool,
    /// How many times since the open the port's answer at a round's end let the word index go, and how many times
    /// the mover made it again because an ask needed it ([`Gate::word_index_moves`]).
    let_go: u64,
    made_by_need: u64,
    /// True once the last page of this round was asked: what waits moves, then the word index is asked.
    walked: bool,
    /// The bodies told to move that wait, by the packings each was told, one copy for each (none: back into
    /// its page), and the bytes of them.
    waiting: BTreeMap<Vec<CopyPacking>, Vec<RowKey>>,
    waiting_bytes: u64,
    /// The units of this round: the bodies told packings of one unit, by their unit and those packings.
    units: BTreeMap<(UnitOf, Vec<CopyPacking>), Unit>,
    /// True when the port refused a page of this round: no unit moves on half an answer.
    units_void: bool,
}

/// The unit a body told a packing of one unit belongs to: its World, and its project where its place names one.
type UnitOf = (Id, Option<Id>);

/// The bodies of one unit, as a round found them.
#[derive(Default)]
struct Unit {
    keys: Vec<RowKey>,
    /// The files of bodies they lie in (`None`: in the page of its row).
    files: BTreeSet<Option<String>>,
    /// True when a body of it is not kept as the unit is told.
    unsettled: bool,
}

/// How one body of a page is kept, as the core knows it.
struct Kept {
    /// The pairs of its copies as the list names them, in the order a read takes them.
    pairs: Vec<CopyPair>,
    /// True when a copy of it counts as missing and another is good to write it from.
    lacks: bool,
    bytes: u64,
    file: Option<String>,
    unit: UnitOf,
}

/// What the port told of one page.
#[derive(Default)]
struct Told(Vec<(RowKey, Vec<Pair>)>);

impl Mover for Told {
    fn told(&mut self, thing: &RowKey, pairs: &[Pair]) {
        self.0.push((thing.clone(), pairs.to_vec()));
    }
}

impl Gate {
    /// How many rounds of the mover's walk over the rows (and its ask of the word index) ended since the open.
    pub fn text_rounds(&self) -> u64 {
        self.tier_walk.texts.rounds
    }

    /// How many times since the open the port's answer at a round's end let the word index go, and how many times
    /// the mover made it again because an ask was told `store.word_index_being_made` ([`make_by_need`]): a round
    /// sees at most one of each.
    pub fn word_index_moves(&self) -> (u64, u64) {
        let texts = &self.tier_walk.texts;
        (texts.let_go, texts.made_by_need)
    }

    /// An ask is told `store.word_index_being_made` (`commit::nothing_unread`): with the word it leaves the mark
    /// "needed", and the mover's next step with budget makes the word index again ([`make_by_need`]). Memory of
    /// this open Gate: nothing is written.
    pub(crate) fn word_index_needed(&mut self) {
        self.tier_walk.texts.needed = true;
    }

    /// Lets the word index go as the mover does when the port tells it no pair in memory, with `one_by_one_most`
    /// the most documents an ask reads one by one while it is away (the mover's own is [`ONE_BY_ONE_MOST`]): the
    /// laboratory's way to the answer above that limit in a vault of a few hundred documents (objective 52, piece
    /// A2, its fix-hold). An index the mover let go already only takes the new limit; one let go here is told to
    /// the port at the next round as kept where it was last told. Gives the bytes let go. Nothing is written.
    #[doc(hidden)]
    pub fn let_go_of_word_index(
        &mut self,
        one_by_one_most: u64,
    ) -> Result<u64, core_base::register::Refusal> {
        let bytes = self.writer.handle.let_go_of_word_index(one_by_one_most)?;
        let texts = &mut self.tier_walk.texts;
        if texts.words_away.is_none() {
            texts.words_away = Some((vec![IN_MEMORY], bytes));
        }
        Ok(bytes)
    }
}

/// The key of the one thing the word index is for the port.
pub fn word_index_thing() -> RowKey {
    RowKey::new(WORD_INDEX, Vec::new())
}

fn in_page() -> Option<CopyPair> {
    let packing = CopyPacking::new(
        PackCodec::Zstd,
        IN_PAGE.packing.level,
        IN_PAGE.packing.piece_bytes,
        false,
    )?;
    Some(CopyPair {
        packing,
        place: CopyPlace::Folder,
    })
}

/// The making by need, the first thing of the mover's step: an ask was told `store.word_index_being_made` and left
/// the mark "needed", so the word index is made again from the documents the list rows give, as an open makes it
/// (the landed `WriteHandle::make_word_index_again`; nothing is written). No round is waited for and the port is
/// not asked, so it holds whoever fills the port, and when nobody does. An index that is here takes the mark away
/// and nothing is made; with no budget left, or a line waiting at the door, the mark waits for the next step.
pub(super) fn make_by_need(gate: &mut Gate, pass: &mut Pass<'_>) {
    if !gate.tier_walk.texts.needed {
        return;
    }
    if gate.store.word_index_kept().here {
        gate.tier_walk.texts.needed = false;
        return;
    }
    if !pass.take() {
        return;
    }
    gate.tier_walk.texts.needed = false;
    match gate.writer.handle.make_word_index_again() {
        Ok(()) => {
            let walk = &mut gate.tier_walk.texts;
            walk.words_away = None;
            walk.made_by_need += 1;
            pass.drained(1);
        }
        Err(refusal) => pass.refuse(refusal),
    }
}

/// The step: one page of the walk over the rows, when a round is due or under way; after the last page, the ask
/// of the word index.
pub(super) fn move_texts(gate: &mut Gate, pass: &mut Pass<'_>) {
    let now = pass.times.recording;
    let walk = &mut gate.tier_walk.texts;
    let next_round = *walk
        .next_round
        .get_or_insert(now.0.saturating_add(ROUND_MS));
    if !walk.under_way && now.0 < next_round {
        return;
    }
    // Exactly one pack in force fills the port, or nobody is asked: then nothing is walked.
    if !pass.has_budget() || crate::tier_of::fillers(gate) != 1 {
        return;
    }
    let Some(in_page) = in_page() else {
        return;
    };
    gate.tier_walk.texts.under_way = true;
    if !gate.tier_walk.texts.walked {
        ask_of_a_page(gate, pass, in_page);
    }
    let walk = &gate.tier_walk.texts;
    let things: usize = walk.waiting.values().map(Vec::len).sum();
    let due = walk.walked || walk.waiting_bytes >= TOGETHER_BYTES || things >= TOGETHER_MOST;
    if (due && !move_waiting(gate, pass)) || !gate.tier_walk.texts.walked {
        pass.report.more = true;
        return;
    }
    ask_of_the_word_index(gate, pass);
    let walk = &mut gate.tier_walk.texts;
    walk.under_way = false;
    walk.walked = false;
    walk.next_round = Some(now.0.saturating_add(ROUND_MS));
    walk.rounds += 1;
}

/// Moves what waits, the bodies told the same packings together: one file of bodies for each copy holds them.
/// Then, once the round's last page was asked, each unit that does not lie in one file as it is told: all its
/// bodies into one. False when the budget ran out or a line waits at the door: what was not moved waits for the
/// next tick.
fn move_waiting(gate: &mut Gate, pass: &mut Pass<'_>) -> bool {
    let now = pass.times.recording;
    while let Some((packings, keys)) = gate.tier_walk.texts.waiting.pop_first() {
        if !pass.take() {
            gate.tier_walk.texts.waiting.insert(packings, keys);
            return false;
        }
        match gate.writer.handle.move_texts_to(&keys, &packings, now) {
            Ok(moved) => pass.drained(moved.moved as usize),
            Err(refusal) => pass.refuse(refusal),
        }
    }
    gate.tier_walk.texts.waiting_bytes = 0;
    if !gate.tier_walk.texts.walked {
        // Only the round's last page says which bodies a unit has.
        return true;
    }
    if std::mem::take(&mut gate.tier_walk.texts.units_void) {
        gate.tier_walk.texts.units.clear();
    }
    while let Some((of, unit)) = gate.tier_walk.texts.units.pop_first() {
        if !unit.unsettled && unit.files.len() <= 1 {
            continue;
        }
        if !pass.take() {
            gate.tier_walk.texts.units.insert(of, unit);
            return false;
        }
        match gate.writer.handle.move_texts_to(&unit.keys, &of.1, now) {
            Ok(moved) => pass.drained(moved.moved as usize),
            Err(refusal) => pass.refuse(refusal),
        }
    }
    true
}

/// One page of the walk over the rows: the port is asked of the bodies of its rows, and those told another
/// folder pair than the one they are kept at wait to be moved.
fn ask_of_a_page(gate: &mut Gate, pass: &mut Pass<'_>, in_page: CopyPair) {
    let now = pass.times.recording;
    let view = gate.store.snapshot();
    let rows = view.texts_after(gate.tier_walk.texts.after.as_ref(), PAGE_THINGS);
    let mut kept_at: BTreeMap<RowKey, Kept> = BTreeMap::new();
    let mut things = Vec::new();
    for (key, row, bytes, away) in &rows {
        if *bytes == 0 || !crate::tier_of::is_a_thing(key) {
            continue;
        }
        // How the body is kept, as the core knows it: no body is opened to say so. Every pair the list names,
        // also that of a copy that counts as missing: the body stands at its tier by its list.
        let (pairs, file, lacks) = match away {
            true => {
                let Some(kept) = view.text_kept(key) else {
                    continue;
                };
                let pairs: Vec<CopyPair> = kept.copies.iter().map(|copy| copy.pair).collect();
                (pairs, kept.file, lacks_a_copy(&kept.copies))
            }
            false => (vec![in_page], None, false),
        };
        if pairs.is_empty() {
            continue;
        }
        let project = match row.place.project {
            Axis::One(project) => Some(project),
            Axis::Whole => None,
        };
        let age_ms = now.0.saturating_sub(row.stamp.when.0);
        let used = crate::tier_of::last_use_of_row(gate, &view, key, row);
        things.push(Thing {
            key: key.clone(),
            kind: row.kind.clone(),
            bytes: *bytes,
            age_ms,
            unused_ms: now.0.saturating_sub(used.0),
            place: row.place,
            kept: pairs.iter().map(pair_kept).collect(),
            file: false,
            made_from_rows: false,
        });
        let kept = Kept {
            pairs,
            lacks,
            bytes: *bytes,
            file,
            unit: (row.place.world, project),
        };
        kept_at.insert(key.clone(), kept);
    }
    drop(view);
    let after = match rows.len() == PAGE_THINGS {
        true => rows.last().map(|(key, ..)| key.clone()),
        false => None,
    };
    if !things.is_empty() {
        let asked = Asked {
            things,
            spaces: spaces(gate),
        };
        let mut told = Told::default();
        let answered = crate::tier_of::ask(gate, &asked, &mut told, pass.times);
        // Refused: nothing moves and nothing is lost. The walk goes on, and the next round asks again.
        let refused = answered.is_err();
        gate.tier_walk.texts.units_void |= refused;
        gate.tier_walk.refused = answered.err();
        for (key, pairs) in told.0 {
            let in_folder = pairs.iter().filter(|pair| pair.spot == Spot::Folder);
            let folder: Vec<Pair> = in_folder.cloned().collect();
            // A pair the Store keeps no copy as: the body stays as it is.
            let Some(to) = copies_for(&folder).filter(|copies| !copies.is_empty()) else {
                continue;
            };
            let Some(kept) = kept_at.remove(&key) else {
                continue;
            };
            // One copy for each folder pair it is told; the one pair of "in its page": no copy, the page.
            let packings: Vec<CopyPacking> = match to[..] == [in_page] {
                true => Vec::new(),
                false => to.iter().map(|copy| copy.packing).collect(),
            };
            let walk = &mut gate.tier_walk.texts;
            if packings.first().is_some_and(|packing| packing.one_unit()) {
                let unit = walk.units.entry((kept.unit, packings)).or_default();
                unit.unsettled |= kept.pairs != to || kept.lacks;
                unit.files.insert(kept.file);
                unit.keys.push(key);
                continue;
            }
            if kept.pairs == to && !kept.lacks {
                continue;
            }
            walk.waiting.entry(packings).or_default().push(key);
            walk.waiting_bytes = walk.waiting_bytes.saturating_add(kept.bytes);
        }
        // A body the port leaves where it is, kept packed as one unit, is a body of its unit still. One that
        // lacks a copy is written again at the pairs the list names: its whole unit, or with the bodies that wait.
        // A page the port refused moves nothing.
        for (key, kept) in kept_at {
            let packings: Vec<CopyPacking> = kept.pairs.iter().map(|pair| pair.packing).collect();
            let lacks = kept.lacks && !refused;
            let walk = &mut gate.tier_walk.texts;
            if packings.first().is_some_and(|packing| packing.one_unit()) {
                let unit = walk.units.entry((kept.unit, packings)).or_default();
                unit.unsettled |= lacks;
                unit.files.insert(kept.file);
                unit.keys.push(key);
            } else if lacks {
                walk.waiting.entry(packings).or_default().push(key);
                walk.waiting_bytes = walk.waiting_bytes.saturating_add(kept.bytes);
            }
        }
    }
    let walk = &mut gate.tier_walk.texts;
    walk.walked = after.is_none();
    walk.after = after;
}

/// The last ask of a round: the word index, one thing made from rows.
fn ask_of_the_word_index(gate: &mut Gate, pass: &mut Pass<'_>) {
    let index = gate.store.word_index_kept();
    let (kept, bytes) = match (&gate.tier_walk.texts.words_away, index.here) {
        (Some((pairs, bytes)), false) => (pairs.clone(), *bytes),
        _ => (vec![IN_MEMORY], index.bytes),
    };
    if index.here {
        gate.tier_walk.texts.words_away = None;
    }
    if bytes == 0 {
        return;
    }
    let thing = Thing {
        key: word_index_thing(),
        kind: WORD_INDEX,
        bytes,
        age_ms: 0,
        unused_ms: 0,
        place: core_vault::log::log_place(),
        kept,
        file: false,
        made_from_rows: true,
    };
    let asked = Asked {
        things: vec![thing],
        spaces: spaces(gate),
    };
    let mut told = Told::default();
    match crate::tier_of::ask(gate, &asked, &mut told, pass.times) {
        Ok(_) => gate.tier_walk.refused = None,
        Err(refusal) => gate.tier_walk.refused = Some(refusal),
    }
    for (_, pairs) in told.0 {
        let in_memory = pairs.iter().any(|pair| pair.spot == Spot::Memory);
        let done = match (in_memory, index.here) {
            // Told a pair in memory and let go: it is made again from the documents the list rows gave.
            (true, false) => {
                let made = gate.writer.handle.make_word_index_again();
                made.map(|()| gate.tier_walk.texts.words_away = None)
            }
            // Told no pair in memory: it is let go, and kept from here on as it was told.
            (false, true) => {
                let let_go = gate.writer.handle.let_go_of_word_index(ONE_BY_ONE_MOST);
                let_go.map(|bytes| {
                    let walk = &mut gate.tier_walk.texts;
                    walk.words_away = Some((pairs, bytes));
                    walk.let_go += 1;
                })
            }
            (false, false) => {
                if let Some(away) = &mut gate.tier_walk.texts.words_away {
                    away.0 = pairs;
                }
                Ok(())
            }
            (true, true) => Ok(()),
        };
        match done {
            Ok(()) => pass.drained(1),
            Err(refusal) => pass.refuse(refusal),
        }
    }
}
