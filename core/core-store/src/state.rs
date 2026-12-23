//! One moment of the store, and how a change is applied to it.
//!
//! The same code applies a change live and at replay, so the store that is opened again is the
//! store that was written (ST-2, ST-3). A moment is a set of shared maps: a reader holds one
//! moment for as long as it likes while the writer builds the next (ST-5).

use crate::kinds::KindDecl;
use crate::life::{CHANGE_LIFE, ChangeMove, ChangeState, FEED_PLACE_LIFE, FeedMove, FeedPlace};
use crate::constraints::{self, Relaxed};
use crate::shared::{SharedList, SharedMap, TableMap};
use crate::{BlobHash, Change, Expected, FeedEntry, Marker, Op, PURPOSE_MARKER, Row, RowKey, words};
use core_rows::store::{Expectation, RowIndex};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

mod image;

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

/// One moment of the store. Its maps and its feed share their unchanged chunks with the moments
/// before and after it ([`crate::shared`]): a commit costs what it changes, not the whole vault.
#[derive(Clone, Default)]
pub(crate) struct State {
    pub seq: u64,
    pub rows: TableMap<Row>,
    pub markers: SharedMap<MarkerKey, Marker>,
    /// The feed that is kept, in commit order.
    pub feed: SharedList<FeedItem>,
    /// The entries of every commit up to this one are no longer kept (ST-8). Kept on disk, so a
    /// later, longer retention cannot hide an interval already lost.
    pub pruned_through: u64,
    pub cursors: SharedMap<Vec<u8>, Cursor>,
    /// The table of kinds last handed in; `None` before any (then no kind is known).
    pub kinds: Option<Arc<BTreeMap<Name, KindDecl>>>,
    /// How many rows use each blob. A blob no row uses is not in the map.
    pub blob_uses: SharedMap<BlobHash, u64>,
    /// The blobs each row uses, for the uses written with the row's key ([`Op::UseBlobFor`]).
    /// Each such use is also counted in `blob_uses`; a delete of the row drops them (store-10,
    /// replica-28, fourth pass).
    pub blob_rows: SharedMap<RowKey, BTreeSet<BlobHash>>,
    /// The commit that last put each row (for [`core_rows::store::WholeView::written_at`]).
    pub commit_of_row: TableMap<u64>,
    /// For each table, the mark of the last change that put or deleted a row of it since this state was opened
    /// or read from an image ([`crate::kept::change_mark`]). In memory only.
    pub changed: SharedMap<Name, u64>,
    /// What readers keep beside the rows ([`crate::kept`]). In memory only; a new table of kinds starts it empty.
    pub kept: Arc<crate::kept::Kept>,
    /// The indexes handed to the store ([`crate::WriteHandle::keep_index`]). In memory only.
    pub indexes: Arc<Vec<RowIndex>>,
    /// Their entries, `(index, key, the row's key in the index's table)`, kept at every put and delete of a row of an
    /// indexed table by the same code live and at replay. In memory only, never in the image or a record.
    pub filed: SharedMap<Filed, ()>,
    pub sums: crate::sums::Sums,
}

/// One entry of an index: the index's name, the key it files the row under, the row's key in its table.
pub(crate) type Filed = (Name, Vec<u8>, Vec<u8>);

/// One record of the journal: what the engine on disk keeps, one per commit. Its body is read
/// at replay without knowing any kind: a row's body is bytes the Store does not read.
// CHOICE[T16]: a record and the image are in the stored form (`core_rows::form`, fields by name): a field added to Op, Row, Place, Stamp or KindDecl with `#[serde(default, skip_serializing_if = ...)]` still reads the records written before it.
#[derive(Serialize, Deserialize)]
pub(crate) enum Record {
    /// A change as applied: its steps, without the expectations that were checked before it.
    /// `any_token` is written only for a change applied while the constraint of a marker's token
    /// was relaxed, so that its clears apply again at replay as they did.
    Commit {
        seq: u64,
        ops: Vec<Op>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        any_token: bool,
    },
    /// The table of kinds handed in, at commit `seq` (the table takes no commit number of its own).
    Kinds { seq: u64, table: Vec<KindDecl> },
    /// The feed no longer keeps the entries of commits up to `through`.
    Prune { through: u64 },
    /// Two or more commits written as one frame with one sync, in commit order: plain reads that waited for the next
    /// record that had to be durable, then that record when it is a commit (the door's waiting commits). Each is
    /// replayed as a [`Record::Commit`] is; none is nested.
    Group { commits: Vec<Grouped> },
}

/// One commit of a [`Record::Group`], holding what a [`Record::Commit`] holds.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Grouped {
    pub seq: u64,
    pub ops: Vec<Op>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub any_token: bool,
}

/// The whole moment as one image, as a compaction keeps it in place of every record before it.
/// It holds the kept feed, the cursors, the prune floor and the markers with their tokens, so
/// that ST-3 and ST-8 read the same before and after a compaction.
#[derive(Serialize)]
struct ImageOut<'a> {
    seq: u64,
    rows: &'a TableMap<Row>,
    markers: &'a SharedMap<MarkerKey, Marker>,
    feed: &'a SharedList<FeedItem>,
    pruned_through: u64,
    cursors: &'a SharedMap<Vec<u8>, Cursor>,
    kinds: Option<&'a BTreeMap<Name, KindDecl>>,
    blob_uses: &'a SharedMap<BlobHash, u64>,
    blob_rows: &'a SharedMap<RowKey, BTreeSet<BlobHash>>,
    commit_of_row: &'a TableMap<u64>,
}

/// The same layout, read back.
#[derive(Serialize, Deserialize)]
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
    commit_of_row: BTreeMap<RowKey, u64>,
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
    ///
    /// `relaxed` is the Gate's word on the constraints of the store: a relaxed stale change skips
    /// the expectations, a relaxed token lets a clear take the marker whatever its token.
    pub fn build(&self, change: &Change, staged: &dyn Fn(&BlobHash) -> bool, relaxed: Relaxed) -> Result<Built, Refusal> {
        self.expects_hold(&change.expects, relaxed)?;
        // The copy shares every map with this moment; a map is copied only when a step changes it.
        State::steps(self.clone(), change, staged, relaxed.token_used_twice)
    }

    /// Refused with the first of `expects` that does not hold at this moment; a relaxed stale change skips them all.
    pub fn expects_hold(&self, expects: &[Expectation], relaxed: Relaxed) -> Result<(), Refusal> {
        if relaxed.stale_change {
            return Ok(());
        }
        for e in expects {
            let holds = match (&e.is, self.rows.get(&e.key)) {
                (Expected::Absent, None) => true,
                (Expected::Present, Some(_)) => true,
                (Expected::Version(v), Some(r)) => &r.version() == v,
                _ => false,
            };
            if !holds {
                let why = format!("the row {:?} is no longer as expected", e.key.table);
                return Err(constraints::refused(words::STALE, constraints::KEY_REFUSE_A_STALE_CHANGE, why));
            }
        }
        Ok(())
    }

    /// Applies the steps of a change, in order, to `next` (which becomes the next moment).
    /// At replay `next` is owned alone, so its maps change in place.
    /// `any_token` is the relaxed constraint of a marker's token, live and (from the record) at replay.
    fn steps(mut next: State, change: &Change, staged: &dyn Fn(&BlobHash) -> bool, any_token: bool) -> Result<Built, Refusal> {
        let last = next.seq;
        let seq = last + 1;
        next.seq = seq;
        let mark = crate::kept::change_mark();
        let mut owes = false;
        let mut dropped = BTreeSet::new();
        // Steps are checked in order against the moment being built, so a step sees the steps
        // before it in the same change.
        for (n, op) in change.ops.iter().enumerate() {
            match op {
                Op::Put { key, row } => {
                    // Card T8 (PF-1, form 1, widened): a reader that was told of the row under its old kind or
                    // place must hear that it left there, so a put that changes either is told as a removal
                    // under the old, then the put under the new, in this one commit.
                    if let Some(old) = next.rows.get(key)
                        && (old.kind != row.kind || old.place != row.place)
                    {
                        let gone = FeedItem {
                            entry: FeedEntry { seq, key: key.clone(), kind: old.kind.clone(), deleted: true },
                            place: old.place,
                            written: old.stamp.when,
                        };
                        next.feed.push(gone);
                    }
                    next.feed.push(FeedItem {
                        entry: FeedEntry { seq, key: key.clone(), kind: row.kind.clone(), deleted: false },
                        place: row.place,
                        written: row.stamp.when,
                    });
                    next.refile(key, Some(row));
                    next.rows.insert(key.clone(), row.clone());
                    next.commit_of_row.insert(key.clone(), seq);
                    next.changed.insert(key.table.clone(), mark);
                }
                Op::Delete { key } => {
                    next.refile(key, None);
                    if next.rows.contains_key(key)
                        && let Some(old) = next.rows.remove(key)
                    {
                        next.commit_of_row.remove(key);
                        next.changed.insert(key.table.clone(), mark);
                        next.feed.push(FeedItem {
                            entry: FeedEntry { seq, key: key.clone(), kind: old.kind, deleted: true },
                            place: old.place,
                            written: old.stamp.when,
                        });
                    }
                    // The uses written with the row's key go with the row (fourth pass).
                    if next.blob_rows.contains_key(key)
                        && let Some(used) = next.blob_rows.remove(key)
                    {
                        for hash in used {
                            next.drop_one_use(&hash, &mut dropped);
                        }
                    }
                }
                Op::Owe { work, key } => {
                    let token = marker_token(work, key, seq, n as u64);
                    next.markers
                        .insert((work.clone(), key.clone()), Marker { work: work.clone(), key: key.clone(), token });
                    owes = true;
                }
                Op::Clear { work, key, token } => {
                    let at = (work.clone(), key.clone());
                    match next.markers.get(&at) {
                        Some(m) if &m.token == token => {}
                        _ if any_token => {}
                        _ => {
                            let why = format!("the marker for {work} is no longer the one that was taken");
                            return Err(constraints::refused(words::MARKER_NOT_YOURS, constraints::KEY_REFUSE_A_TOKEN_USED_TWICE, why));
                        }
                    }
                    CHANGE_LIFE.go(ChangeState::CommittedWorkOwed, ChangeMove::Drain, ChangeState::CommittedClean)?;
                    next.markers.remove(&at);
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
                    next.cursors.insert(reader.clone(), Cursor { through: *through, at: *at });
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
                    next.cursors.insert(reader.clone(), Cursor { through: *through, at: *at });
                }
                Op::UseBlob { hash } => {
                    if !next.blob_uses.contains_key(hash) && !staged(hash) {
                        return Err(Refusal::new(
                            words::BLOB_MISSING,
                            format!("the large bytes {} were not staged", &hash.to_hex()[..12]),
                        ));
                    }
                    *next.blob_uses.get_or_insert_with(*hash, || 0) += 1;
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
                    next.blob_rows.get_or_insert_with(key.clone(), BTreeSet::new).insert(*hash);
                    *next.blob_uses.get_or_insert_with(*hash, || 0) += 1;
                }
                Op::DropBlobFor { key, hash } => {
                    let rows = &mut next.blob_rows;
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
        let counts = &mut self.blob_uses;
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

    /// Files the row at `key` again in each index of its table, before the step changes it: out from under the keys
    /// its row there now gives, in under those `new` gives (a delete gives none).
    fn refile(&mut self, key: &RowKey, new: Option<&Row>) {
        self.sums.refile(&self.rows, self.kinds.as_deref(), key, new);
        for index in self.indexes.iter().filter(|index| index.table == key.table) {
            let was = self.rows.get(key).map(index.keys).unwrap_or_default();
            let now = new.map(index.keys).unwrap_or_default();
            for gone in was.difference(&now) {
                self.filed.remove(&(index.name.clone(), gone.clone(), key.key.clone()));
            }
            for came in now.difference(&was) {
                self.filed.insert((index.name.clone(), came.clone(), key.key.clone()), ());
            }
        }
    }

    /// The moment with `index` kept, its entries made from the rows of its table this moment holds. An index already
    /// kept under its name stays as it is.
    pub fn with_index(&self, index: RowIndex) -> State {
        if self.indexes.iter().any(|kept| kept.name == index.name) {
            return self.clone();
        }
        let mut next = self.clone();
        let first = RowKey { table: index.table.clone(), key: Vec::new() };
        for (key, row) in self.rows.range_from(&first).take_while(|(key, _)| key.table == index.table) {
            for filed in (index.keys)(row) {
                next.filed.insert((index.name.clone(), filed, key.key.clone()), ());
            }
        }
        Arc::make_mut(&mut next.indexes).push(index);
        next
    }

    /// The moment with a new table of kinds (ST-7). The table changes which rows a shown view
    /// holds; it moves no reader and takes no commit number (card T8: installing or removing a
    /// pack moves no reader; the feed tells every change of every key, whatever its kind).
    pub fn with_kinds(&self, table: BTreeMap<Name, KindDecl>) -> State {
        let mut next = self.clone();
        // A kind whose reader rule changed refiles its rows' word entries in this same moment.
        next.sums.refile_kinds(&next.rows, self.kinds.as_deref(), &table);
        next.kinds = Some(Arc::new(table));
        next.kept = Arc::default();
        next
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
        next.feed.drop_front(|i| i.entry.seq <= through);
        next.pruned_through = through.max(self.pruned_through);
        next
    }

    /// Applies one record of the journal again. A record that does not apply as it did when it
    /// was written means the journal is not this store's: refused, nothing dropped. The record
    /// holds no expectations (they were checked when it was written), and every blob it uses
    /// counts as there (a file swept since is a blob no row used).
    pub fn replay(self, plain: &[u8], number: u64) -> Result<State, Refusal> {
        let damaged = |why: String| Refusal::new(words::DAMAGED, format!("record {number} of the journal {why}"));
        let record: Record = core_rows::form::decode(plain).map_err(|_| damaged("cannot be read".into()))?;
        match record {
            Record::Commit { seq, ops, any_token } => self.replay_commit(Grouped { seq, ops, any_token }, &damaged),
            Record::Group { commits } if commits.len() < 2 => Err(damaged(format!("is a group of {} commits", commits.len()))),
            Record::Group { commits } => commits.into_iter().try_fold(self, |state, commit| state.replay_commit(commit, &damaged)),
            Record::Kinds { seq, table } => {
                let next = self.with_kinds(table.into_iter().map(|k| (k.name.clone(), k)).collect());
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

    /// One commit of a record applied again: it follows this moment's commit, and applies as it did when written.
    fn replay_commit(self, commit: Grouped, damaged: &dyn Fn(String) -> Refusal) -> Result<State, Refusal> {
        if commit.seq != self.seq + 1 {
            return Err(damaged(format!("is commit {}, after commit {}", commit.seq, self.seq)));
        }
        let change = Change { expects: Vec::new(), ops: commit.ops };
        State::steps(self, &change, &|_| true, commit.any_token)
            .map(|b| b.next)
            .map_err(|r| damaged(format!("does not apply again ({})", r.word)))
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
            commit_of_row: &self.commit_of_row,
        };
        core_rows::form::encode(&out).expect("a moment of the store encodes")
    }

    /// The moment an image holds. Refused with [`words::DAMAGED`] when the bytes are not an
    /// image, or when its feed, prune floor and commit number do not fit together.
    pub fn from_image(plain: &[u8]) -> Result<State, Refusal> {
        let damaged = |why: &str| Refusal::new(words::DAMAGED, format!("the image of the store {why}"));
        let image: ImageIn = core_rows::form::decode(plain).map_err(|_| damaged("cannot be read"))?;
        let feed_fits = image.feed.windows(2).all(|w| w[0].entry.seq <= w[1].entry.seq)
            && image.feed.iter().all(|i| i.entry.seq > image.pruned_through && i.entry.seq <= image.seq);
        if image.pruned_through > image.seq || !feed_fits {
            return Err(damaged("holds a feed that does not fit its commit number"));
        }
        let mut state = State {
            seq: image.seq,
            rows: TableMap::default(),
            markers: image.markers.into(),
            feed: image.feed.into(),
            pruned_through: image.pruned_through,
            cursors: image.cursors.into(),
            kinds: image.kinds.map(Arc::new),
            blob_uses: image.blob_uses.into(),
            blob_rows: image.blob_rows.into(),
            commit_of_row: image.commit_of_row.into(),
            changed: SharedMap::default(),
            kept: Arc::default(),
            indexes: Arc::default(),
            filed: SharedMap::default(),
            sums: crate::sums::Sums::default(),
        };
        // The kinds are in place before the first row: word entries file by their kind's rule.
        for (key, row) in image.rows {
            state.refile(&key, Some(&row));
            state.rows.insert(key, row);
        }
        Ok(state)
    }

    /// One reader's next page (ST-8). Every entry is told, whatever its kind (card T8): what
    /// this reader may see of it is the Gate's to judge as it hands it over, and a row of a kind
    /// this machine does not know is told too (its kind has no declaration in [`State::kinds`]).
    /// A page ends at the end of a commit, so acknowledging it never splits a commit.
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
        let mut items = Vec::new();
        let mut through = self.seq;
        let mut last = None;
        for item in self.feed.after(|i| i.entry.seq <= cursor.through) {
            if last != Some(item.entry.seq) {
                if let Some(previous) = last
                    && items.len() >= limit
                {
                    through = previous;
                    break;
                }
                last = Some(item.entry.seq);
            }
            items.push(item.clone());
        }
        Ok(FeedPage { items, through })
    }
}
