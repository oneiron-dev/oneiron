//! One moment of the store, and how a change is applied to it.
//!
//! The same code applies a change live and at replay, so the store that is opened again is the
//! store that was written (ST-2, ST-3). A moment is a set of shared maps: a reader holds one
//! moment for as long as it likes while the writer builds the next (ST-5).

use crate::kinds::KindDecl;
use crate::life::{CHANGE_LIFE, ChangeMove, ChangeState, FEED_PLACE_LIFE, FeedMove, FeedPlace};
use crate::{BlobHash, Change, Expected, FeedEntry, Marker, Op, PURPOSE_MARKER, Row, RowKey, words};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub(crate) type MarkerKey = (Name, Vec<u8>);

/// One entry of the feed, with what the Gate needs to narrow it when it hands the entry over
/// (ST-8: "What it may see is looked up when a change is handed over").
// TRIAL[store-3]: the fixed FeedEntry has no place and no moment, which the Gate needs to narrow a delete; this type carries them beside it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedItem {
    pub entry: FeedEntry,
    /// Where the row sat: for a put, the place of the row written; for a delete, the place of
    /// the row that went (the Gate cannot look that one up any more).
    pub place: Place,
    /// When that row was written (its stamp's `when`), for the window of a reader's sight.
    pub written: Moment,
}

/// A reader's place in the feed: a row of the Store's own table `store.feed_cursor`, which stays
/// on this machine (ST-8). It is moved only inside a commit, by [`Op::Acknowledge`] or
/// [`Op::Resync`].
// TRIAL[store-2]: the cursor is kept beside the vault's rows, not as a Row in a View, so that an acknowledge writes no feed entry of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cursor {
    /// The last commit whose entries the reader has taken.
    pub through: u64,
    /// When the reader last moved it, by the recording clock (handed in with the move).
    pub at: Moment,
}

/// One moment of the store.
#[derive(Clone, Default)]
pub(crate) struct State {
    pub seq: u64,
    pub rows: Arc<BTreeMap<RowKey, Row>>,
    pub markers: Arc<BTreeMap<MarkerKey, Marker>>,
    /// The feed that is kept, in commit order.
    pub feed: Arc<Vec<FeedItem>>,
    /// The entries of every commit up to this one are no longer kept (ST-8). Kept on disk, so a
    /// later, longer retention cannot hide an interval already lost.
    pub pruned_through: u64,
    pub cursors: Arc<BTreeMap<Vec<u8>, Cursor>>,
    /// The table of kinds last handed in; `None` before any (then no kind is known).
    pub kinds: Option<Arc<BTreeMap<Name, KindDecl>>>,
    /// How many rows use each blob. A blob no row uses is not in the map.
    pub blob_uses: Arc<BTreeMap<BlobHash, u64>>,
    /// The blobs each row uses, for the uses written with the row's key ([`Op::UseBlobFor`]).
    /// Each such use is also counted in `blob_uses`; a delete of the row drops them (store-10,
    /// replica-28, fourth pass).
    pub blob_rows: Arc<BTreeMap<RowKey, BTreeSet<BlobHash>>>,
}

/// One record of the journal: what the engine on disk keeps, one per commit. Its body is read
/// at replay without knowing any kind: a row's body is bytes the Store does not read.
// TRIAL[store-14]: postcard is not self-describing, so a field added to Op, Row, Place, Stamp or KindDecl changes the journal's format and must change ENGINE_FORMAT.
#[derive(Serialize, Deserialize)]
pub(crate) enum Record {
    /// A change as applied: its steps, without the expectations that were checked before it.
    Commit { seq: u64, ops: Vec<Op> },
    /// The table of kinds handed in; `seq` is the commit number after it (one more when it
    /// changes which kinds are known after the first commit: every reader is then in a gap).
    Kinds { seq: u64, table: Vec<KindDecl> },
    /// The feed no longer keeps the entries of commits up to `through`.
    Prune { through: u64 },
}

/// The whole moment as one image, as a compaction keeps it in place of every record before it.
/// It holds the kept feed, the cursors, the prune floor and the markers with their tokens, so
/// that ST-3 and ST-8 read the same before and after a compaction.
#[derive(Serialize)]
struct ImageOut<'a> {
    seq: u64,
    rows: &'a BTreeMap<RowKey, Row>,
    markers: &'a BTreeMap<MarkerKey, Marker>,
    feed: &'a [FeedItem],
    pruned_through: u64,
    cursors: &'a BTreeMap<Vec<u8>, Cursor>,
    kinds: Option<&'a BTreeMap<Name, KindDecl>>,
    blob_uses: &'a BTreeMap<BlobHash, u64>,
    blob_rows: &'a BTreeMap<RowKey, BTreeSet<BlobHash>>,
}

/// The same layout, read back.
#[derive(Deserialize)]
struct ImageIn {
    seq: u64,
    rows: BTreeMap<RowKey, Row>,
    markers: BTreeMap<MarkerKey, Marker>,
    feed: Vec<FeedItem>,
    pruned_through: u64,
    cursors: BTreeMap<Vec<u8>, Cursor>,
    kinds: Option<BTreeMap<Name, KindDecl>>,
    blob_uses: BTreeMap<BlobHash, u64>,
    blob_rows: BTreeMap<RowKey, BTreeSet<BlobHash>>,
}

/// A change checked and applied to a copy of the moment, not yet made durable.
pub(crate) struct Built {
    pub next: State,
    /// Blobs no row uses any more: their files go after the commit.
    pub freed: Vec<BlobHash>,
    pub outcome: ChangeState,
}

/// A page of one reader's feed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeedPage {
    /// The entries after the reader's cursor, of kinds this machine knows, whole commits only.
    pub items: Vec<FeedItem>,
    /// The commit the reader acknowledges once it has handled `items`.
    pub through: u64,
}

fn marker_token(work: &Name, key: &[u8], seq: u64, n: u64) -> Id {
    Id::of(PURPOSE_MARKER, &[work.as_str().as_bytes(), key, &seq.to_le_bytes(), &n.to_le_bytes()])
}

impl State {
    /// True when rows of `kind` may be shown: its declaration is in the table (ST-7).
    pub fn knows(&self, kind: &Name) -> bool {
        self.kinds.as_ref().is_some_and(|k| k.contains_key(kind))
    }

    /// Where a reader stands. A gap is not stored: a cursor is in a gap when the feed no longer
    /// keeps the commit right after it.
    pub fn place_of(&self, reader: &[u8]) -> FeedPlace {
        match self.cursors.get(reader) {
            None => FeedPlace::NoCursor,
            Some(c) if c.through < self.pruned_through => FeedPlace::Gap,
            Some(_) => FeedPlace::Place,
        }
    }

    /// Checks `change` against this moment and builds the next one. Refused whole when any
    /// expectation or any step does not hold; this moment is never changed (ST-2).
    ///
    /// `staged` says whether a blob's file is there.
    pub fn build(&self, change: &Change, staged: &dyn Fn(&BlobHash) -> bool) -> Result<Built, Refusal> {
        for e in &change.expects {
            let holds = match (&e.is, self.rows.get(&e.key)) {
                (Expected::Absent, None) => true,
                (Expected::Present, Some(_)) => true,
                (Expected::Version(v), Some(r)) => &r.version() == v,
                _ => false,
            };
            if !holds {
                return Err(Refusal::new(words::STALE, format!("the row {:?} is no longer as expected", e.key.table)));
            }
        }
        // The copy shares every map with this moment; a map is copied only when a step changes it.
        State::steps(self.clone(), change, staged)
    }

    /// Applies the steps of a change, in order, to `next` (which becomes the next moment).
    /// At replay `next` is owned alone, so its maps change in place.
    fn steps(mut next: State, change: &Change, staged: &dyn Fn(&BlobHash) -> bool) -> Result<Built, Refusal> {
        let last = next.seq;
        let seq = last + 1;
        next.seq = seq;
        let mut owes = false;
        let mut dropped = BTreeSet::new();
        // Steps are checked in order against the moment being built, so a step sees the steps
        // before it in the same change.
        for (n, op) in change.ops.iter().enumerate() {
            match op {
                Op::Put { key, row } => {
                    // PF-1, form 1: a reader of the old kind must hear that the row left its sight,
                    // so the put of another kind is told as a delete under the old kind first.
                    // TRIAL[store-20]: rule (a), the lead's mend of PF-1: a put that changes a row's kind writes a delete under the old kind, then the put.
                    if let Some(old) = next.rows.get(key)
                        && old.kind != row.kind
                    {
                        let gone = FeedItem {
                            entry: FeedEntry { seq, key: key.clone(), kind: old.kind.clone(), deleted: true },
                            place: old.place,
                            written: old.stamp.when,
                        };
                        Arc::make_mut(&mut next.feed).push(gone);
                    }
                    Arc::make_mut(&mut next.feed).push(FeedItem {
                        entry: FeedEntry { seq, key: key.clone(), kind: row.kind.clone(), deleted: false },
                        place: row.place,
                        written: row.stamp.when,
                    });
                    Arc::make_mut(&mut next.rows).insert(key.clone(), row.clone());
                }
                Op::Delete { key } => {
                    if next.rows.contains_key(key)
                        && let Some(old) = Arc::make_mut(&mut next.rows).remove(key)
                    {
                        Arc::make_mut(&mut next.feed).push(FeedItem {
                            entry: FeedEntry { seq, key: key.clone(), kind: old.kind, deleted: true },
                            place: old.place,
                            written: old.stamp.when,
                        });
                    }
                    // The uses written with the row's key go with the row (fourth pass).
                    if next.blob_rows.contains_key(key)
                        && let Some(used) = Arc::make_mut(&mut next.blob_rows).remove(key)
                    {
                        for hash in used {
                            next.drop_one_use(&hash, &mut dropped);
                        }
                    }
                }
                Op::Owe { work, key } => {
                    let token = marker_token(work, key, seq, n as u64);
                    Arc::make_mut(&mut next.markers)
                        .insert((work.clone(), key.clone()), Marker { work: work.clone(), key: key.clone(), token });
                    owes = true;
                }
                Op::Clear { work, key, token } => {
                    let at = (work.clone(), key.clone());
                    match next.markers.get(&at) {
                        Some(m) if &m.token == token => {}
                        _ => {
                            return Err(Refusal::new(
                                words::MARKER_NOT_YOURS,
                                format!("the marker for {work} is no longer the one that was taken"),
                            ));
                        }
                    }
                    CHANGE_LIFE.go(ChangeState::CommittedWorkOwed, ChangeMove::Drain, ChangeState::CommittedClean)?;
                    Arc::make_mut(&mut next.markers).remove(&at);
                }
                Op::Acknowledge { reader, through, at } => {
                    match next.place_of(reader) {
                        FeedPlace::NoCursor => {
                            return Err(Refusal::new(
                                words::NO_CURSOR,
                                "this reader has no place in the feed; it takes a fresh state first",
                            ));
                        }
                        FeedPlace::Gap => {
                            return Err(Refusal::new(
                                words::FEED_GAP,
                                "the cursor is older than the feed that is kept; take a fresh state",
                            ));
                        }
                        FeedPlace::Place => {}
                    }
                    let current = next.cursors.get(reader).map(|c| c.through).unwrap_or(0);
                    if *through < current {
                        return Err(Refusal::new(words::CURSOR_BACK, "a cursor of the feed never moves back"));
                    }
                    if *through > last {
                        return Err(Refusal::new(words::CURSOR_AHEAD, "a cursor cannot pass the last commit"));
                    }
                    FEED_PLACE_LIFE.go(FeedPlace::Place, FeedMove::Acknowledge, FeedPlace::Place)?;
                    Arc::make_mut(&mut next.cursors).insert(reader.clone(), Cursor { through: *through, at: *at });
                }
                Op::Resync { reader, through, at } => {
                    FEED_PLACE_LIFE.go(next.place_of(reader), FeedMove::Resync, FeedPlace::Place)?;
                    if *through < next.pruned_through {
                        return Err(Refusal::new(
                            words::FEED_GAP,
                            "the state taken is older than the feed that is kept; take a newer one",
                        ));
                    }
                    if *through > last {
                        return Err(Refusal::new(words::CURSOR_AHEAD, "a cursor cannot pass the last commit"));
                    }
                    if let Some(c) = next.cursors.get(reader)
                        && *through < c.through
                    {
                        return Err(Refusal::new(words::CURSOR_BACK, "a cursor of the feed never moves back"));
                    }
                    Arc::make_mut(&mut next.cursors).insert(reader.clone(), Cursor { through: *through, at: *at });
                }
                Op::UseBlob { hash } => {
                    if !next.blob_uses.contains_key(hash) && !staged(hash) {
                        return Err(Refusal::new(
                            words::BLOB_MISSING,
                            format!("the large bytes {} were not staged", &hash.to_hex()[..12]),
                        ));
                    }
                    *Arc::make_mut(&mut next.blob_uses).entry(*hash).or_insert(0) += 1;
                }
                Op::DropBlob { hash } => {
                    // A use written with a row's key goes only with that row (its delete or
                    // `DropBlobFor`), so a use without a key cannot take it away.
                    let uses = next.blob_uses.get(hash).copied().unwrap_or(0);
                    if uses <= next.row_uses_of(hash) {
                        return Err(Refusal::new(
                            words::BLOB_NOT_IN_USE,
                            format!("no use without a row's key holds the large bytes {}", &hash.to_hex()[..12]),
                        ));
                    }
                    next.drop_one_use(hash, &mut dropped);
                }
                Op::UseBlobFor { key, hash } => {
                    if !next.rows.contains_key(key) {
                        return Err(Refusal::new(
                            words::BLOB_ROW_MISSING,
                            format!("a use of large bytes names the row {:?}, which is not there", key.table),
                        ));
                    }
                    if next.blob_rows.get(key).is_some_and(|used| used.contains(hash)) {
                        continue;
                    }
                    if !next.blob_uses.contains_key(hash) && !staged(hash) {
                        return Err(Refusal::new(
                            words::BLOB_MISSING,
                            format!("the large bytes {} were not staged", &hash.to_hex()[..12]),
                        ));
                    }
                    Arc::make_mut(&mut next.blob_rows).entry(key.clone()).or_default().insert(*hash);
                    *Arc::make_mut(&mut next.blob_uses).entry(*hash).or_insert(0) += 1;
                }
                Op::DropBlobFor { key, hash } => {
                    let rows = Arc::make_mut(&mut next.blob_rows);
                    let held = rows.get_mut(key).is_some_and(|used| used.remove(hash));
                    if !held {
                        return Err(Refusal::new(
                            words::BLOB_NOT_IN_USE,
                            format!("the row {:?} does not use the large bytes {}", key.table, &hash.to_hex()[..12]),
                        ));
                    }
                    if rows.get(key).is_some_and(BTreeSet::is_empty) {
                        rows.remove(key);
                    }
                    next.drop_one_use(hash, &mut dropped);
                }
            }
        }
        let freed = dropped.into_iter().filter(|h| !next.blob_uses.contains_key(h)).collect();
        let outcome = if owes { ChangeState::CommittedWorkOwed } else { ChangeState::CommittedClean };
        Ok(Built { next, freed, outcome })
    }

    /// How many of a blob's uses were written with a row's key.
    fn row_uses_of(&self, hash: &BlobHash) -> u64 {
        self.blob_rows.values().filter(|used| used.contains(hash)).count() as u64
    }

    /// One use fewer of a blob that has one; at none its file goes after the commit.
    fn drop_one_use(&mut self, hash: &BlobHash, dropped: &mut BTreeSet<BlobHash>) {
        let counts = Arc::make_mut(&mut self.blob_uses);
        match counts.get(hash).copied() {
            Some(uses) if uses > 1 => {
                counts.insert(*hash, uses - 1);
            }
            Some(_) => {
                counts.remove(hash);
                dropped.insert(*hash);
            }
            None => {}
        }
    }

    /// The moment with a new table of kinds (ST-7). A table that makes any kind known or unknown
    /// changes what every reader is shown, so it is a commit of its own after which every
    /// reader's place is a gap: the feed is no longer kept up to it, and a reader takes a fresh
    /// state taken after it (ST-8: "a gap, never a skip"). A table that changes only the
    /// declarations of kinds already known, or one handed to a store before its first commit
    /// (commit 0: no row, no reader, and every moment ever taken is the empty one), is kept
    /// without a commit.
    // TRIAL[store-20]: rule (b), the lead's mend of PF-1: a change of which kinds are known puts every reader's place in a gap.
    pub fn with_kinds(&self, table: BTreeMap<Name, KindDecl>) -> Result<State, Refusal> {
        let mut next = self.clone();
        let known_before: BTreeSet<&Name> = self.kinds.iter().flat_map(|k| k.keys()).collect();
        let changes_what_is_shown = known_before != table.keys().collect::<BTreeSet<_>>();
        if changes_what_is_shown && self.seq > 0 {
            for reader in self.cursors.keys() {
                FEED_PLACE_LIFE.go(self.place_of(reader), FeedMove::ChangeWhatIsShown, FeedPlace::Gap)?;
            }
            next.seq = self.seq + 1;
            next.feed = Arc::new(Vec::new());
            next.pruned_through = next.seq;
        }
        next.kinds = Some(Arc::new(table));
        Ok(next)
    }

    /// The commit up to which the feed may be dropped: every cursor moved within `retention`
    /// (in milliseconds of the recording clock) holds the feed back at its place; a cursor idle
    /// for longer does not, and its reader is told of the gap (ST-8).
    // CHOICE[C60]: each reader gets each change at least once or is told of a gap; old changes expire by one Setting.
    // TRIAL[store-5]: retention is how long an idle cursor holds the feed; the gap is answered once the feed was pruned past it.
    pub fn prune_floor(&self, now: Moment, retention: u64) -> u64 {
        let held = self
            .cursors
            .values()
            .filter(|c| now.0.saturating_sub(c.at.0) <= retention)
            .map(|c| c.through)
            .min()
            .unwrap_or(self.seq);
        held.min(self.seq).max(self.pruned_through)
    }

    /// The moment without the feed entries of commits up to `through`.
    pub fn pruned(&self, through: u64) -> State {
        let mut next = self.clone();
        let cut = self.feed.partition_point(|i| i.entry.seq <= through);
        if cut > 0 {
            Arc::make_mut(&mut next.feed).drain(..cut);
        }
        next.pruned_through = through.max(self.pruned_through);
        next
    }

    /// Applies one record of the journal again. A record that does not apply as it did when it
    /// was written means the journal is not this store's: refused, nothing dropped. The record
    /// holds no expectations (they were checked when it was written), and every blob it uses
    /// counts as there (a file swept since is a blob no row used).
    pub fn replay(self, plain: &[u8], number: u64) -> Result<State, Refusal> {
        let damaged = |why: String| Refusal::new(words::DAMAGED, format!("record {number} of the journal {why}"));
        let record: Record = postcard::from_bytes(plain).map_err(|_| damaged("cannot be read".into()))?;
        match record {
            Record::Commit { seq, ops } => {
                if seq != self.seq + 1 {
                    return Err(damaged(format!("is commit {seq}, after commit {}", self.seq)));
                }
                let change = Change { expects: Vec::new(), ops };
                State::steps(self, &change, &|_| true)
                    .map(|b| b.next)
                    .map_err(|r| damaged(format!("does not apply again ({})", r.word)))
            }
            Record::Kinds { seq, table } => {
                let next = self
                    .with_kinds(table.into_iter().map(|k| (k.name.clone(), k)).collect())
                    .map_err(|r| damaged(format!("does not apply again ({})", r.word)))?;
                if next.seq != seq {
                    return Err(damaged(format!("names commit {seq}, and gives commit {}", next.seq)));
                }
                Ok(next)
            }
            Record::Prune { through } => {
                if through < self.pruned_through || through > self.seq {
                    return Err(damaged(format!("prunes the feed to commit {through}, which cannot be")));
                }
                Ok(self.pruned(through))
            }
        }
    }

    /// The whole moment as the plain bytes of one image. The maps are ordered, so the same
    /// moment always gives the same bytes.
    pub fn image(&self) -> Vec<u8> {
        let out = ImageOut {
            seq: self.seq,
            rows: &self.rows,
            markers: &self.markers,
            feed: &self.feed,
            pruned_through: self.pruned_through,
            cursors: &self.cursors,
            kinds: self.kinds.as_deref(),
            blob_uses: &self.blob_uses,
            blob_rows: &self.blob_rows,
        };
        postcard::to_allocvec(&out).expect("a moment of the store encodes")
    }

    /// The moment an image holds. Refused with [`words::DAMAGED`] when the bytes are not an
    /// image, or when its feed, prune floor and commit number do not fit together.
    pub fn from_image(plain: &[u8]) -> Result<State, Refusal> {
        let damaged = |why: &str| Refusal::new(words::DAMAGED, format!("the image of the store {why}"));
        let image: ImageIn = postcard::from_bytes(plain).map_err(|_| damaged("cannot be read"))?;
        let feed_fits = image.feed.windows(2).all(|w| w[0].entry.seq <= w[1].entry.seq)
            && image.feed.iter().all(|i| i.entry.seq > image.pruned_through && i.entry.seq <= image.seq);
        if image.pruned_through > image.seq || !feed_fits {
            return Err(damaged("holds a feed that does not fit its commit number"));
        }
        Ok(State {
            seq: image.seq,
            rows: Arc::new(image.rows),
            markers: Arc::new(image.markers),
            feed: Arc::new(image.feed),
            pruned_through: image.pruned_through,
            cursors: Arc::new(image.cursors),
            kinds: image.kinds.map(Arc::new),
            blob_uses: Arc::new(image.blob_uses),
            blob_rows: Arc::new(image.blob_rows),
        })
    }

    /// One reader's next page (ST-8). Entries of unknown kinds are passed over unseen (ST-7):
    /// no row of a kind the reader was shown can leave its sight that way, because a put under
    /// another kind is told as a delete first and a change of the kinds known is a gap
    /// (store-20). A page ends at the end of a commit, so acknowledging it never splits a commit.
    pub fn read_feed(&self, reader: &[u8], limit: usize) -> Result<FeedPage, Refusal> {
        let Some(cursor) = self.cursors.get(reader) else {
            return Err(Refusal::new(words::NO_CURSOR, "this reader has no place in the feed; it takes a fresh state first"));
        };
        let to = self.place_of(reader);
        FEED_PLACE_LIFE.go(FeedPlace::Place, FeedMove::Read, to)?;
        if to == FeedPlace::Gap {
            return Err(Refusal::new(
                words::FEED_GAP,
                "the cursor is older than the feed that is kept; take a fresh state and resync",
            ));
        }
        let limit = limit.max(1);
        let start = self.feed.partition_point(|i| i.entry.seq <= cursor.through);
        let mut items = Vec::new();
        let mut through = self.seq;
        let mut last = None;
        for item in &self.feed[start..] {
            if last != Some(item.entry.seq) {
                if let Some(previous) = last
                    && items.len() >= limit
                {
                    through = previous;
                    break;
                }
                last = Some(item.entry.seq);
            }
            if self.knows(&item.entry.kind) {
                items.push(item.clone());
            }
        }
        Ok(FeedPage { items, through })
    }
}
