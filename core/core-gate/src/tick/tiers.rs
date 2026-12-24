//! The tick's step for the tiers (objective 52, row `a-program-names-the-tier-of-a-thing`, piece A1: a large file
//! moves): THE MOVER. It walks the rows that use large files a page at a time, asks the core's port `store.tier_of`
//! of each page ([`crate::tier_of::ask`]: the one pack in force that fills it names the pairs, a packing and a
//! place, each thing is to be kept at), and moves each file it is told of by the Store's one way to move
//! (`WriteHandle::move_large`: every copy written, read back and hashed, switched in the list, then the old bytes
//! removed). It knows no pack and no tier's name.
//!
//! Nobody fills the port: nothing is walked and nothing moves. The ask refused (a policy that fails or never ends,
//! a held act, an answer that does not read): nothing moves and nothing is lost, and [`Gate::tiers_last_refused`]
//! says why. A thing told a pair the Store keeps no copy as, or packed as one unit with its World or project (the
//! cold unit is a later piece of the cut), stays as it is kept. Large bytes that more than one use holds stay as
//! they are kept: two things could name them two tiers.
//!
//! The mover's own reads are no use of a thing: it reads through the Store's door for large bytes, which marks
//! no use, and it is handed no row's body. What it tells the port of a thing's time since its last use is the
//! core's own last use of it ([`crate::tier_of::last_use_of`]), which the acts that open the thing feed.

use super::Pass;
use crate::Gate;
use crate::tier_of::{Mover, copies_for, pair_kept};
use core_base::register::Refusal;
use core_pack_api::tier_of::{Asked, Pair, Space, Spot, Thing};
use core_rows::scope::Moment;
use core_rows::store::{BlobHash, RowKey, View};
use core_store::{LargeKept, Snapshot};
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
    /// Why the mover's last ask of `store.tier_of` moved nothing, when it was refused (a policy that failed or
    /// never ended, an answer that does not read); `None` once an ask was answered.
    pub fn tiers_last_refused(&self) -> Option<&Refusal> {
        self.tier_walk.refused.as_ref()
    }
}

fn pairs_of(kept: &LargeKept) -> Vec<Pair> {
    let copies = kept.copies.iter();
    copies.map(|copy| pair_kept(&copy.pair)).collect()
}

/// The thing the row at `key` is for the port, with the files of it that may move: its kind, its bytes not
/// packed, its age, the time since its last use, its World and project and the pairs it is kept at. `None` for a
/// row that is gone, or none of whose files may move.
fn thing_of(
    gate: &Gate,
    view: &Snapshot,
    key: &RowKey,
    hashes: &[BlobHash],
    now: Moment,
) -> Option<(Thing, Vec<BlobHash>)> {
    let row = view.get(key)?;
    let (mut bytes, mut kept, mut files) = (0, None, Vec::new());
    for hash in hashes {
        if gate.store.blob_uses(hash) != 1 {
            continue;
        }
        let Some(large) = gate.store.large_kept(hash) else {
            continue;
        };
        bytes += large.plain_bytes;
        kept.get_or_insert_with(|| pairs_of(&large));
        files.push(*hash);
    }
    let age_ms = now.0.saturating_sub(row.stamp.when.0);
    let thing = Thing {
        key: key.clone(),
        kind: row.kind.clone(),
        bytes,
        age_ms,
        unused_ms: unused_ms(gate, key, age_ms, now),
        place: row.place,
        kept: kept?,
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

/// The step: one page of the walk, when a round is due or under way.
pub(super) fn move_tiers(gate: &mut Gate, pass: &mut Pass<'_>) {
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
    let mut files: BTreeMap<RowKey, Vec<BlobHash>> = BTreeMap::new();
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
    let mut told = Told::default();
    match crate::tier_of::ask(gate, &asked, &mut told, pass.times) {
        Ok(_) => gate.tier_walk.refused = None,
        // Nothing moves and nothing is lost: the walk goes on, and the next round asks again.
        Err(refusal) => gate.tier_walk.refused = Some(refusal),
    }
    for (key, pairs) in told.0 {
        let Some(copies) = copies_for(&pairs) else {
            continue;
        };
        for hash in files.get(&key).into_iter().flatten() {
            let kept = gate.store.large_kept(hash);
            if kept.is_none_or(|kept| crate::tier_of::same_pairs(&pairs_of(&kept), &pairs)) {
                continue;
            }
            if !pass.take() {
                // The budget ran out, or a line waits at the door: this page is asked again at the next tick.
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
