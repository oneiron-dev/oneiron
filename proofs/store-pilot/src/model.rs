//! A reference model in maps and ordered lists, independent of disk format and crash steps.
//! Under PF-1 / T8, a kind or place change removes the old entry before publishing the new
//! one. Changing the set of known kinds never moves a reader.

use core_base::fingerprint::Id;
use core_base::register::{Name, WORD_NO_SUCH_MOVE};
use core_rows::store::{BlobHash, Change, Expected, FeedEntry, Op, Row, RowKey, words};
use core_store::{CopyPacking, CopyPair, Cursor, FeedItem, SnapshotMode};
use std::collections::{BTreeMap, BTreeSet};

/// ST-3 binds each write to a fresh Store token.
pub type Token = u64;

/// When several rules refuse an operation, the contract permits any of their words.
pub type Refused = BTreeSet<Name>;

/// Faults injected only in the model, to exercise the pilot's comparisons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Break {
    ClearIgnoresTheToken,
    CursorMayMoveBack,
    DeleteTellsTheFeedNothing,
}

#[derive(Clone, Debug, Default)]
pub struct Model {
    pub seq: u64,
    pub rows: BTreeMap<RowKey, Row>,
    pub markers: BTreeMap<(Name, Vec<u8>), Token>,
    pub next_token: Token,
    pub feed: Vec<FeedItem>,
    pub pruned_through: u64,
    pub cursors: BTreeMap<Vec<u8>, Cursor>,
    pub kinds: Option<BTreeSet<Name>>,
    pub blob_uses: BTreeMap<BlobHash, u64>,
    /// Row-bound uses also count toward the overall use count.
    pub blob_rows: BTreeMap<RowKey, BTreeSet<BlobHash>>,
    pub blob_files: BTreeSet<BlobHash>,
    /// A moved hash stays in blob_files. Restaging does not change its copy placement.
    pub moved: BTreeMap<BlobHash, Vec<CopyPair>>,
    /// Packings in read order. Rewriting a row returns its body to its page.
    pub texts: BTreeMap<RowKey, Vec<CopyPacking>>,
    /// G3 protects unbound files from commit cleanup. Scrubs and reopens may remove them.
    pub staged: BTreeSet<BlobHash>,
    pub broken: Option<Break>,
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
        // The last use releases the file unless a fresh staging still holds it.
        next.blob_files.retain(|h| {
            !dropped.contains(h) || next.blob_uses.contains_key(h) || next.staged.contains(h)
        });
        next.keep_moved_with_their_files();
        Ok(next)
    }

    /// The pairs of a moved file go with the file.
    fn keep_moved_with_their_files(&mut self) {
        self.moved.retain(|h, _| self.blob_files.contains(h));
    }

    /// A move changes copy placement without a new commit. Only the journal keeps pages.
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

    /// Empty packings put a body back in its page. A unit shares one file, which the
    /// pilot checks independently of the ordered packings recorded here.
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
                if let Some(old) = self.rows.insert(key.clone(), row.clone())
                    && (old.kind != row.kind || old.place != row.place)
                {
                    self.feed.push(item(seq, key, &old, true));
                    self.kind_changes += 1;
                }
                self.feed.push(item(seq, key, row, false));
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
            Op::Acknowledge { reader, through, at } | Op::Resync { reader, through, at } => {
                let previous = self.cursors.get(reader);
                let mut why = Refused::new();
                let resync = matches!(op, Op::Resync { .. });
                let from = if resync {
                    // Only a new reader or a reader in a gap may install a fresh state.
                    if previous.is_some() && !self.in_gap(reader) {
                        why.insert(WORD_NO_SUCH_MOVE);
                    }
                    *through
                } else {
                    previous.ok_or_else(|| one(words::NO_CURSOR))?.through
                };
                if from < self.pruned_through {
                    why.insert(words::FEED_GAP);
                }
                if *through > last {
                    why.insert(words::CURSOR_AHEAD);
                }
                let check_back = resync || self.broken != Some(Break::CursorMayMoveBack);
                if check_back && previous.is_some_and(|c| *through < c.through) {
                    why.insert(words::CURSOR_BACK);
                }
                if !why.is_empty() {
                    return Err(why);
                }
                self.cursors.insert(reader.clone(), Cursor { through: *through, at: *at });
            }
            Op::UseBlob { hash } | Op::UseBlobFor { hash, .. } => {
                // A repeated use by the same row consumes staging without adding a use.
                self.staged.remove(hash);
                if let Op::UseBlobFor { key, .. } = op {
                    if !self.rows.contains_key(key) {
                        return Err(one(words::BLOB_ROW_MISSING));
                    }
                    if !self.blob_rows.entry(key.clone()).or_default().insert(*hash) {
                        return Ok(());
                    }
                }
                let uses = self.blob_uses.entry(*hash).or_default();
                if *uses == 0 && !self.blob_files.contains(hash) {
                    return Err(one(words::BLOB_MISSING));
                }
                *uses += 1;
            }
            Op::DropBlob { hash } => {
                let by_rows = self.blob_rows.values().filter(|u| u.contains(hash)).count() as u64;
                if self.blob_uses.get(hash).copied().unwrap_or(0) <= by_rows {
                    return Err(one(words::BLOB_NOT_IN_USE));
                }
                self.drop_use(hash, dropped);
            }
            Op::DropBlobFor { key, hash } => {
                let uses = self.blob_rows.get_mut(key).ok_or_else(|| one(words::BLOB_NOT_IN_USE))?;
                if !uses.remove(hash) {
                    return Err(one(words::BLOB_NOT_IN_USE));
                }
                if uses.is_empty() {
                    self.blob_rows.remove(key);
                }
                self.drop_use(hash, dropped);
            }
        }
        Ok(())
    }

    fn drop_use(&mut self, hash: &BlobHash, dropped: &mut BTreeSet<BlobHash>) {
        let uses = self.blob_uses.get_mut(hash).expect("the model only drops existing uses");
        *uses -= 1;
        if *uses == 0 {
            self.blob_uses.remove(hash);
            dropped.insert(*hash);
        }
    }

    /// A scrub removes unused files, even staged ones. The stagings themselves stand.
    pub fn scrubbed(&self) -> Model {
        let mut next = self.clone();
        next.sweep();
        next
    }

    /// A new table of kinds (ST-7). It changes which rows the shown view holds, moves no reader
    /// and takes no commit (card T8).
    pub fn set_kinds(&self, known: BTreeSet<Name>) -> Model {
        let mut next = self.clone();
        next.kinds = Some(known);
        next
    }

    /// ST-8 keeps entries for recent cursors and never moves the floor back.
    pub fn prune(&self, now: u64, retention: u64) -> Model {
        let held = self.cursors.values().filter(|c| now.saturating_sub(c.at.0) <= retention).map(|c| c.through).min();
        let floor = held.unwrap_or(self.seq).min(self.seq).max(self.pruned_through);
        let mut next = self.clone();
        next.feed.retain(|i| i.entry.seq > floor);
        next.pruned_through = floor;
        next
    }

    /// ST-8 / T8 covers all kinds, regardless of the current table of known kinds.
    pub fn read_all(&self, reader: &[u8]) -> Result<(&[FeedItem], u64), Name> {
        let Some(c) = self.cursors.get(reader) else { return Err(words::NO_CURSOR) };
        if self.in_gap(reader) {
            return Err(words::FEED_GAP);
        }
        let first = self.feed.partition_point(|item| item.entry.seq <= c.through);
        Ok((&self.feed[first..], self.seq))
    }

    pub fn at_open(&mut self) {
        self.sweep();
        self.staged.clear();
    }

    fn sweep(&mut self) {
        self.blob_files.retain(|h| self.blob_uses.contains_key(h));
        self.keep_moved_with_their_files();
    }

    fn visible(&self, mode: SnapshotMode, row: &Row) -> bool {
        mode == SnapshotMode::Raw || self.knows(&row.kind)
    }

    pub fn row(&self, mode: SnapshotMode, key: &RowKey) -> Option<&Row> {
        self.rows.get(key).filter(|row| self.visible(mode, row))
    }

    /// Schedule 8 uses a half-open interval, in key order.
    pub fn scan(
        &self, mode: SnapshotMode, table: &Name, from: &[u8], to: Option<&[u8]>, limit: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        self.rows.iter()
            .filter(|(k, r)| &k.table == table && self.visible(mode, r))
            .filter(|(k, _)| k.key.as_slice() >= from && to.is_none_or(|end| k.key.as_slice() < end))
            .take(limit)
            .map(|(k, r)| (k.key.clone(), r.clone()))
            .collect()
    }
}

/// SE-7 covers final puts only. A later overwrite or delete cancels an earlier put.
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
