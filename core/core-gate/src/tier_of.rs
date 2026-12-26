//! Objective 52, the first half (`who-names-the-tier-of-a-thing`): the core's asker of its port `store.tier_of`, and
//! the last use of a thing as the core holds it.
//!
//! [`ask`]: the Store hands a page of its things ([`Asked`]). The core finds the ONE entry of the tables in force that
//! fills the port's operation, asks it as that pack's own act under its own Grant ([`Origin::Asked`]), and tells a
//! [`Mover`] the pairs it was told, for the things it asked about and for no other. It knows no pack and no tier's
//! name: it reads the tables for the line, never a name. Nobody fills the port, or two packs do: nobody is asked and
//! nothing moves. A page that does not fit, a refusal, a held act and an answer that does not read move nothing. A
//! thing told no pair, told the pairs it is kept at, or told memory alone when its header does not say "made from
//! rows", is not told on: every other thing keeps a copy in the folder. A page names ONE list of pairs for a thing,
//! and a row may have more files than one: a thing told the pairs the page names is told on all the same while its
//! mover keeps a file of it elsewhere ([`Mover::keeps_elsewhere`]). The move itself is the tick's step
//! `crate::tick::tiers`, the mover; a test's mover is a stand-in that records what it is told.
//!
//! [`LastUse`]: when each thing was last used, held in memory and handed out to be written in batches. A pass over the
//! whole vault, the mover and a check are no use.
//!
//! The feeder (row `the-last-use-of-a-thing-is-fed-by-the-acts-that-open-it`): an act that is handed a thing's content
//! (a row its narrowed view gives its body; a file's bytes are given through their row) uses it ([`fed`]); an act
//! that writes it uses it too, and the row's own stamp keeps when. A row a search, a walk of the graph or a sum only
//! weighed and did not return is no use (`View::weighs`), nor is a row of the index itself; an act the core asks of
//! its port, and every act inside it, is the walk's. The Store's own reads (an open, a compaction) run no act and
//! feed nothing. The uses are held in [`Gate`]; a batch that fills is written after the outermost act
//! ([`write_due`]), what waits as the host closes the vault ([`write_waiting`]), each as a row of `store.last_use`
//! ([`use_key`], [`Used`]) in a commit of the core's own with its receipt. A use less than a day after the one kept
//! is not written, and a thing no longer kept is not written at all; [`last_use_of`] answers by the same rule, so the
//! answer read back after the next open is the one given before the close. The erase or the delete of a thing takes
//! its row in the same commit ([`gone_with`]) and its use that waits once that commit lands ([`forget`]).

use crate::Gate;
use crate::types::{CallAnswer, CallId, CallReq, Origin, Times};
use crate::words;
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_pack_api::tier_of::{
    Asked, Codec, PAGE, PAGE_MOST, PORT, Packing, Pair, Spot, Thing, Told,
};
use core_pack_api::{ActInput, PortCall};
use core_rows::scope::{Moment, Place};
use core_rows::store::{
    Batch, Draft, KIND_LAST_USE, Op, PURPOSE_LAST_USE, Row, RowKey, TABLE_LAST_USE, View, Want,
};
use core_store::{CopyPacking, CopyPair, CopyPlace, PackCodec};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// How many things wait in memory before their last uses are written, in one batch.
pub const BATCH: usize = 256;
/// A use less than this after the one written is not written again: a day, as for a Grant's last use.
pub const DAY: u64 = core_decls::schedule::DAY_MS;

/// Who is told what the port answered: once for each thing that is to be kept at other pairs.
pub trait Mover {
    /// `thing` is to be kept at `pairs`, one copy for each pair.
    fn told(&mut self, thing: &RowKey, pairs: &[Pair]);

    /// True when the mover keeps a file of `thing` at other pairs than `pairs`: the thing is kept at a tier only
    /// when EVERY file of it is there, so it is told on also where the page names these very pairs for it. A mover
    /// that keeps no file of its own knows of none.
    fn keeps_elsewhere(&self, _thing: &RowKey, _pairs: &[Pair]) -> bool {
        false
    }
}

/// Asks `store.tier_of` of the page `asked` and tells `mover` what it was told: how many things it told on. `Ok(0)`
/// when no pack in force fills the port, or more than one does (nobody is asked); a refusal when the page does not
/// fit, the filler's act was refused or held, or its answer does not read (the mover is told nothing).
pub(crate) fn ask(
    gate: &mut Gate,
    asked: &Asked,
    mover: &mut dyn Mover,
    times: Times,
) -> Result<usize, Refusal> {
    let line = PortCall::new(PORT, PAGE);
    let fillers: Vec<_> = gate
        .tables
        .verbs
        .iter()
        .filter(|verb| verb.what.decl.fills.as_ref() == Some(&line))
        .map(|verb| (verb.owner.clone(), verb.name.clone()))
        .collect();
    let [(pack, entry)] = fillers.as_slice() else {
        return Ok(0);
    };
    if !asked.fits() {
        return Err(Refusal::new(
            words::INPUT_UNREADABLE,
            format!(
                "a page of {} things asks {PORT} of nobody: a page holds at most {PAGE_MOST} and names each thing once",
                asked.things.len()
            ),
        ));
    }
    let request = postcard::to_allocvec(asked).expect("a page is plain data");
    let req = CallReq {
        call: CallId::of(&[
            PORT.as_str().as_bytes(),
            &request,
            &times.recording.0.to_le_bytes(),
        ]),
        verb: entry.clone(),
        input: ActInput {
            args: request,
            ..ActInput::default()
        }
        .encode(),
        presented: core_people::Presented::OneMachine,
        for_whom: None,
        place: core_vault::log::log_place(),
    };
    let origin = Origin::Asked {
        pack: pack.clone(),
        line,
    };
    // The ask is the walk's: neither it nor an act inside it uses a thing it reads (the pins, the policy).
    gate.asking = gate.asking.saturating_add(1);
    let answered = crate::call::run(gate, req, origin, times);
    gate.asking = gate.asking.saturating_sub(1);
    let output = match answered {
        CallAnswer::Done { output, .. } => output,
        CallAnswer::Refused { refusal, .. } => return Err(refusal),
        CallAnswer::Held { .. } => {
            return Err(Refusal::new(
                words::NOT_AVAILABLE_HERE,
                format!("the ask of {PORT} was held: nothing moves"),
            ));
        }
    };
    let told: Told = postcard::from_bytes(&output).map_err(|_| {
        Refusal::new(
            words::INPUT_UNREADABLE,
            format!("the answer of {PORT} does not read as its form: nothing moves"),
        )
    })?;
    Ok(tell(asked, &told, mover))
}

/// How many entries of the tables in force fill the port's operation: exactly one, and it is asked ([`ask`]).
pub(crate) fn fillers(gate: &Gate) -> usize {
    let line = PortCall::new(PORT, PAGE);
    let fills = gate.tables.verbs.iter();
    fills
        .filter(|verb| verb.what.decl.fills.as_ref() == Some(&line))
        .count()
}

/// True when the two lists hold the same pairs with the same multiplicities, in any order: a thing
/// kept at the pairs it is told moves nowhere.
pub(crate) fn same_pairs(a: &[Pair], b: &[Pair]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    if a == b {
        return true;
    }
    match a.len() {
        0 | 1 => false,
        2 => a[0] == b[1] && a[1] == b[0],
        _ => {
            let mut left = a.to_vec();
            let mut right = b.to_vec();
            left.sort_unstable();
            right.sort_unstable();
            left == right
        }
    }
}

/// The pair of the port for one copy as the Store keeps it.
pub fn pair_kept(copy: &CopyPair) -> Pair {
    let codec = match copy.packing.codec() {
        PackCodec::Plain => Codec::Plain,
        PackCodec::Zstd => Codec::Zstd,
    };
    let spot = match copy.place {
        CopyPlace::Memory => Spot::Memory,
        CopyPlace::Folder => Spot::Folder,
    };
    Pair {
        packing: Packing {
            codec,
            level: copy.packing.level(),
            piece_bytes: copy.packing.piece_bytes(),
            one_unit: copy.packing.one_unit(),
        },
        spot,
    }
}

/// The copies the Store is to keep for `pairs`, in their order, one copy for each pair. `None`: one of them is a
/// packing the Store keeps no copy as (`CopyPacking::new`): a thing told such a pair stays as it is kept. A pair
/// that packs the thing with its World or project as ONE UNIT is a copy like any other here (piece A3): the mover
/// gathers the unit ([`crate::tick::tiers::texts`]); a large file is a unit of its own.
pub fn copies_for(pairs: &[Pair]) -> Option<Vec<CopyPair>> {
    let copy = |pair: &Pair| {
        let codec = match pair.packing.codec {
            Codec::Plain => PackCodec::Plain,
            Codec::Zstd => PackCodec::Zstd,
        };
        let place = match pair.spot {
            Spot::Memory => CopyPlace::Memory,
            Spot::Folder => CopyPlace::Folder,
        };
        let (level, piece_bytes) = (pair.packing.level, pair.packing.piece_bytes);
        let packing = CopyPacking::new(codec, level, piece_bytes, pair.packing.one_unit)?;
        Some(CopyPair { packing, place })
    };
    pairs.iter().map(copy).collect()
}

/// Tells `mover` what `told` says of the things of `asked`, each once: a thing the page does not hold, one told no
/// pair, the pairs it is kept at, or memory alone (unless it is made from rows) is passed over. A thing with a file
/// that is not at the pairs it is told is never passed over as kept at them ([`Mover::keeps_elsewhere`]).
fn tell(asked: &Asked, told: &Told, mover: &mut dyn Mover) -> usize {
    let things: BTreeMap<&RowKey, &Thing> = asked
        .things
        .iter()
        .map(|thing| (&thing.key, thing))
        .collect();
    let mut done = BTreeSet::new();
    let mut count = 0;
    for answer in &told.things {
        let Some(thing) = things.get(&answer.key) else {
            continue;
        };
        if answer.pairs.is_empty() || !done.insert(&answer.key) {
            continue;
        }
        let in_the_folder = answer.pairs.iter().any(|pair| pair.spot == Spot::Folder);
        let kept_there = same_pairs(&answer.pairs, &thing.kept)
            && !mover.keeps_elsewhere(&answer.key, &answer.pairs);
        if kept_there || !(in_the_folder || thing.made_from_rows) {
            continue;
        }
        mover.told(&answer.key, &answer.pairs);
        count += 1;
    }
    count
}

/// What one use of a thing was: an act's, or one of the three that are no use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    /// A read or a write of an act: a use.
    Act,
    /// A pass over the whole vault (the walk that opens the seal of every page): no use.
    Walk,
    /// The mover's own read or copy: no use.
    Mover,
    /// A check (of a copy, of a seal, of the store): no use.
    Check,
}

/// When each thing was last used: held in memory, and handed out to be written in batches of a size, never one by
/// one. A pass over the whole vault, the mover and a check change nothing of it.
#[derive(Clone, Debug)]
pub struct LastUse {
    batch: usize,
    held: BTreeMap<RowKey, Moment>,
}

impl LastUse {
    /// Nothing held; a batch is written once `batch` things wait (one at the least).
    pub fn new(batch: usize) -> LastUse {
        LastUse {
            batch: batch.max(1),
            held: BTreeMap::new(),
        }
    }

    /// One use of `thing` at `at`. When it makes `batch` things wait, all of them are handed out, each with its last
    /// use, to be written in one batch, and memory keeps none of them; else nothing is.
    pub fn used(&mut self, thing: &RowKey, by: Use, at: Moment) -> Option<Vec<(RowKey, Moment)>> {
        if by != Use::Act {
            return None;
        }
        let last = self.held.entry(thing.clone()).or_insert(at);
        *last = (*last).max(at);
        (self.held.len() >= self.batch).then(|| self.take())
    }

    /// The last use of `thing` that waits to be written, if one does.
    pub fn waiting(&self, thing: &RowKey) -> Option<Moment> {
        self.held.get(thing).copied()
    }

    /// Every use that waits, handed out to be written now (as the vault closes), and none kept.
    pub fn take(&mut self) -> Vec<(RowKey, Moment)> {
        std::mem::take(&mut self.held).into_iter().collect()
    }

    /// `thing` is no longer kept (erased or deleted): its use that waits goes with it.
    pub fn gone(&mut self, thing: &RowKey) {
        self.held.remove(thing);
    }
}

/// The body of a row of `store.last_use`: when the thing was last used, by this machine's recording clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Used {
    pub at: Moment,
}

/// The key of the row of `store.last_use` that holds `thing`'s last use: a fingerprint of the thing's table and key,
/// so the row holds no byte of either.
pub fn use_key(thing: &RowKey) -> RowKey {
    let id = Id::of(
        PURPOSE_LAST_USE,
        &[thing.table.as_str().as_bytes(), &thing.key],
    );
    RowKey::by_id(TABLE_LAST_USE, id)
}

/// The last use the Store keeps of `thing`, whose row is `row`: the act that wrote it (its stamp), or the read written
/// after it in `store.last_use`, whichever is later.
fn kept_use(view: &dyn View, thing: &RowKey, row: &Row) -> Moment {
    let read = view
        .get(&use_key(thing))
        .and_then(|used| used.read_in_form::<Used>().ok());
    read.map_or(row.stamp.when, |used| used.at.max(row.stamp.when))
}

/// The last use of a thing: the one kept, or the one that waits where it is a day or more after it (only such a use
/// is written, [`write`]).
fn last(kept: Moment, waiting: Option<Moment>) -> Moment {
    match waiting {
        Some(now) if now.0.saturating_sub(kept.0) >= DAY => now,
        _ => kept,
    }
}

/// A row of a table of the index is never a thing of its own: a search weighs it, and it is made again from rows.
pub(crate) fn is_a_thing(key: &RowKey) -> bool {
    !key.table.is_under(&core_memory::index::INDEX_PREFIX) && key.table != TABLE_LAST_USE
}

/// One act's uses of the things it was handed, at `at`, held in [`Gate`] until they are written. An act the core asks
/// of its port, and every act inside it, is the walk's: no use. A batch that fills waits for [`write_due`].
pub(crate) fn fed<'a>(gate: &mut Gate, things: impl IntoIterator<Item = &'a RowKey>, at: Moment) {
    let by = if gate.asking > 0 { Use::Walk } else { Use::Act };
    if by != Use::Act {
        return;
    }
    for thing in things.into_iter().filter(|thing| is_a_thing(thing)) {
        if let Some(batch) = gate.last_use.used(thing, by, at) {
            gate.uses_due.extend(batch);
        }
    }
}

/// When `thing` was last used on this machine: by the act that wrote it, or by the last act that was handed it as
/// the Store keeps it (also after a close and an open), or, a day or more after that, as it waits. `None` for a
/// thing the Store does not keep (never written, erased, deleted).
pub(crate) fn last_use_of(gate: &Gate, thing: &RowKey) -> Option<Moment> {
    let view = gate.store.snapshot();
    let row = view.get(thing)?;
    let due = gate
        .uses_due
        .iter()
        .filter(|(due, _)| due == thing)
        .map(|(_, at)| *at);
    let waiting = gate.last_use.waiting(thing).into_iter().chain(due).max();
    Some(last(kept_use(&view, thing, &row), waiting))
}

/// [`last_use_of`] for a thing whose row is at hand, with or without its body: the mover's walk over the rows
/// asks so, and opens no body to say when a thing was last used.
pub(crate) fn last_use_of_row(gate: &Gate, view: &dyn View, thing: &RowKey, row: &Row) -> Moment {
    let due = gate
        .uses_due
        .iter()
        .filter(|(due, _)| due == thing)
        .map(|(_, at)| *at);
    let waiting = gate.last_use.waiting(thing).into_iter().chain(due).max();
    last(kept_use(view, thing, row), waiting)
}

/// Writes the batches that filled ([`fed`]), at the end of an outermost act; a read that may write nothing (a
/// subscription's) leaves them for the next act. A write the Store refuses keeps nothing: those uses are lost, as at
/// a stop without a close.
pub(crate) fn write_due(gate: &mut Gate, times: Times) {
    if gate.uses_due.is_empty() || gate.read_only_eval {
        return;
    }
    let due = std::mem::take(&mut gate.uses_due);
    let _ = write(gate, due, times);
    // The marks of the copies read good since the last batch go with the batch of last uses.
    let _ = gate.writer.handle.keep_good_reads();
}

/// Writes every use that waits, in one batch, as the host closes the vault.
pub(crate) fn write_waiting(gate: &mut Gate, times: Times) -> Result<(), Refusal> {
    let mut uses = std::mem::take(&mut gate.uses_due);
    uses.extend(gate.last_use.take());
    write(gate, uses, times)?;
    // With them, when each copy was last read good: one batch, by one switch of the list's head.
    gate.writer.handle.keep_good_reads().map(|_| ())
}

/// Writes `uses` in one commit of the core's own, with its receipt: for each thing the Store still keeps, unless the
/// use it keeps of it is less than a day older. Nothing to write: no commit.
fn write(gate: &mut Gate, uses: Vec<(RowKey, Moment)>, times: Times) -> Result<(), Refusal> {
    let view = gate.store.snapshot();
    let place = core_vault::log::log_place();
    let latest = uses
        .into_iter()
        .fold(BTreeMap::new(), |mut latest, (thing, at)| {
            let was = latest.entry(thing).or_insert(at);
            *was = (*was).max(at);
            latest
        });
    let due = |thing: &RowKey, at: Moment| {
        let row = view.get(thing);
        row.is_some_and(|row| at.0.saturating_sub(kept_use(&view, thing, &row).0) >= DAY)
    };
    let batch = latest
        .iter()
        .filter(|(thing, at)| due(*thing, **at))
        .try_fold(Batch::new(), |batch, (thing, at)| {
            used_row(thing, *at, &place).map(|row| batch.put(row))
        })?;
    drop(view);
    let Some(first) = batch.wants.first() else {
        return Ok(());
    };
    let subject = match first {
        Want::Put(draft) => draft.key.key.clone(),
        _ => Vec::new(),
    };
    let commit = crate::tick::CoreCommit::new(gate, KIND_LAST_USE, &subject).batch(batch);
    crate::tick::land(gate, commit, times).map(|_| ())
}

/// The row of `thing`'s last use at `at`.
fn used_row(thing: &RowKey, at: Moment, place: &Place) -> Result<Draft, Refusal> {
    Draft::in_form(use_key(thing), KIND_LAST_USE, *place, &Used { at }).map_err(|e| {
        Refusal::new(
            words::INPUT_UNREADABLE,
            format!("a last use has no stored form: {e}"),
        )
    })
}

/// The rows of `store.last_use` of every thing `batch` deletes, `arrived` brings deleted or `erased` names, that
/// `before` holds, taken out in the same commit; and those things, whose uses that wait go once it landed ([`forget`]).
pub(crate) fn gone_with(
    before: &dyn View,
    batch: &Batch,
    arrived: &[Op],
    erased: &[RowKey],
) -> (Batch, Vec<RowKey>) {
    let deleted = batch.wants.iter().filter_map(|want| match want {
        Want::Delete(key) => Some(key),
        _ => None,
    });
    let came = arrived.iter().filter_map(|op| match op {
        Op::Delete { key } => Some(key),
        _ => None,
    });
    let gone: BTreeSet<&RowKey> = deleted
        .chain(came)
        .chain(erased)
        .filter(|key| is_a_thing(key))
        .collect();
    let rows = gone
        .iter()
        .map(|thing| use_key(thing))
        .filter(|key| before.get(key).is_some())
        .fold(Batch::new(), Batch::delete);
    (rows, gone.into_iter().cloned().collect())
}

/// The uses that wait of things a commit that landed took out ([`gone_with`]) go with them.
pub(crate) fn forget(gate: &mut Gate, gone: &[RowKey]) {
    for thing in gone {
        gate.last_use.gone(thing);
    }
    if !gone.is_empty() && !gate.uses_due.is_empty() {
        gate.uses_due.retain(|(thing, _)| !gone.contains(thing));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::register::Name;
    use core_pack_api::tier_of::ToldThing;

    /// A mover of one row with two files: the page names the pairs of the first, and the second is kept at these.
    struct TwoFiles {
        second: Vec<Pair>,
        told: Vec<Vec<Pair>>,
    }

    impl Mover for TwoFiles {
        fn told(&mut self, _thing: &RowKey, pairs: &[Pair]) {
            self.told.push(pairs.to_vec());
        }

        fn keeps_elsewhere(&self, _thing: &RowKey, pairs: &[Pair]) -> bool {
            !same_pairs(&self.second, pairs)
        }
    }

    #[test]
    fn a_thing_told_the_pairs_the_page_names_is_told_on_while_a_file_of_it_is_elsewhere() {
        let pair = |level| Pair {
            packing: Packing {
                codec: Codec::Zstd,
                level,
                piece_bytes: 1 << 20,
                one_unit: false,
            },
            spot: Spot::Folder,
        };
        let key = RowKey::new(Name::new("test.file"), b"album".to_vec());
        let thing = Thing {
            key: key.clone(),
            kind: Name::new("test.file"),
            bytes: 2,
            age_ms: 0,
            unused_ms: 0,
            place: core_vault::log::log_place(),
            kept: vec![pair(9)],
            file: true,
            made_from_rows: false,
        };
        let asked = Asked {
            things: vec![thing],
            spaces: Vec::new(),
        };
        let pairs = vec![pair(9)];
        let told = Told {
            things: vec![ToldThing { key, pairs }],
        };
        // Every file of the row at the pairs it is told: it is kept there, and passed over.
        let mut whole = TwoFiles {
            second: vec![pair(9)],
            told: Vec::new(),
        };
        assert_eq!(tell(&asked, &told, &mut whole), 0);
        assert!(whole.told.is_empty());
        // Its second file elsewhere: the row is not kept there, and the mover is told.
        let mut half = TwoFiles {
            second: vec![pair(3)],
            told: Vec::new(),
        };
        assert_eq!(tell(&asked, &told, &mut half), 1);
        assert_eq!(half.told, [vec![pair(9)]]);
    }

    #[test]
    fn tier_of_comparison_preserves_duplicate_pair_multiplicity() {
        use crate::tick::tiers::{Told as TickTold, copies_to_move};
        use core_rows::store::BlobHash;
        use core_store::{CopyKept, LargeKept};

        let pair = |level| Pair {
            packing: Packing {
                codec: Codec::Zstd,
                level,
                piece_bytes: 1 << 20,
                one_unit: false,
            },
            spot: Spot::Folder,
        };
        let p = pair(9);
        let q = pair(3);

        // Multiset equality: order is ignored, duplicate pair multiplicity is preserved.
        assert!(!same_pairs(&[p], &[p, p]));
        assert!(!same_pairs(&[p, p], &[p]));
        assert!(same_pairs(&[p, p], &[p, p]));
        assert!(same_pairs(&[p, q], &[q, p]));
        assert!(same_pairs(&[p, p, q], &[q, p, p]));
        assert!(!same_pairs(&[p, p, q], &[p, q, q]));
        assert!(!same_pairs(&[p, q, p], &[p, q]));
        assert!(same_pairs(&[], &[]));

        let key = RowKey::new(Name::new("test.file"), b"two-copies".to_vec());
        let make_asked = |kept: Vec<Pair>| Asked {
            things: vec![Thing {
                key: key.clone(),
                kind: Name::new("test.file"),
                bytes: 2,
                age_ms: 0,
                unused_ms: 0,
                place: core_vault::log::log_place(),
                kept,
                file: true,
                made_from_rows: false,
            }],
            spaces: Vec::new(),
        };
        let make_told = |pairs: Vec<Pair>| Told {
            things: vec![ToldThing {
                key: key.clone(),
                pairs,
            }],
        };

        // `tell()` must not skip when a second copy at the same pair is requested or dropped.
        let mut add_copy = TwoFiles {
            second: vec![p, p],
            told: Vec::new(),
        };
        assert_eq!(
            tell(&make_asked(vec![p]), &make_told(vec![p, p]), &mut add_copy),
            1
        );
        assert_eq!(add_copy.told, [vec![p, p]]);

        let mut drop_copy = TwoFiles {
            second: vec![p],
            told: Vec::new(),
        };
        assert_eq!(
            tell(&make_asked(vec![p, p]), &make_told(vec![p]), &mut drop_copy),
            1
        );
        assert_eq!(drop_copy.told, [vec![p]]);

        let mut diff_counts = TwoFiles {
            second: vec![p, q, q],
            told: Vec::new(),
        };
        assert_eq!(
            tell(
                &make_asked(vec![p, p, q]),
                &make_told(vec![p, q, q]),
                &mut diff_counts
            ),
            1
        );
        assert_eq!(diff_counts.told, [vec![p, q, q]]);

        // Reordered multisets with identical multiplicities are skipped.
        let mut reordered = TwoFiles {
            second: vec![q, p, p],
            told: Vec::new(),
        };
        assert_eq!(
            tell(
                &make_asked(vec![p, q, p]),
                &make_told(vec![q, p, p]),
                &mut reordered
            ),
            0
        );
        assert!(reordered.told.is_empty());

        // `tick::tiers::Told::keeps_elsewhere` catches a second file missing the duplicate copy.
        let h1 = BlobHash::of(b"file-1");
        let h2 = BlobHash::of(b"file-2");
        let files_missing_copy =
            BTreeMap::from([(key.clone(), vec![(h1, vec![p, p]), (h2, vec![p])])]);
        let mut tick_mover = TickTold {
            files: &files_missing_copy,
            things: Vec::new(),
        };
        assert_eq!(
            tell(
                &make_asked(vec![p, p]),
                &make_told(vec![p, p]),
                &mut tick_mover
            ),
            1
        );
        assert_eq!(tick_mover.things, [(key.clone(), vec![p, p])]);

        let files_reordered =
            BTreeMap::from([(key.clone(), vec![(h1, vec![p, q]), (h2, vec![q, p])])]);
        let mut tick_same = TickTold {
            files: &files_reordered,
            things: Vec::new(),
        };
        assert_eq!(
            tell(
                &make_asked(vec![p, q]),
                &make_told(vec![p, q]),
                &mut tick_same
            ),
            0
        );
        assert!(tick_same.things.is_empty());

        // `tick::tiers::copies_to_move` requests a move when copy multiplicity differs.
        let cp_p = copies_for(&[p]).unwrap()[0];
        let cp_q = copies_for(&[q]).unwrap()[0];
        let kept_with = |pairs: &[CopyPair]| LargeKept {
            plain_bytes: 2,
            listed: true,
            copies: pairs
                .iter()
                .map(|&pair| CopyKept {
                    pair,
                    bytes: 2,
                    last_read_good: 1,
                    missing: false,
                })
                .collect(),
        };
        let want_two = (vec![p, p], vec![cp_p, cp_p]);
        assert_eq!(
            copies_to_move(&kept_with(&[cp_p]), Some(&want_two)),
            Some(vec![cp_p, cp_p])
        );
        assert_eq!(
            copies_to_move(&kept_with(&[cp_p, cp_p]), Some(&want_two)),
            None
        );
        let want_one = (vec![p], vec![cp_p]);
        assert_eq!(
            copies_to_move(&kept_with(&[cp_p, cp_p]), Some(&want_one)),
            Some(vec![cp_p])
        );
        let want_swapped = (vec![q, p], vec![cp_q, cp_p]);
        assert_eq!(
            copies_to_move(&kept_with(&[cp_p, cp_q]), Some(&want_swapped)),
            None
        );
    }
}
