//! One moment of the store, and how a change is applied to it.
//!
//! The same code applies a change live and at replay, so the store that is opened again is the
//! store that was written (ST-2, ST-3). A moment is a set of shared maps: a reader holds one
//! moment for as long as it likes while the writer builds the next (ST-5).

use crate::kinds::KindDecl;
use crate::life::{CHANGE_LIFE, ChangeMove, ChangeState, FEED_PLACE_LIFE, FeedMove, FeedPlace};
use crate::constraints::{self, Relaxed};
use crate::rows::Rows;
use crate::shared::{SharedList, SharedMap};
use crate::{BlobHash, Change, Expected, FeedEntry, Marker, Op, PURPOSE_MARKER, Row, RowKey, words};
use core_rows::store::{Expectation, RowIndex};
use core_rows::words::{TABLE_DOCUMENT, TABLE_LIST, TABLE_POSTING};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

mod image;
pub(crate) mod over;
pub(crate) use image::read::Unread;
use over::{BlobRowUses, BlobRows, BlobUses, Indexed, Lower, Markers};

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
    /// Every row, with the commit that last put it; those of the word index are kept packed ([`crate::word_rows`]).
    pub rows: Rows,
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
    /// How many of a blob's uses were written with a row's key: what `blob_rows` sums to for each blob, kept beside
    /// it so that a drop asks one entry and not every row's.
    pub blob_row_uses: SharedMap<BlobHash, u64>,
    /// What this moment reads below the maps above, on the journal: what was taken out and a layer below may still
    /// hold, the changes a compaction is writing, and the files of pages ([`over`]). With nothing below, the maps
    /// are the whole moment.
    pub lower: Lower,
    /// The indexes whose entries the files hold whole and that were not handed in since the open, each with its
    /// table; `unfiled` are the rows of those tables changed since the files were written. In memory only.
    pub pending: Arc<Vec<(Name, Name)>>,
    pub unfiled: SharedMap<RowKey, ()>,
    /// For each table, the mark of the last change that put or deleted a row of it since this state was opened
    /// or read from an image ([`crate::kept::change_mark`], [`State::mark_changed`]). In memory only.
    pub changed: SharedMap<Name, u64>,
    /// What readers keep beside the rows ([`crate::kept`]). In memory only; a new table of kinds starts it empty.
    pub kept: Arc<crate::kept::Kept>,
    /// The indexes handed to the store ([`crate::WriteHandle::keep_index`]). In memory only.
    pub indexes: Arc<Vec<RowIndex>>,
    /// Their entries, `(index, key, the row's key in the index's table)`, kept at every put and delete of a row of an
    /// indexed table by the same code live and at replay. In memory only, never in the image or a record.
    pub filed: SharedMap<Filed, ()>,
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
        // The copy shares every map with this moment; a map is copied only when a step changes it. It has a cell of
        // its own for a read of the files that fails while the change is checked and built: such a change is refused
        // whole, whatever the rows it could not read would have said.
        let own = self.with_own_fault();
        let built = own
            .expects_hold(&change.expects, relaxed)
            .and_then(|()| State::steps(own.clone(), change, staged, relaxed.token_used_twice));
        match own.lower.fault() {
            Some(unread) => Err(unread.to_a_writer()),
            None => built,
        }
    }

    /// Refused with the first of `expects` that does not hold at this moment; a relaxed stale change skips them all.
    pub fn expects_hold(&self, expects: &[Expectation], relaxed: Relaxed) -> Result<(), Refusal> {
        if relaxed.stale_change {
            return Ok(());
        }
        for e in expects {
            let row = self.rows.get(&e.key);
            let holds = match (&e.is, row.as_deref()) {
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
        next.rows.at(seq);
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
                    let moves = |old: &Row| old.kind != row.kind || old.place != row.place;
                    let indexed = next.files_under(key);
                    let old = next
                        .rows
                        .get(key)
                        .filter(|old| indexed || moves(old))
                        .map(std::borrow::Cow::into_owned);
                    if let Some(old) = old.as_ref().filter(|old| moves(old)) {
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
                    if indexed {
                        next.refile(key, old.as_ref(), Some(row), seq);
                    }
                    next.rows.put(next.kinds.as_deref(), key, row.clone(), seq);
                    next.mark_changed(&key.table, mark);
                }
                Op::Delete { key } => {
                    let old = next.rows.get(key).map(std::borrow::Cow::into_owned);
                    if next.files_under(key) {
                        next.refile(key, old.as_ref(), None, seq);
                    }
                    if let Some(old) = old {
                        next.rows.remove(next.kinds.as_deref(), key);
                        next.mark_changed(&key.table, mark);
                        next.feed.push(FeedItem {
                            entry: FeedEntry { seq, key: key.clone(), kind: old.kind, deleted: true },
                            place: old.place,
                            written: old.stamp.when,
                        });
                    }
                    // The uses written with the row's key go with the row (fourth pass).
                    if let Some(used) = next.lower.take::<BlobRows>(&mut next.blob_rows, key, seq) {
                        for hash in used {
                            next.drop_row_use(&hash, seq);
                            next.drop_one_use(&hash, &mut dropped, seq);
                        }
                    }
                }
                Op::Owe { work, key } => {
                    let token = marker_token(work, key, seq, n as u64);
                    let marker = Marker { work: work.clone(), key: key.clone(), token };
                    let at = (work.clone(), key.clone());
                    next.lower.put::<Markers>(&mut next.markers, at, marker);
                    owes = true;
                }
                Op::Clear { work, key, token } => {
                    let at = (work.clone(), key.clone());
                    match next.lower.get::<Markers>(&next.markers, &at) {
                        Some(m) if &m.token == token => {}
                        _ if any_token => {}
                        _ => {
                            let why = format!("the marker for {work} is no longer the one that was taken");
                            return Err(constraints::refused(words::MARKER_NOT_YOURS, constraints::KEY_REFUSE_A_TOKEN_USED_TWICE, why));
                        }
                    }
                    CHANGE_LIFE.go(ChangeState::CommittedWorkOwed, ChangeMove::Drain, ChangeState::CommittedClean)?;
                    next.lower.take::<Markers>(&mut next.markers, &at, seq);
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
                    let uses = next.lower.get::<BlobUses>(&next.blob_uses, hash).unwrap_or(0);
                    if uses == 0 && !staged(hash) {
                        return Err(Refusal::new(
                            words::BLOB_MISSING,
                            format!("the large bytes {} were not staged", &hash.to_hex()[..12]),
                        ));
                    }
                    next.lower.put::<BlobUses>(&mut next.blob_uses, *hash, uses + 1);
                }
                Op::DropBlob { hash } => {
                    // A use written with a row's key goes only with that row (its delete or
                    // `DropBlobFor`), so a use without a key cannot take it away.
                    let uses = next.lower.get::<BlobUses>(&next.blob_uses, hash).unwrap_or(0);
                    if uses <= next.lower.get::<BlobRowUses>(&next.blob_row_uses, hash).unwrap_or(0) {
                        return Err(Refusal::new(
                            words::BLOB_NOT_IN_USE,
                            format!("no use without a row's key holds the large bytes {}", &hash.to_hex()[..12]),
                        ));
                    }
                    next.drop_one_use(hash, &mut dropped, seq);
                }
                Op::UseBlobFor { key, hash } => {
                    if !next.rows.contains(key) {
                        return Err(Refusal::new(
                            words::BLOB_ROW_MISSING,
                            format!("a use of large bytes names the row {:?}, which is not there", key.table),
                        ));
                    }
                    let mut used = next
                        .lower
                        .get::<BlobRows>(&next.blob_rows, key)
                        .unwrap_or_default();
                    if used.contains(hash) {
                        continue;
                    }
                    let uses = next.lower.get::<BlobUses>(&next.blob_uses, hash).unwrap_or(0);
                    if uses == 0 && !staged(hash) {
                        return Err(Refusal::new(
                            words::BLOB_MISSING,
                            format!("the large bytes {} were not staged", &hash.to_hex()[..12]),
                        ));
                    }
                    used.insert(*hash);
                    next.lower.put::<BlobRows>(&mut next.blob_rows, key.clone(), used);
                    next.lower.put::<BlobUses>(&mut next.blob_uses, *hash, uses + 1);
                    let with_a_row = next
                        .lower
                        .get::<BlobRowUses>(&next.blob_row_uses, hash)
                        .unwrap_or(0);
                    next.lower.put::<BlobRowUses>(&mut next.blob_row_uses, *hash, with_a_row + 1);
                }
                Op::DropBlobFor { key, hash } => {
                    let mut used = next
                        .lower
                        .get::<BlobRows>(&next.blob_rows, key)
                        .unwrap_or_default();
                    if !used.remove(hash) {
                        return Err(Refusal::new(
                            words::BLOB_NOT_IN_USE,
                            format!("the row {:?} does not use the large bytes {}", key.table, &hash.to_hex()[..12]),
                        ));
                    }
                    if used.is_empty() {
                        next.lower.take::<BlobRows>(&mut next.blob_rows, key, seq);
                    } else {
                        next.lower.put::<BlobRows>(&mut next.blob_rows, key.clone(), used);
                    }
                    next.drop_row_use(hash, seq);
                    next.drop_one_use(hash, &mut dropped, seq);
                }
            }
        }
        let freed = dropped
            .into_iter()
            .filter(|h| !next.lower.has::<BlobUses>(&next.blob_uses, h))
            .collect();
        let outcome = if owes { ChangeState::CommittedWorkOwed } else { ChangeState::CommittedClean };
        Ok(Built { next, freed, outcome })
    }

    /// One use fewer among those written with a row's key.
    fn drop_row_use(&mut self, hash: &BlobHash, seq: u64) {
        match self.lower.get::<BlobRowUses>(&self.blob_row_uses, hash) {
            Some(uses) if uses > 1 => self.lower.put::<BlobRowUses>(&mut self.blob_row_uses, *hash, uses - 1),
            Some(_) => {
                self.lower.take::<BlobRowUses>(&mut self.blob_row_uses, hash, seq);
            }
            None => {}
        }
    }

    /// One use fewer of a blob that has one; at none its file goes after the commit.
    fn drop_one_use(&mut self, hash: &BlobHash, dropped: &mut BTreeSet<BlobHash>, seq: u64) {
        match self.lower.get::<BlobUses>(&self.blob_uses, hash) {
            Some(uses) if uses > 1 => self.lower.put::<BlobUses>(&mut self.blob_uses, *hash, uses - 1),
            Some(_) => {
                self.lower.take::<BlobUses>(&mut self.blob_uses, hash, seq);
                dropped.insert(*hash);
            }
            None => {}
        }
    }

    /// How many uses the blob `hash` has at this moment.
    pub fn uses_of(&self, hash: &BlobHash) -> u64 {
        self.lower.get::<BlobUses>(&self.blob_uses, hash).unwrap_or(0)
    }

    /// How many uses the blob `hash` has at this moment, refusing when a page cannot be read
    /// rather than reading it as zero uses.
    pub fn try_uses_of(&self, hash: &BlobHash) -> Result<u64, Refusal> {
        self.lower
            .try_get::<BlobUses>(&self.blob_uses, hash)
            .map(|uses| uses.unwrap_or(0))
            .map_err(|unread| unread.to_a_writer())
    }

    /// The blobs the row at `key` uses by a use that names it.
    pub fn blobs_of(&self, key: &RowKey) -> Option<BTreeSet<BlobHash>> {
        self.lower.get::<BlobRows>(&self.blob_rows, key)
    }

    /// The blobs the row at `key` uses by a use that names it, refusing when a page cannot be read.
    pub fn try_blobs_of(&self, key: &RowKey) -> Result<Option<BTreeSet<BlobHash>>, Refusal> {
        self.lower
            .try_get::<BlobRows>(&self.blob_rows, key)
            .map_err(|unread| unread.to_a_writer())
    }

    /// The count of the uses written with a row's key, for each blob, as `blob_rows` says them: what a moment read
    /// from an image starts with.
    pub fn count_row_uses(&mut self) {
        let mut counts: BTreeMap<BlobHash, u64> = BTreeMap::new();
        for used in self.blob_rows.values() {
            for hash in used {
                *counts.entry(*hash).or_default() += 1;
            }
        }
        self.blob_row_uses = counts.into();
    }

    /// Marks the table of a row just put or deleted. The three tables of the words are marked as one: the postings
    /// and the word document of a row are read from its list, and one of them written by itself takes that list
    /// apart ([`crate::word_rows`]), so a write to any of the three may change what the others read.
    fn mark_changed(&mut self, table: &Name, mark: u64) {
        // A table already marked for this change holds this mark: marking it again changes nothing.
        let of_words = [TABLE_LIST, TABLE_DOCUMENT, TABLE_POSTING];
        if !of_words.contains(table) {
            if self.changed.get(table) != Some(&mark) {
                self.changed.insert(table.clone(), mark);
            }
            return;
        }
        for table in of_words {
            if self.changed.get(&table) != Some(&mark) {
                self.changed.insert(table, mark);
            }
        }
    }

    /// True when a put or a delete of the row at `key` has entries of an index to file again, or is to be remembered
    /// for an index the files hold and nobody handed in yet.
    fn files_under(&self, key: &RowKey) -> bool {
        self.indexes.iter().any(|index| index.table == key.table) || self.pending.iter().any(|(_, table)| *table == key.table)
    }

    /// Files the row at `key` again in each index of its table, before the step changes it: out from under the keys
    /// `old`, its row there now, gives, in under those `new` gives (a delete gives none).
    fn refile(&mut self, key: &RowKey, old: Option<&Row>, new: Option<&Row>, seq: u64) {
        if self.pending.iter().any(|(_, table)| *table == key.table) {
            self.unfiled.insert(key.clone(), ());
        }
        let indexes = self.indexes.clone();
        for index in indexes.iter().filter(|index| index.table == key.table) {
            let was = old.map(index.keys).unwrap_or_default();
            let now = new.map(index.keys).unwrap_or_default();
            let entry = |filed: &Vec<u8>| (index.name.clone(), filed.clone(), key.key.clone());
            for gone in was.difference(&now) {
                self.lower.take::<Indexed>(&mut self.filed, &entry(gone), seq);
            }
            for came in now.difference(&was) {
                self.lower.put::<Indexed>(&mut self.filed, entry(came), ());
            }
        }
    }

    /// The moment with `index` kept. An index already kept under its name stays as it is. Its entries are made from
    /// the rows of its table this moment holds; where the files hold them whole as of the moment they were written
    /// (`pending`), only the rows changed since are filed again, and no other row of the table is read.
    pub fn with_index(&self, index: RowIndex) -> State {
        if self.indexes.iter().any(|kept| kept.name == index.name) {
            return self.clone();
        }
        let mut next = self.clone();
        let entry =
            |filed: &Vec<u8>, key: &RowKey| (index.name.clone(), filed.clone(), key.key.clone());
        if self.pending.iter().any(|(name, table)| *name == index.name && *table == index.table) {
            let changed = self
                .unfiled
                .iter()
                .map(|(key, _)| key)
                .filter(|key| key.table == index.table);
            for key in changed {
                let was = self.rows.in_files(key).map(|row| (index.keys)(&row)).unwrap_or_default();
                let now = self.rows.get(key).map(|row| (index.keys)(&row)).unwrap_or_default();
                for gone in was.difference(&now) {
                    next.lower.take::<Indexed>(&mut next.filed, &entry(gone, key), self.seq);
                }
                for came in now.difference(&was) {
                    next.lower.put::<Indexed>(&mut next.filed, entry(came, key), ());
                }
            }
            let pending: Vec<(Name, Name)> = self
                .pending
                .iter()
                .filter(|(name, _)| *name != index.name)
                .cloned()
                .collect();
            if pending.is_empty() {
                next.unfiled = SharedMap::default();
            }
            next.pending = Arc::new(pending);
        } else {
            // Entries the files hold under its name from an open before this one are of rows as they were then.
            let first: Filed = (index.name.clone(), Vec::new(), Vec::new());
            let stale: Vec<Filed> = match self.lower.under {
                Some(_) => self.lower.from::<Indexed>(&self.filed, Some(&first)).map(|(entry, ())| entry).take_while(|entry| entry.0 == index.name).collect(),
                None => Vec::new(),
            };
            for entry in &stale {
                next.lower.take::<Indexed>(&mut next.filed, entry, self.seq);
            }
            let first = RowKey { table: index.table.clone(), key: Vec::new() };
            for (key, kept) in self.rows.kept_from(Some(&first), true).take_while(|(key, _)| key.table == index.table) {
                for filed in (index.keys)(&kept.row) {
                    next.lower.put::<Indexed>(&mut next.filed, entry(&filed, &key), ());
                }
            }
        }
        Arc::make_mut(&mut next.indexes).push(index);
        next
    }

    /// Like [`State::with_index`], refusing when any page could not be read so no partial index
    /// is kept or named whole in the next compaction's head.
    pub fn try_with_index(&self, index: RowIndex) -> Result<State, Refusal> {
        if self.indexes.iter().any(|kept| kept.name == index.name) {
            return Ok(self.clone());
        }
        let next = self.with_index(index);
        match self.lower.fault() {
            Some(unread) => Err(unread.to_a_writer()),
            None => Ok(next.with_own_fault()),
        }
    }

    /// The moment with a new table of kinds (ST-7). The table changes which rows a shown view
    /// holds; it moves no reader and takes no commit number (card T8: installing or removing a
    /// pack moves no reader; the feed tells every change of every key, whatever its kind).
    pub fn with_kinds(&self, table: BTreeMap<Name, KindDecl>) -> State {
        let mut next = self.clone();
        // A kind whose reader rule changed refiles its rows' word entries in this same moment.
        next.rows.kinds_replaced(self.kinds.as_deref(), &table);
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

    /// The length of the plain image of this moment ([`State::stream_image`]).
    pub fn image_len(&self) -> usize {
        self.stream_image(None).expect("a moment of the store encodes")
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
        for item in self.feed_after(cursor.through) {
            if last != Some(item.entry.seq) {
                if let Some(previous) = last
                    && items.len() >= limit
                {
                    through = previous;
                    break;
                }
                last = Some(item.entry.seq);
            }
            items.push(item);
        }
        match self.lower.fault() {
            Some(unread) => Err(unread.to_a_writer()),
            None => Ok(FeedPage { items, through }),
        }
    }
}
