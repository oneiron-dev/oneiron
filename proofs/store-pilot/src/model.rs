//! The reference model of the Store: what the door must answer and hold, with no journal, no
//! frame and no crash point in it. Plain maps, a token counter and a list; each rule is written
//! from the Store's contract (`crates/store/src/lib.rs`, `door.rs` doc comments, `NOTES.md`) and
//! from step 3, part 1.3, never from the Store's own code. It holds PF-1 as card T8 decided it: the feed
//! tells every change of every key, whatever its kind; a put under another kind or place is told
//! as a removal under the old first; a change of the kinds known moves no reader.
//!
//! Objective 52 (piece A1, a large file moves), from the doc comments of `WriteHandle::move_large`,
//! `WriteHandle::stage_blob`, `Store::large_kept` and `CopyPair::AS_STAGED`: bytes a row uses lie
//! as staged until a move, then at the pairs the last move named, and a move changes nothing a
//! reader sees.

use core_base::fingerprint::Id;
use core_base::register::{Name, WORD_NO_SUCH_MOVE};
use core_rows::store::{BlobHash, Change, Expected, FeedEntry, Op, Row, RowKey, words};
use core_store::{CopyPacking, CopyPair, Cursor, FeedItem};
use std::collections::{BTreeMap, BTreeSet};

/// A marker's token in the model: one number per write of a marker. The pilot binds each one to
/// the token the Store gave, and requires that token to be one never given before (ST-3).
pub type Token = u64;

/// The words a refused call may end in. When several rules refuse one call, the contract does
/// not say which word wins, so any of them is a right answer.
pub type Refused = BTreeSet<Name>;

/// One place where the model is broken on purpose, to show that the run catches a wrong model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Break {
    /// ST-3: a marker is cleared whatever token the worker hands in.
    ClearIgnoresTheToken,
    /// ST-8: an acknowledge may move a cursor back.
    CursorMayMoveBack,
    /// ST-2 and ST-8: a delete writes no feed entry.
    DeleteTellsTheFeedNothing,
}

#[derive(Clone, Debug, Default)]
pub struct Model {
    /// The number of the last commit.
    pub seq: u64,
    pub rows: BTreeMap<RowKey, Row>,
    pub markers: BTreeMap<(Name, Vec<u8>), Token>,
    pub next_token: Token,
    /// The feed that is kept, in commit order.
    pub feed: Vec<FeedItem>,
    /// Entries of commits up to this one are no longer kept.
    pub pruned_through: u64,
    pub cursors: BTreeMap<Vec<u8>, Cursor>,
    /// The table of kinds last handed in; none before the first.
    pub kinds: Option<BTreeSet<Name>>,
    pub blob_uses: BTreeMap<BlobHash, u64>,
    /// The blobs each row uses by a use that names it (fourth pass); each is counted in `blob_uses`.
    pub blob_rows: BTreeMap<RowKey, BTreeSet<BlobHash>>,
    /// Large bytes whose file is beside the rows: as staged, or at the pairs of a move.
    pub blob_files: BTreeSet<BlobHash>,
    /// Large bytes kept, since a move, as the pairs it named (objective 52): "the bytes of `hash`,
    /// which a row uses, are from here on kept as `pairs`", and "then the old bytes are removed"
    /// (the file as staged); staging them again writes nothing ("Bytes already kept are not written
    /// again"). Each is in `blob_files`, and goes with its file.
    pub moved: BTreeMap<BlobHash, Vec<CopyPair>>,
    /// The rows whose body left its page by a move of texts (objective 52, piece A2), each with the
    /// packing of the file of bodies it lies in: "the bodies of the rows at `keys` are from here on
    /// kept in the folder packed as `packing` says". "A row written again lies whole in its page",
    /// and a row taken out is in no list. From piece A3 the packings of its copies, "ONE COPY FOR
    /// EACH, in the order a read takes them" (`WriteHandle::move_texts_to`).
    pub texts: BTreeMap<RowKey, Vec<CopyPacking>>,
    /// Large bytes staged by `stage_blob` and not bound since by a commit (need G3): no commit
    /// removes their file, also when they were staged while a row used them. An open forgets them.
    pub staged: BTreeSet<BlobHash>,
    pub broken: Option<Break>,
    /// How many puts changed the kind of a row (rule (a) of the mend): a count for the report.
    pub kind_changes: u64,
}

fn one(word: Name) -> Refused {
    BTreeSet::from([word])
}

fn item(seq: u64, key: &RowKey, row: &Row, deleted: bool) -> FeedItem {
    FeedItem {
        entry: FeedEntry { seq, key: key.clone(), kind: row.kind.clone(), deleted },
        place: row.place,
        written: row.stamp.when,
    }
}

impl Model {
    pub fn knows(&self, kind: &Name) -> bool {
        self.kinds.as_ref().is_some_and(|k| k.contains(kind))
    }

    /// A reader whose cursor is older than the kept feed is in a gap (ST-8).
    pub fn in_gap(&self, reader: &[u8]) -> bool {
        self.cursors.get(reader).is_some_and(|c| c.through < self.pruned_through)
    }

    /// A change applied whole, or refused whole (ST-2). `token_of` turns a token the Store gave
    /// back into the model's number; a token the Store never gave is `None`.
    pub fn apply(&self, change: &Change, token_of: &dyn Fn(&Id) -> Option<Token>) -> Result<Model, Refused> {
        let mut refused = Refused::new();
        for e in &change.expects {
            let row = self.rows.get(&e.key);
            let holds = match e.is {
                Expected::Absent => row.is_none(),
                Expected::Present => row.is_some(),
                Expected::Version(v) => row.is_some_and(|r| r.version() == v),
            };
            if !holds {
                refused.insert(words::STALE);
            }
        }
        let last = self.seq;
        let mut next = self.clone();
        next.seq = last + 1;
        let mut dropped = BTreeSet::new();
        // The steps run in order; each sees the steps before it in the same change.
        for op in &change.ops {
            if let Err(why) = next.step(op, last, token_of, &mut dropped) {
                refused.extend(why);
                break;
            }
        }
        if !refused.is_empty() {
            return Err(refused);
        }
        // A commit that binds staged bytes gives back their staging; then the file of large bytes
        // that lost its last use goes after the commit, unless a staging still holds it.
        for op in &change.ops {
            if let Op::UseBlob { hash } | Op::UseBlobFor { hash, .. } = op {
                next.staged.remove(hash);
            }
        }
        let (uses, staged) = (next.blob_uses.clone(), next.staged.clone());
        next.blob_files.retain(|h| !dropped.contains(h) || uses.contains_key(h) || staged.contains(h));
        next.keep_moved_with_their_files();
        Ok(next)
    }

    /// The pairs of a moved file go with the file.
    fn keep_moved_with_their_files(&mut self) {
        let files = &self.blob_files;
        self.moved.retain(|h, _| files.contains(h));
    }

    /// A move of large bytes (objective 52, `WriteHandle::move_large`): "the bytes of `hash`,
    /// which a row uses, are from here on kept as `pairs`, one copy each, in the order a read takes
    /// them"; "No record is written and no commit number moves: readers and answers stay as they
    /// are". "Refused, with nothing changed: no row uses the bytes (`store.blob_not_in_use`)
    /// [...]; the engine keeps no files of pages (`store.stopped`)": `moves_here` is false on such
    /// an engine. The pairs of the pilot always hold a copy in the folder.
    pub fn move_large(&self, hash: &BlobHash, pairs: &[CopyPair], moves_here: bool)
    -> Result<Model, Refused> {
        let mut why = Refused::new();
        if !self.blob_uses.contains_key(hash) {
            why.insert(words::BLOB_NOT_IN_USE);
        }
        if !moves_here {
            why.insert(words::STOPPED);
        }
        if !why.is_empty() {
            return Err(why);
        }
        let mut next = self.clone();
        next.moved.insert(*hash, pairs.to_vec());
        Ok(next)
    }

    /// A move of a text (objective 52, piece A2, `WriteHandle::move_texts`): "the bodies of the rows at
    /// `keys` are from here on kept in the folder packed as `packing` says [...]; with `None` each lies
    /// in the page of its row again"; "A key with no row, with an empty body, or kept so already is
    /// passed over"; "No record is written and no commit number moves". "Refused, with nothing
    /// changed: the engine keeps no files of pages (`store.stopped`)": `moves_here` is false there.
    pub fn move_text(&self, key: &RowKey, packing: Option<CopyPacking>, moves_here: bool)
    -> Result<Model, Refused> {
        if !moves_here {
            return Err(one(words::STOPPED));
        }
        let mut next = self.clone();
        let has_a_body = self.rows.get(key).is_some_and(|row| !row.body.is_empty());
        match packing {
            Some(packing) if has_a_body => {
                next.texts.insert(key.clone(), vec![packing]);
            }
            Some(_) => {}
            None => {
                next.texts.remove(key);
            }
        }
        Ok(next)
    }

    /// A move of texts into several copies or into one unit (objective 52, piece A3,
    /// `WriteHandle::move_texts_to`): "the bodies are from here on kept as `packings` say, ONE COPY
    /// FOR EACH, in the order a read takes them". "With no packing each body lies in the page of
    /// its row again". A key with no row or with an empty body is passed over as in `move_texts`.
    /// "Where the first packing says ONE UNIT, the bodies at `keys` are one unit: they are passed
    /// over only when one file holds them all, packed as told; else all of them move into one
    /// file": how each is kept is the same either way, so the model holds the packings alone, and
    /// the pilot asks the Store that one file holds the unit. A damaged copy changes nothing here:
    /// "a body one of whose copies counts as missing moves like any other, so the copy is written
    /// again, and nothing is removed before the switch". `moves_here` as in [`Model::move_text`].
    pub fn move_texts_to(&self, keys: &[RowKey], packings: &[CopyPacking], moves_here: bool)
    -> Result<Model, Refused> {
        if !moves_here {
            return Err(one(words::STOPPED));
        }
        let mut next = self.clone();
        for key in keys {
            let has_a_body = self.rows.get(key).is_some_and(|row| !row.body.is_empty());
            if packings.is_empty() {
                next.texts.remove(key);
            } else if has_a_body {
                next.texts.insert(key.clone(), packings.to_vec());
            }
        }
        Ok(next)
    }

    fn step(&mut self, op: &Op, last: u64, token_of: &dyn Fn(&Id) -> Option<Token>, dropped: &mut BTreeSet<BlobHash>) -> Result<(), Refused> {
        let seq = self.seq;
        if let Op::Put { key, .. } | Op::Delete { key } = op {
            // "A row written again lies whole in its page"; one taken out lies nowhere.
            self.texts.remove(key);
        }
        match op {
            Op::Put { key, row } => {
                // Card T8: a reader of the old kind or place is told the row left, then the put.
                if let Some(old) = self.rows.get(key).filter(|old| old.kind != row.kind || old.place != row.place).cloned() {
                    self.feed.push(item(seq, key, &old, true));
                    self.kind_changes += 1;
                }
                self.feed.push(item(seq, key, row, false));
                self.rows.insert(key.clone(), row.clone());
            }
            Op::Delete { key } => {
                if let Some(old) = self.rows.remove(key)
                    && self.broken != Some(Break::DeleteTellsTheFeedNothing)
                {
                    self.feed.push(item(seq, key, &old, true));
                }
                // The uses that name the row go with it.
                for hash in self.blob_rows.remove(key).unwrap_or_default() {
                    self.drop_use(&hash, dropped);
                }
            }
            Op::Owe { work, key } => {
                self.markers.insert((work.clone(), key.clone()), self.next_token);
                self.next_token += 1;
            }
            Op::Clear { work, key, token } => {
                let at = (work.clone(), key.clone());
                let held = self.markers.get(&at).copied();
                let its_own = held.is_some() && (held == token_of(token) || self.broken == Some(Break::ClearIgnoresTheToken));
                if !its_own {
                    return Err(one(words::MARKER_NOT_YOURS));
                }
                self.markers.remove(&at);
            }
            Op::Acknowledge { reader, through, at } => {
                let Some(c) = self.cursors.get(reader).copied() else { return Err(one(words::NO_CURSOR)) };
                let mut why = Refused::new();
                if c.through < self.pruned_through {
                    why.insert(words::FEED_GAP);
                }
                if *through < c.through && self.broken != Some(Break::CursorMayMoveBack) {
                    why.insert(words::CURSOR_BACK);
                }
                if *through > last {
                    why.insert(words::CURSOR_AHEAD);
                }
                if !why.is_empty() {
                    return Err(why);
                }
                self.cursors.insert(reader.clone(), Cursor { through: *through, at: *at });
            }
            Op::Resync { reader, through, at } => {
                let mut why = Refused::new();
                // Only a new reader or a reader in a gap takes a fresh state (step 3's rows).
                if self.cursors.contains_key(reader) && !self.in_gap(reader) {
                    why.insert(WORD_NO_SUCH_MOVE);
                }
                if *through < self.pruned_through {
                    why.insert(words::FEED_GAP);
                }
                if *through > last {
                    why.insert(words::CURSOR_AHEAD);
                }
                if self.cursors.get(reader).is_some_and(|c| *through < c.through) {
                    why.insert(words::CURSOR_BACK);
                }
                if !why.is_empty() {
                    return Err(why);
                }
                self.cursors.insert(reader.clone(), Cursor { through: *through, at: *at });
            }
            Op::UseBlob { hash } => {
                let uses = self.blob_uses.get(hash).copied().unwrap_or(0);
                if uses == 0 && !self.blob_files.contains(hash) {
                    return Err(one(words::BLOB_MISSING));
                }
                self.blob_uses.insert(*hash, uses + 1);
            }
            Op::DropBlob { hash } => {
                let by_rows = self.blob_rows.values().filter(|u| u.contains(hash)).count() as u64;
                if self.blob_uses.get(hash).copied().unwrap_or(0) <= by_rows {
                    return Err(one(words::BLOB_NOT_IN_USE));
                }
                self.drop_use(hash, dropped);
            }
            Op::UseBlobFor { key, hash } => {
                if !self.rows.contains_key(key) {
                    return Err(one(words::BLOB_ROW_MISSING));
                }
                if self.blob_rows.get(key).is_some_and(|u| u.contains(hash)) {
                    return Ok(());
                }
                let uses = self.blob_uses.get(hash).copied().unwrap_or(0);
                if uses == 0 && !self.blob_files.contains(hash) {
                    return Err(one(words::BLOB_MISSING));
                }
                self.blob_rows.entry(key.clone()).or_default().insert(*hash);
                self.blob_uses.insert(*hash, uses + 1);
            }
            Op::DropBlobFor { key, hash } => {
                if !self.blob_rows.get_mut(key).is_some_and(|u| u.remove(hash)) {
                    return Err(one(words::BLOB_NOT_IN_USE));
                }
                if self.blob_rows.get(key).is_some_and(BTreeSet::is_empty) {
                    self.blob_rows.remove(key);
                }
                self.drop_use(hash, dropped);
            }
        }
        Ok(())
    }

    fn drop_use(&mut self, hash: &BlobHash, dropped: &mut BTreeSet<BlobHash>) {
        match self.blob_uses.get(hash).copied().unwrap_or(0) {
            0 => {}
            1 => {
                self.blob_uses.remove(hash);
                dropped.insert(*hash);
            }
            n => {
                self.blob_uses.insert(*hash, n - 1);
            }
        }
    }

    /// The scrub (fourth pass): the moment is unchanged; every blob file no use holds is gone,
    /// staged ones too ("stage them again after a scrub"); the stagings stand.
    pub fn scrubbed(&self) -> Model {
        Model { staged: self.staged.clone(), ..self.at_open() }
    }

    /// A new table of kinds (ST-7). It changes which rows the shown view holds, moves no reader
    /// and takes no commit (card T8).
    pub fn set_kinds(&self, known: BTreeSet<Name>) -> Model {
        let mut next = self.clone();
        next.kinds = Some(known);
        next
    }

    /// The feed pruned at `now` (ST-8): a cursor moved within `retention` holds the feed at its
    /// place; with no such cursor, nothing holds it. The floor never moves back.
    pub fn prune(&self, now: u64, retention: u64) -> Model {
        let held = self.cursors.values().filter(|c| now.saturating_sub(c.at.0) <= retention).map(|c| c.through).min();
        let floor = held.unwrap_or(self.seq).min(self.seq).max(self.pruned_through);
        let mut next = self.clone();
        next.feed.retain(|i| i.entry.seq > floor);
        next.pruned_through = floor;
        next
    }

    /// What a reader may read next, all of it: every entry after its cursor, whatever its kind,
    /// in commit order, up to the last commit (ST-8, card T8).
    pub fn read_all(&self, reader: &[u8]) -> Result<(Vec<FeedItem>, u64), Name> {
        let Some(c) = self.cursors.get(reader) else { return Err(words::NO_CURSOR) };
        if self.in_gap(reader) {
            return Err(words::FEED_GAP);
        }
        let items = self.feed.iter().filter(|i| i.entry.seq > c.through).cloned().collect();
        Ok((items, self.seq))
    }

    /// At open, the files of large bytes that no row uses are swept away, and no staging stands.
    pub fn at_open(&self) -> Model {
        let mut next = self.clone();
        let uses = next.blob_uses.clone();
        next.blob_files.retain(|h| uses.contains_key(h));
        next.keep_moved_with_their_files();
        next.staged.clear();
        next
    }

    /// The rows a reader of the shown view sees: those of known kinds.
    pub fn shown_rows(&self) -> BTreeMap<RowKey, Row> {
        self.rows.iter().filter(|(_, r)| self.knows(&r.kind)).map(|(k, r)| (k.clone(), r.clone())).collect()
    }
}

/// The bodies a proof of commit lists (SE-7): "every body the change put that the moment after
/// it holds; a put overwritten in the same change, a delete or a marker is not listed". Read as:
/// at each key, the last put of the change, unless a delete of that key comes after it.
pub fn bodies_put(change: &Change) -> BTreeSet<Id> {
    let mut last: BTreeMap<&RowKey, Option<&[u8]>> = BTreeMap::new();
    for op in &change.ops {
        match op {
            Op::Put { key, row } => {
                last.insert(key, Some(row.body.as_slice()));
            }
            Op::Delete { key } => {
                last.insert(key, None);
            }
            _ => {}
        }
    }
    last.into_values().flatten().map(core_secret::committed_body_digest).collect()
}

/// A bounded range read of `rows` (schedule-8): the rows of `table` with a key from `from`
/// (kept) up to `to` (left out; `None`: to the end of the table), at most `limit`, in key order.
pub fn scan_range(rows: &BTreeMap<RowKey, Row>, table: &Name, from: &[u8], to: Option<&[u8]>, limit: usize) -> Vec<(Vec<u8>, Row)> {
    rows.iter()
        .filter(|(k, _)| &k.table == table && k.key.as_slice() >= from && to.is_none_or(|to| k.key.as_slice() < to))
        .take(limit)
        .map(|(k, r)| (k.key.clone(), r.clone()))
        .collect()
}
