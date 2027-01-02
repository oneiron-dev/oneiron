//! What a row is and what a change of rows is: the Store's plain values.
//!
//! Owner: Store (`core-store`). Here are the values a notion, the Gate and a pack's body are built against: the key
//! of a row, its stamp, a draft, what a body wants and expects ([`Batch`]), one moment of the vault for reading
//! ([`View`]), a marker of work owed, the steps of a judged change ([`Op`], [`Change`]), a feed entry, the words a
//! refusal of the Store ends in, and the declaration of a kind of row ([`mod@kinds`]). The engines, the one write handle,
//! snapshots, the feed's state and the life tables stay in `core-store`. A value here is not proof of standing and
//! not a way to commit.

pub mod kinds;
pub use kinds::{
    BirthTerm, CORE_PREFIXES, DocumentForm, FromOwnArchive, Indexed, KEY_PART, KeeperPort,
    KindDecl, OverLive, ReaderRule, SettlementBookkeeping, Shape, Travel, WrittenApart,
    core_only_table, key_in_parts, subject_of_key,
};

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use crate::readers::Readers;
use crate::scope::{Moment, Place};
use serde::{Deserialize, Serialize};

/// The words a refusal of the Store can end in.
pub mod words {
    use core_base::register::Name;
    /// An expectation of the change no longer holds (GA-6: refused, not merged).
    pub const STALE: Name = Name::new("store.stale");
    /// A marker was cleared with a token that is no longer the marker's (ST-3).
    pub const MARKER_NOT_YOURS: Name = Name::new("store.marker_not_yours");
    /// Another process holds the writer lock (ST-1).
    pub const WRITER_LOCKED: Name = Name::new("store.writer_locked");
    /// The format stamp on disk is not exactly this build's (ST-4).
    pub const FORMAT_MISMATCH: Name = Name::new("store.format_mismatch");
    /// The files could not be read or written.
    pub const IO: Name = Name::new("store.io");
    /// A staging write of large bytes failed (a full disk, a folder that cannot be written) and nothing of the part
    /// is left on the disk: the act that staged it is refused and the store stays open.
    pub const STAGING_NOT_WRITTEN: Name = Name::new("store.staging_not_written");
    /// A reader's cursor is older than the feed that is kept (ST-8).
    pub const FEED_GAP: Name = Name::new("store.feed_gap");
    /// The key handed in does not open this store's files.
    pub const KEY_MISMATCH: Name = Name::new("store.key_mismatch");
    /// A record of the journal before its last one cannot be read; nothing is dropped (ST-2).
    pub const DAMAGED: Name = Name::new("store.damaged");
    /// The engine stopped after a write that failed (or at a crash point); the store must be
    /// opened again, and the journal then holds each change whole or not at all.
    pub const STOPPED: Name = Name::new("store.stopped");
    /// A reader that has no place in the feed yet: it takes a fresh state first (ST-8).
    pub const NO_CURSOR: Name = Name::new("store.no_cursor");
    /// A cursor would move back (ST-8).
    pub const CURSOR_BACK: Name = Name::new("store.cursor_back");
    /// A cursor would move past the last commit.
    pub const CURSOR_AHEAD: Name = Name::new("store.cursor_ahead");
    /// A change uses large bytes that were never staged.
    pub const BLOB_MISSING: Name = Name::new("store.blob_missing");
    /// A change drops a use of large bytes that no row uses.
    pub const BLOB_NOT_IN_USE: Name = Name::new("store.blob_not_in_use");
    /// A use of large bytes names a row that is not there (fourth pass).
    pub const BLOB_ROW_MISSING: Name = Name::new("store.blob_row_missing");
    /// The bytes of a blob are read from a raw snapshot only: a blob is content (fourth pass).
    pub const RAW_VIEW_ONLY: Name = Name::new("store.raw_view_only");
    /// A write would pass the room the store may take at its place (the Setting `store.room_bytes`): the act is
    /// refused and nothing of it is written; reads and an erase go on, and with room again the same act lands.
    pub const NO_ROOM: Name = Name::new("store.no_room");
    /// A reader kept a moment that an erase has let go since: it reads again at the newest moment.
    pub const MOMENT_GONE: Name = Name::new("store.moment_gone");
    /// An ask needs the word index while the Store has let it go and makes it again, and the rows the words stand
    /// for are too many to answer it from them one by one: the ask is asked again when the index is made.
    pub const WORD_INDEX_BEING_MADE: Name = Name::new("store.word_index_being_made");
}

/// The refusals of a materialized folder (need G38; the Store's `folder.rs`).
pub mod folder_words {
    use core_base::register::Name;
    /// The store keeps no files (the engine in memory): it has no folder.
    pub const NO_DISK: Name = Name::new("store.folder_needs_disk");
    /// An erase is not done in every folder yet: a folder no manifest names is on the disk, or
    /// staged bytes of the erased row are not removed.
    pub const ERASE_OWED: Name = Name::new("store.folder_erase_owed");
}

/// Every word of [`mod@words`], for the build's check that no word is declared twice.
pub fn words() -> Vec<Name> {
    use words::*;
    vec![
        STALE,
        MARKER_NOT_YOURS,
        WRITER_LOCKED,
        FORMAT_MISMATCH,
        IO,
        FEED_GAP,
        KEY_MISMATCH,
        DAMAGED,
        STOPPED,
        NO_CURSOR,
        CURSOR_BACK,
        CURSOR_AHEAD,
        BLOB_MISSING,
        BLOB_NOT_IN_USE,
        BLOB_ROW_MISSING,
        RAW_VIEW_ONLY,
        NO_ROOM,
        MOMENT_GONE,
        WORD_INDEX_BEING_MADE,
        folder_words::NO_DISK,
        folder_words::ERASE_OWED,
    ]
}

pub const PURPOSE_ROW_VERSION: Purpose = Purpose::new("store.row_version");
pub const PURPOSE_MARKER: Purpose = Purpose::new("store.marker");
/// The purpose of the id of a materialized folder's lease (need G38).
pub const PURPOSE_FOLDER_LEASE: Purpose = Purpose::new("store.folder_lease");
/// The purpose of the key of a row of [`TABLE_LAST_USE`]: a fingerprint of the used thing's table and key.
pub const PURPOSE_LAST_USE: Purpose = Purpose::new("store.last_use");

/// Every purpose of the Store's ids, for the Gate's registry of purposes.
pub fn purposes() -> Vec<Purpose> {
    vec![PURPOSE_ROW_VERSION, PURPOSE_MARKER, PURPOSE_FOLDER_LEASE, PURPOSE_LAST_USE]
}

/// The key of one row: a table and a key inside it. A pack's tables sit under the pack's own
/// name as a prefix (`mail.message`); the Gate checks that, the Store does not judge.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RowKey {
    pub table: Name,
    #[serde(with = "crate::form::bytes")]
    pub key: Vec<u8>,
}

impl RowKey {
    pub fn new(table: Name, key: impl Into<Vec<u8>>) -> RowKey {
        RowKey { table, key: key.into() }
    }
    /// A row keyed by an id.
    pub fn by_id(table: Name, id: Id) -> RowKey {
        RowKey { table, key: id.to_stored().to_vec() }
    }
}

/// Who, when and on what basis: written by the Gate on every row, never by a body
/// (DESIGN.md 4.4: a pack may never "stamp who, when or on what basis").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    /// The proved person, machine or pack that acted.
    pub who: Id,
    /// The recording clock, read inside the write.
    pub when: Moment,
    /// The act this row was written by (the id of its receipt).
    pub basis: Id,
    /// The machine the act was applied on.
    pub machine: Id,
}

/// A stored row: its kind, its place, its stamp, and a body the Store does not read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    /// The declared kind of row. A kind this machine does not know is kept untouched (ST-7).
    pub kind: Name,
    /// Where the row sits. Every row carries its place.
    pub place: Place,
    pub stamp: Stamp,
    #[serde(with = "crate::form::bytes")]
    pub body: Vec<u8>,
    /// Who may read the row beside the Owner ([`Readers`]), set by the Gate alone. `None`: the row is not held.
    /// It sits with the place (not in the stamp, not in the body) and is written LAST: the stored form skips it
    /// when absent, so a row of a build before it keeps its bytes and its version. A positional encoding of a row
    /// (a unit, an image) never derives from this type: it goes through a wire struct of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub readers: Option<Readers>,
}

impl Row {
    /// A row from its parts, held by nobody's list (`readers` absent). Every place that makes a row calls this (or
    /// [`Draft::stamped`]), not a literal; a row made from another row's parts takes its readers with
    /// [`Row::with_readers`].
    pub fn new(kind: Name, place: Place, stamp: Stamp, body: Vec<u8>) -> Row {
        Row { kind, place, stamp, body, readers: None }
    }
    /// This row with these readers: how a copy of a row keeps the field of the row it copies.
    pub fn with_readers(self, readers: Option<Readers>) -> Row {
        Row { readers, ..self }
    }
    /// The version of this row: an id of all its bytes. Used in an [`Expectation`]. The readers are a fifth part
    /// when set and no part when absent: a row of a build before them keeps its version.
    // TRIAL[seam-T16]: an id of positional bytes made for the purpose; brief 06 keeps a row as `to_stored` and its version is then the pin of those bytes (`form::pin_of_stored`).
    pub fn version(&self) -> Id {
        let place = postcard::to_allocvec(&self.place).expect("a place encodes");
        let stamp = postcard::to_allocvec(&self.stamp).expect("a stamp encodes");
        let parts: [&[u8]; 4] = [self.kind.as_str().as_bytes(), &place, &stamp, &self.body];
        match &self.readers {
            None => Id::of(PURPOSE_ROW_VERSION, &parts),
            Some(readers) => Id::of(PURPOSE_ROW_VERSION, &[&parts[..], &[readers.to_bytes().as_slice()]].concat()),
        }
    }
    /// Reads the body as a value.
    // TRIAL[seam-T16]: positional, and an unreadable body reads as an absent one; briefs 06 and 20 move the notions' bodies to `read_in_form`.
    pub fn read<T: for<'a> Deserialize<'a>>(&self) -> Option<T> {
        postcard::from_bytes(&self.body).ok()
    }

    // CHOICE[T16]: a row's stored bytes are the stored form, version 1, of the whole row; its version is the pin of those bytes.
    /// The stored bytes of this row ([`crate::form`], version 1): kind, place, stamp and body, each by name.
    pub fn to_stored(&self) -> Vec<u8> {
        crate::form::encode(self).expect("a row is plain data: a name, ids, numbers and bytes")
    }
    /// Reads a row back from its stored bytes.
    pub fn from_stored(stored: &[u8]) -> Result<Row, crate::form::FormError> {
        crate::form::decode(stored)
    }
    /// Reads a body written with [`Draft::in_form`]. A body that does not read is an error, not an absent row.
    pub fn read_in_form<T: Serialize + serde::de::DeserializeOwned>(&self) -> Result<T, crate::form::FormError> {
        crate::form::decode(&self.body)
    }
    /// Reads one field of a body written with [`Draft::in_form`], by the name its writer declared for it.
    pub fn field_in_form<T: serde::de::DeserializeOwned>(
        &self,
        name: &str,
    ) -> Result<T, crate::form::FormError> {
        crate::form::field(&self.body, name)
    }
}

/// A row in a POSITIONAL encoding (postcard): its four parts, then its readers ALWAYS (absent as one byte). `Row`'s own
/// derive skips an absent field, which only the named stored form reads back: a positional answer, unit or image that
/// holds a row writes it with `#[serde(with = "core_rows::store::row_positional")]`, never through the derive.
pub mod row_positional {
    use super::{Name, Place, Readers, Row, Stamp};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize, Deserialize)]
    struct Wire {
        kind: Name,
        place: Place,
        stamp: Stamp,
        #[serde(with = "crate::form::bytes")]
        body: Vec<u8>,
        readers: Option<Readers>,
    }

    pub fn serialize<S: Serializer>(row: &Row, to: S) -> Result<S::Ok, S::Error> {
        Wire { kind: row.kind.clone(), place: row.place, stamp: row.stamp, body: row.body.clone(), readers: row.readers.clone() }.serialize(to)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Row, D::Error> {
        let w = Wire::deserialize(from)?;
        Ok(Row::new(w.kind, w.place, w.stamp, w.body).with_readers(w.readers))
    }
}

/// A row a body wants written: everything but the stamp.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    pub key: RowKey,
    pub kind: Name,
    pub place: Place,
    #[serde(with = "crate::form::bytes")]
    pub body: Vec<u8>,
    /// The readers the row will carry ([`Row::readers`]). A body's draft never sets them: the Gate refuses a body's
    /// draft that does (`gate.draft_names_readers`) and alone sets the field. A copy of a row made by the core (a
    /// bring-in, a conflict copy) carries the readers of the row it copies with [`Draft::with_readers`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub readers: Option<Readers>,
}

impl Draft {
    /// A draft from its parts, the body already encoded, naming no readers. Every place that makes a draft calls
    /// this, [`Draft::of`] or [`Draft::in_form`], not a literal, so that a change of a draft's parts is made here once.
    pub fn new(key: RowKey, kind: Name, place: Place, body: Vec<u8>) -> Draft {
        Draft { key, kind, place, body, readers: None }
    }
    /// This draft carrying the readers of the row it copies (core only: a body's draft that names readers is refused).
    pub fn with_readers(self, readers: Option<Readers>) -> Draft {
        Draft { readers, ..self }
    }
    /// The key and the row this draft becomes under `stamp`: the one place a draft turns into a row. The row takes
    /// the draft's readers unchanged.
    pub fn stamped(self, stamp: &Stamp) -> (RowKey, Row) {
        (self.key, Row::new(self.kind, self.place, *stamp, self.body).with_readers(self.readers))
    }
    /// A draft whose body is the encoding of `value`.
    // TRIAL[seam-T16]: a positional body, which a new field of the body's type breaks; each notion's brief moves its rows to `in_form`.
    pub fn of<T: Serialize>(key: RowKey, kind: Name, place: Place, value: &T) -> Draft {
        Draft::new(key, kind, place, postcard::to_allocvec(value).expect("a row body encodes"))
    }
    /// A draft whose body is the stored form, version 1, of `value` ([`crate::form`]): read with [`Row::read_in_form`].
    pub fn in_form<T: Serialize>(key: RowKey, kind: Name, place: Place, value: &T) -> Result<Draft, crate::form::FormError> {
        Ok(Draft::new(key, kind, place, crate::form::encode(value)?))
    }
}

/// One thing a body wants changed.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Want {
    Put(Draft),
    Delete(RowKey),
    /// Work owed after the commit (an index to fill, a held act to resume): a marker is written
    /// in the same commit and `tick` picks it up (step 3, "A marker, not a callback").
    Owe { work: Name, key: Vec<u8> },
}

/// What a body expects to be still true of one row when its batch is applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Expected {
    Absent,
    Present,
    /// The row is there with exactly this [`Row::version`].
    Version(Id),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Expectation {
    pub key: RowKey,
    pub is: Expected,
}

/// What a verb's body answers with: the rows it wants changed and what it expects to be still
/// true. The Gate applies it whole in one commit, or refuses a stale one (DESIGN.md 4.7; GA-6).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Batch {
    pub expects: Vec<Expectation>,
    pub wants: Vec<Want>,
    /// The rows that use large bytes the body staged ([`BlobUse`]).
    #[serde(default)]
    pub uses: Vec<BlobUse>,
}

// CHOICE[large-bytes]: a body binds staged bytes to one row of its batch; the hash alone opens nothing, and a read goes through a view that shows that row.
/// A proposal that the row at `key` uses the large bytes with this hash. The bytes were staged through the
/// pack contract, and the row is one this batch puts or one the view shows. The Gate judges it with the batch,
/// and the Store pins the bytes for that row in the commit and drops the pin when the row goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlobUse {
    pub key: RowKey,
    pub hash: BlobHash,
}

/// A stretch of large bytes to read: `len` bytes from `from`. A stretch that ends past the end is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ByteRange {
    pub from: u64,
    pub len: u64,
}

impl Batch {
    pub fn new() -> Batch {
        Batch::default()
    }
    pub fn expect(mut self, key: RowKey, is: Expected) -> Batch {
        self.expects.push(Expectation { key, is });
        self
    }
    pub fn put(mut self, draft: Draft) -> Batch {
        self.wants.push(Want::Put(draft));
        self
    }
    pub fn delete(mut self, key: RowKey) -> Batch {
        self.wants.push(Want::Delete(key));
        self
    }
    pub fn owe(mut self, work: Name, key: impl Into<Vec<u8>>) -> Batch {
        self.wants.push(Want::Owe { work, key: key.into() });
        self
    }
    /// The row at `key` uses the staged large bytes with this hash.
    pub fn use_blob(mut self, key: RowKey, hash: BlobHash) -> Batch {
        self.uses.push(BlobUse { key, hash });
        self
    }
    /// Joins another batch onto this one (the Gate joins the body's batch with its own rows).
    pub fn and(mut self, mut other: Batch) -> Batch {
        self.expects.append(&mut other.expects);
        self.wants.append(&mut other.wants);
        self.uses.append(&mut other.uses);
        self
    }
    pub fn is_empty(&self) -> bool {
        self.wants.is_empty() && self.uses.is_empty()
    }
}

/// An index of one table's rows that a store may keep in memory beside them, never in them (row
/// m3-go-open-asks-read-by-person): no row, no commit, no stored form and nothing a peer is sent carries it. `keys`
/// says under which keys a row is filed (none: it is not filed) and reads that row alone, so the index of a moment
/// is a function of that moment's rows. A store keeps one index by name.
#[derive(Clone, Debug)]
pub struct RowIndex {
    pub name: Name,
    /// The one table it files.
    pub table: Name,
    pub keys: fn(&Row) -> std::collections::BTreeSet<Vec<u8>>,
}

/// One [`RowIndex`] of a base view kept for the rows an overlay lays over it too. Each laid row is filed once, as it
/// comes, so a commit that asks the index about every row it lands does not read the whole table each time.
#[derive(Clone, Debug)]
pub struct LaidIndex {
    index: RowIndex,
    /// A key of the index, then the key of a row that was laid under it. A row laid again may leave an entry that no
    /// longer holds: [`LaidIndex::indexed`] reads each row as it stands.
    filed: std::collections::BTreeSet<(Vec<u8>, Vec<u8>)>,
}

impl LaidIndex {
    pub fn new(index: RowIndex) -> LaidIndex {
        LaidIndex { index, filed: std::collections::BTreeSet::new() }
    }
    /// Files `row` as it is laid at `key` (`None`: it is taken away, and nothing is filed).
    pub fn file(&mut self, key: &RowKey, row: Option<&Row>) {
        if self.index.table == key.table
            && let Some(row) = row
        {
            let under = (self.index.keys)(row).into_iter();
            self.filed.extend(under.map(|under| (under, key.key.clone())));
        }
    }
    /// [`View::indexed`] of the overlay `over` on `base`: what the base files under the key and what was filed as it
    /// was laid, each row as it stands in `over`. `None` for another index, or where the base keeps none.
    pub fn indexed(
        &self,
        over: &dyn View,
        base: &dyn View,
        index: &RowIndex,
        under: &[u8],
    ) -> Option<Vec<(Vec<u8>, Row)>> {
        if self.index.name != index.name {
            return None;
        }
        let base = base.indexed(index, under)?.into_iter();
        let laid = self.filed.range((under.to_vec(), Vec::new())..);
        let laid = laid.take_while(|(at, _)| at == under);
        let laid = laid.map(|(_, key)| key.clone());
        let keys: std::collections::BTreeSet<Vec<u8>> =
            base.map(|(key, _)| key).chain(laid).collect();
        let stands = |key: Vec<u8>| {
            let row = over.get(&RowKey::new(index.table.clone(), key.as_slice()))?;
            (index.keys)(&row).contains(under).then_some((key, row))
        };
        Some(keys.into_iter().filter_map(stands).collect())
    }
}

/// How many rows a scan that may be cut takes at a time: the clock is asked before each lot ([`View::past_deadline`]).
pub const ROWS_A_LOOK: usize = 128;

/// How many of the rows it found a read looks at whatever the time ([`View::has_time_for`]).
pub const LOOKED_AT_PAST_DEADLINE: usize = 20;

/// One staged change over a base [`View`]: either a staged row or a tombstone deleting any row below.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StagedEntry {
    Put(Row),
    Delete,
}

/// True only for memory search-index tables that may be probed non-recordingly through
/// [`View::probe_search_index_get`] / [`View::probe_search_index_scan_in_time`] (and `*_over`).
/// Content tables, side tables (`TABLE_LINEAGE`, `TABLE_MARK`, `TABLE_ARCHIVED`, `TABLE_HOLDERS`),
/// `TABLE_COUNT`, and all non-index tables strictly fail closed.
pub fn is_search_index_table(table: &Name) -> bool {
    *table == crate::words::TABLE_LIST
        || *table == crate::words::TABLE_POSTING
        || *table == crate::words::TABLE_DOCUMENT
        || table.as_str() == "memory.index.graph.edge"
        || table.as_str() == "memory.index.vector.text"
        || table.as_str() == "memory.index.vector.entry"
        || table.as_str() == "memory.index.vector.node"
        || table.as_str() == "memory.index.order"
        || table.as_str() == "memory.index.order.row"
}

/// Staged overlay state laid over a base [`View`] for [`View::document_admitted_over`],
/// [`View::row_admitted_for_all_holders_over`], and [`View::probe_search_index_get_over`],
/// preserving tombstones across arbitrary nested overlays.
pub trait StagedView {
    /// `Some(StagedEntry::Put(row))` if staged present, `Some(StagedEntry::Delete)` if staged
    /// deleted (suppressing lower layers), or `None` if untouched by this staged layer.
    fn staged_get(&self, key: &RowKey) -> Option<StagedEntry>;

    /// Every staged key (puts AND tombstones) in `table` starting with `prefix`, in key order.
    fn staged_scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, StagedEntry)>;
}

/// One moment of the vault, for reading. A reader keeps one moment (ST-5).
///
/// The Gate hands a body a view that is already narrowed to what the caller may see; such a
/// narrowed view implements this same trait.
pub trait View {
    /// In-memory word counts and posting order on a whole snapshot only.
    /// A view that filters or overlays rows must not forward this.
    fn word_index(&self) -> Option<&dyn crate::words::WordIndex> {
        None
    }
    /// The rows the words of `query` find, best first (its limit is the caller's to keep: `each` says false when it has
    /// enough), by the counts kept beside the rows and narrowed as this view narrows, or, with a `scope`, to what that
    /// value admits: the same rows, order and scores as a search over the index rows this view gives. `None`, and
    /// `each` not called: this view keeps none, or cannot answer this query so; the caller reads the index rows.
    fn find_words(
        &self,
        query: &crate::memory::Query,
        scope: Option<&crate::scope::ScopeValue>,
        each: &mut dyn FnMut(crate::memory::Hit) -> bool,
    ) -> Option<()> {
        let _ = (query, scope, each);
        None
    }

    /// The rows at `keys` are about to be read (the hits of one question): a view over files asks the disk for the
    /// pages and the packed pieces of their bodies it does not hold together, eight at a time, so the reads that
    /// follow find them at hand. It answers nothing: a read that follows says what could not be given.
    fn ahead(&self, keys: &[RowKey]) {
        let _ = keys;
    }

    /// Whether the act this view reads for has spent its deadline (`core_pack_api::ActInput::deadline_ms`). A search, a
    /// walk or a list asks it before each further piece of its work, and only where there is more of it: on a yes it
    /// stops and answers with what it found by then, never with an error. The view takes that yes for a cut, stays with
    /// it, and the act's receipt says `partial`. A view that was given no deadline says no.
    fn past_deadline(&self) -> bool {
        false
    }
    /// Whether a read that has looked at `looked` of the rows it found looks at one more: at the first
    /// [`LOOKED_AT_PAST_DEADLINE`] whatever the time, so that a search cut short gives the best it found and a list read
    /// page by page goes on; at each after them while the act has time.
    fn has_time_for(&self, looked: usize) -> bool {
        looked < LOOKED_AT_PAST_DEADLINE || !self.past_deadline()
    }
    /// A search, a walk or a count begins (`true`) or ends (`false`) to weigh rows (objective 52): a row this view gives
    /// between the two is weighed, not handed to the act, unless [`View::returns`] names it after or the act reads it
    /// by itself; a thing a search weighed and did not return is no use of it. The two nest, each begin with its end.
    /// A view that keeps no uses does nothing.
    fn weighs(&self, _begins: bool) -> bool {
        false
    }
    /// The row at `key`, given while a search weighed, is handed back whole (a hit the search returns): a use of it.
    /// A view that keeps no uses does nothing.
    fn returns(&self, _key: &RowKey) {}
    /// [`View::scan`], each row handed to `each` while the act has time. False: the deadline cut it, and the rows
    /// handed over are the first of them.
    fn scan_in_time(&self, table: &Name, prefix: &[u8], each: &mut dyn FnMut(Row)) -> bool {
        for (at, (_, row)) in self.scan(table, prefix).into_iter().enumerate() {
            if at % ROWS_A_LOOK == 0 && self.past_deadline() {
                return false;
            }
            each(row);
        }
        true
    }

    fn get(&self, key: &RowKey) -> Option<Row>;
    /// An optional display input. An act view also checks the row and its sources
    /// against every reader before serving it. A store without act readers just
    /// reads it. Never use absence here to decide authority or replace a row.
    fn get_for_display(&self, key: &RowKey) -> Option<Row> {
        self.get(key)
    }
    /// The rows of `table` whose key starts with `prefix`, in key order.
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)>;
    /// The number of the last commit this view sees.
    fn seq(&self) -> u64;
    /// What a read of this view could not give, if one could not: a part of the store that cannot be read
    /// (`store.damaged`), or a moment that an erase let go since the view was taken (`store.moment_gone`). Such a
    /// read answered as if nothing were there. Whoever commits on what it read here, or answers with it, asks this
    /// first, so "could not be read" never ends as "no such row". A view that reads memory alone says none; a view
    /// over another view forwards the ask.
    fn fault(&self) -> Option<core_base::register::Refusal> {
        None
    }
    /// The act's CALLER alone, as this view judges the row at `key` for a read: that reader's own scope value for
    /// the row (made over the row's worlds and its sources', as the view makes it for each reader), never one met
    /// with another holder on the way or the audience. What a core body's write judges its target by (the row a
    /// caller is not shown is a row that caller cannot write: `core_memory::write_target`). `None` from a view that
    /// judges no caller (the Store's snapshot, a test bench), and for a key with no row. It can NOT give a row.
    fn callers_value(&self, _key: &RowKey) -> Option<crate::scope::ScopeValue> {
        None
    }
    /// The reader rule the kind named declares, as the kinds in force here say (`None`: a view that knows no
    /// kinds, or a kind not in force). What Memory's one judge reads to hold a row of a `ReaderRule::Holders` kind
    /// that has no holders row by NO member (the Owner alone), never open. It can NOT give a row.
    fn kind_of(&self, _kind: &Name) -> Option<ReaderRule> {
        None
    }
    /// True when this view does not withhold `entity`'s whole document (for example, when a
    /// narrowed reader excludes an edit or lineage source of the document while keeping the entity
    /// row itself visible).
    fn document_admitted(&self, _entity: crate::memory::EntityId) -> bool {
        true
    }
    /// True when this view does not withhold `entity`'s whole document once `staged` changes (puts
    /// and tombstones) are laid over it (`None`: this view does not evaluate against a staged
    /// overlay; the overlay falls back to [`View::document_admitted`]).
    fn document_admitted_over(
        &self,
        _staged: &dyn StagedView,
        _entity: crate::memory::EntityId,
    ) -> Option<bool> {
        None
    }
    /// True when every judging holder of this view admits reading `key`, evaluated strictly
    /// read-only without recording `key` (or any side row) as served (`None`: this view does not
    /// evaluate multi-holder admission).
    fn row_admitted_for_all_holders(&self, _key: &RowKey) -> Option<bool> {
        None
    }
    /// [`View::row_admitted_for_all_holders`] once tombstone-aware `staged` changes are laid over
    /// this view (`None`: this view does not evaluate against a staged overlay).
    fn row_admitted_for_all_holders_over(
        &self,
        _staged: &dyn StagedView,
        _key: &RowKey,
    ) -> Option<bool> {
        None
    }
    /// Non-recording probe of a single row from an allowlisted memory search-index table
    /// ([`is_search_index_table`]). Fails closed (`None`) on every non-index table.
    fn probe_search_index_get(&self, key: &RowKey) -> Option<Row> {
        is_search_index_table(&key.table)
            .then(|| self.get(key))
            .flatten()
    }
    /// [`View::probe_search_index_get`] with tombstone-aware `staged` changes laid over this view.
    /// Returns `Some(None)` immediately on any non-index table; `None` on an index table means
    /// this view has no narrowed probe below (e.g., plain `Snapshot`) so the overlay should
    /// merge `staged` directly over [`View::probe_search_index_get`].
    fn probe_search_index_get_over(
        &self,
        _staged: &dyn StagedView,
        key: &RowKey,
    ) -> Option<Option<Row>> {
        if !is_search_index_table(&key.table) {
            return Some(None);
        }
        None
    }
    /// Non-recording prefix scan of an allowlisted memory search-index table
    /// ([`is_search_index_table`]). Fails closed (empty) on every non-index table.
    fn probe_search_index_scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        if !is_search_index_table(table) {
            return Vec::new();
        }
        self.scan(table, prefix)
    }
    /// [`View::probe_search_index_scan`] with tombstone-aware `staged` changes laid over this view.
    fn probe_search_index_scan_over(
        &self,
        _staged: &dyn StagedView,
        table: &Name,
        _prefix: &[u8],
    ) -> Option<Vec<(Vec<u8>, Row)>> {
        if !is_search_index_table(table) {
            return Some(Vec::new());
        }
        None
    }
    /// Non-recording deadline-aware prefix scan of an allowlisted memory search-index table
    /// ([`is_search_index_table`]). Fails closed (returns `true`, emitting zero rows) on every
    /// non-index table.
    fn probe_search_index_scan_in_time(
        &self,
        table: &Name,
        prefix: &[u8],
        each: &mut dyn FnMut(Row),
    ) -> bool {
        if !is_search_index_table(table) {
            return true;
        }
        self.scan_in_time(table, prefix, each)
    }
    /// [`View::probe_search_index_scan_in_time`] with tombstone-aware `staged` changes laid over
    /// this view.
    fn probe_search_index_scan_in_time_over(
        &self,
        _staged: &dyn StagedView,
        table: &Name,
        _prefix: &[u8],
        _each: &mut dyn FnMut(Row),
    ) -> Option<bool> {
        if !is_search_index_table(table) {
            return Some(true);
        }
        None
    }
    /// Non-recording range scan of an allowlisted memory search-index table
    /// ([`is_search_index_table`]). Fails closed (empty) on every non-index table.
    fn probe_search_index_scan_range(
        &self,
        table: &Name,
        from: &[u8],
        to: Option<&[u8]>,
        limit: usize,
    ) -> Vec<(Vec<u8>, Row)> {
        if !is_search_index_table(table) || limit == 0 {
            return Vec::new();
        }
        self.scan_range(table, from, to, limit)
    }
    /// [`View::probe_search_index_scan_range`] with tombstone-aware `staged` changes laid over
    /// this view.
    fn probe_search_index_scan_range_over(
        &self,
        _staged: &dyn StagedView,
        table: &Name,
        _from: &[u8],
        _to: Option<&[u8]>,
        _limit: usize,
    ) -> Option<Vec<(Vec<u8>, Row)>> {
        if !is_search_index_table(table) {
            return Some(Vec::new());
        }
        None
    }
    /// A sum over this view's rows that was computed before and handed to [`View::keep`] under the same `what`
    /// (the name of the sum and what was asked of it), where the view keeps such sums and can tell that it would
    /// give the same rows now. `None`: sum the rows, then hand the sum to [`View::keep`]; every read between the
    /// two calls is taken as a read for the sum. A view that keeps nothing answers `None` and drops what it is handed.
    fn kept(&self, _what: &[u8]) -> Option<Vec<u8>> {
        None
    }
    /// Takes the sum computed since [`View::kept`] answered `None` for `what`.
    fn keep(&self, _what: &[u8], _sum: &[u8]) {}
    /// A read-only count with all its reads recorded, including unheld rows and their sources.
    /// Unlike a corpus sum, this can only be reused together with the full record of what
    /// was served. `what` names the count and all its inputs other than the view's rows.
    fn counted(
        &self,
        _what: &[u8],
        count: &mut dyn FnMut() -> Result<Vec<u8>, core_base::register::Refusal>,
    ) -> Result<Vec<u8>, core_base::register::Refusal> {
        count()
    }
    /// A value computed from the rows of `tables` ALONE, kept beside the store under `what` ([`View::keep_from`]),
    /// where the view keeps such values and none of those tables changed since (row
    /// m3-hook-reads-flat-with-the-companies: the rosters of every room, folded for one reader, read once a change of
    /// the rooms and not once a row given). `None`: read the tables, then hand the value to [`View::keep_from`]. A view
    /// that adds or hides rows of its own (an overlay, a narrowed view) keeps nothing and answers `None`.
    fn kept_from(&self, _what: &[u8], _tables: &[Name]) -> Option<Vec<u8>> {
        None
    }
    /// Takes a value computed from the rows of `tables` alone, for [`View::kept_from`].
    fn keep_from(&self, _what: &[u8], _tables: &[Name], _value: &[u8]) {}
    /// The rows of `index.table` that `index` files under `key`, in key order, each read by its own key, where this
    /// view keeps that index for every row it gives (row m3-go-open-asks-read-by-person). `None`: it keeps none, and
    /// the caller reads the table. A view that adds rows of its own (an overlay) keeps none; a view that narrows
    /// another narrows what it gives here as it narrows a scan.
    fn indexed(&self, _index: &RowIndex, _key: &[u8]) -> Option<Vec<(Vec<u8>, Row)>> {
        None
    }
    /// At most `limit` (filed key, visible row) pairs from the named index, ordered by filed
    /// key, reversed for `newest`. Includes `lo`, excludes `hi` (`None`: no upper bound).
    /// Only the store needs the key function. A view without this index returns `None`.
    fn indexed_range(
        &self,
        _index: &Name,
        _lo: &[u8],
        _hi: Option<&[u8]>,
        _limit: usize,
        _newest: bool,
    ) -> Option<Vec<(Vec<u8>, Row)>> {
        None
    }
    /// The entries of `index` from the entry `from` (a filed key and a row key; included) to the filed key `to` (left
    /// out; `None`: to the index's end), in the order of filed key then row key, each with the row it files where this
    /// view gives that row, at most `limit` rows given: `(filed key, row key, row)` (job
    /// oneiron-engine-perf-build-opus-20261229). The next page starts at `(filed key, row key ++ [0])` of the last
    /// entry given, so a page that ends inside a run of one filed key passes over none of the rest. `None`: this view
    /// keeps no such index, and the caller reads the table. A view that narrows another narrows what it gives here as
    /// it narrows a scan.
    #[allow(clippy::type_complexity)]
    fn indexed_entries(
        &self,
        _index: &RowIndex,
        _from: (&[u8], &[u8]),
        _to: Option<&[u8]>,
        _limit: usize,
    ) -> Option<Vec<(Vec<u8>, Vec<u8>, Row)>> {
        None
    }
    /// The rows of `table` with a key from `from` (included) up to `to` (left out; `None`: to
    /// the end of the table), at most `limit` of them, in key order (schedule-8: "what is due"
    /// is a range of an index keyed by time, not a prefix).
    ///
    /// The body given here reads [`View::scan`] over the longest prefix the two ends share and
    /// cuts in memory, so every view has it; a view over a real range read replaces it
    /// (`core_store::Snapshot` does).
    fn scan_range(&self, table: &Name, from: &[u8], to: Option<&[u8]>, limit: usize) -> Vec<(Vec<u8>, Row)> {
        // Every key k with from <= k < to begins with the prefix that `from` and `to` share.
        let shared = match to {
            Some(to) => from.iter().zip(to).take_while(|(a, b)| a == b).count(),
            None => 0,
        };
        self.scan(table, &from[..shared])
            .into_iter()
            .filter(|(k, _)| k.as_slice() >= from && to.is_none_or(|to| k.as_slice() < to))
            .take(limit)
            .collect()
    }
}

/// One moment of the vault with every row it holds, of every kind and every table, and the kinds this machine
/// knows. For trusted readers below the Gate (Replica's exchange, the image, the archive, the legal copy): the
/// fixed [`View`] reads a row by key or a table by prefix and cannot name the tables it holds. The Store's raw
/// snapshot implements it; a pack's body never receives one.
pub trait WholeView: View {
    /// Every row of this moment, whatever its kind, in key order, bytes untouched. The rows are
    /// owned: a view over files reads them a stretch at a time and holds that stretch alone, so a
    /// reader that passes over them keeps what it needs of each row and never the whole vault.
    fn raw_rows<'a>(&'a self) -> Box<dyn Iterator<Item = (RowKey, Row)> + 'a>;
    /// Every row but those that follow from the lists of the word index (a list, its word document, its postings: about
    /// 170 a long turn), which stay on one machine and are made again on each: what a reader that looks for rows that
    /// travel asks instead of [`WholeView::raw_rows`].
    fn rows_kept<'a>(&'a self) -> Box<dyn Iterator<Item = (RowKey, Row)> + 'a> {
        self.raw_rows()
    }
    /// The declaration of a kind, as handed to the Store. Its travel class is data the Store only keeps.
    fn kind(&self, kind: &Name) -> Option<&KindDecl>;
    /// The number of the commit that last put the row at `key`; `None` when no row is there, or when this view
    /// keeps no commit numbers. For trusted readers only (Run's wait compares a change with the wait's own
    /// commit): a narrowed [`View`] has no such method, because the Store's own commit numbers tell of commits a
    /// reader may not see (NI-12).
    fn written_at(&self, key: &RowKey) -> Option<u64> {
        let _ = key;
        None
    }
    /// Every row of this moment as owned values.
    fn every_row(&self) -> Vec<(RowKey, Row)> {
        self.raw_rows().collect()
    }
}

/// A marker of work owed, as stored. It leaves only when the work it names is done, and only
/// by the worker that took exactly this marker (ST-3): the token changes whenever it is rewritten.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marker {
    pub work: Name,
    pub key: Vec<u8>,
    pub token: Id,
}

/// The key of large bytes kept beside the rows: the plain BLAKE3 hash of the bytes
/// (`core_base::fingerprint::file_hash`), so that two rows with the same bytes share one copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct BlobHash(#[serde(with = "crate::form::bytes32")] pub [u8; 32]);

impl BlobHash {
    pub fn of(bytes: &[u8]) -> BlobHash {
        BlobHash(core_base::fingerprint::file_hash(bytes))
    }
    /// Hex text of the hash (64 characters): the name of its file beside the rows.
    pub fn to_hex(&self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// What an upload of large bytes gives at its end: the key they are kept under, their length, and their SHA-256 for
/// whoever knows the file by that.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlobUploadFinished {
    pub hash: BlobHash,
    pub bytes: u64,
    pub sha256: [u8; 32],
}

/// One step of a change, as the Gate hands it down: stamped and judged.
///
/// The first four are the fixed surface. The others were added by the builder of this crate:
/// a cursor of the feed and the count of a blob's uses change only inside a commit, so they are
/// steps of a change like any row.
// TRIAL[store-11]: four variants added to the fixed enum; a `match` on Op outside this crate needs them or a `_` arm.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Op {
    Put { key: RowKey, row: Row },
    Delete { key: RowKey },
    /// Write (or rewrite) the marker for this work and key.
    Owe { work: Name, key: Vec<u8> },
    /// Clear a marker, if it is still the one that was taken.
    Clear { work: Name, key: Vec<u8>, token: Id },
    /// Move a reader's cursor forward to the commit `through`, whose entries it has taken
    /// (ST-8: never back, never past the last commit). `at` is when, by the recording clock.
    Acknowledge { reader: Vec<u8>, through: u64, at: Moment },
    /// Put a reader's cursor at the moment of a fresh state it took (`through` is that
    /// snapshot's [`View::seq`]): for a reader told [`words::FEED_GAP`], or a new reader (ST-8).
    Resync { reader: Vec<u8>, through: u64, at: Moment },
    /// One more row uses the blob with this hash; it must have been staged
    /// (`core_store::WriteHandle::stage_blob`).
    // TRIAL[store-10]: a use that names no row; a body's batch now names the row (`Batch::uses`) and brief 22 retires this step for a pack's bytes.
    UseBlob { hash: BlobHash },
    /// One row fewer uses it. When no row uses it, its file goes after the commit. It takes
    /// away only a use written without a row's key.
    DropBlob { hash: BlobHash },
    /// The row at `key` uses the blob with this hash (fourth pass; store-10, replica-28): a use
    /// that names its row, so the row's delete drops it and an erase finds the row's files. The
    /// row must stand when the step runs (earlier steps of the change count); a row uses a blob
    /// once, so a second use of the same row and blob changes nothing. The blob must have been
    /// staged, as for [`Op::UseBlob`].
    // TRIAL[store-22]: a use that names its row is a new op beside UseBlob, which the Gate (not a body's Batch) writes; DropBlob no longer takes away a row's use.
    UseBlobFor { key: RowKey, hash: BlobHash },
    /// The row at `key` no longer uses the blob (its body changed); refused when it does not.
    DropBlobFor { key: RowKey, hash: BlobHash },
}

/// A change the Gate has judged and stamped. The Store applies it whole or not at all (ST-2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Change {
    pub expects: Vec<Expectation>,
    pub ops: Vec<Op>,
}

impl Change {
    /// Stamps a body's batch. Called by the Gate; the stamp is the Gate's. The uses of large bytes come after
    /// the rows, so that a row the batch puts stands when its use is written.
    pub fn from_batch(batch: Batch, stamp: &Stamp) -> Change {
        let rows = batch.wants.into_iter().map(|w| match w {
            Want::Put(d) => {
                let (key, row) = d.stamped(stamp);
                Op::Put { key, row }
            }
            Want::Delete(key) => Op::Delete { key },
            Want::Owe { work, key } => Op::Owe { work, key },
        });
        let uses = batch.uses.into_iter().map(|u| Op::UseBlobFor { key: u.key, hash: u.hash });
        Change { expects: batch.expects, ops: rows.chain(uses).collect() }
    }
}

/// The answer to a change that landed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Committed {
    /// The number of this commit on this machine. It only goes up.
    pub seq: u64,
}

/// One entry of the feed of what changed, in commit order on this machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedEntry {
    pub seq: u64,
    pub key: RowKey,
    /// The kind of the row that was put; for a delete, the kind of the row that was there. A
    /// put that changes the kind at a key is two entries of one commit: a delete under the old
    /// kind, then the put under the new one (store-20).
    pub kind: Name,
    pub deleted: bool,
}

// ---------------------------------------------------------------------------------------------
// The Store's own rows
// ---------------------------------------------------------------------------------------------

/// The table of this copy's own facts.
pub const TABLE_COPY: Name = Name::new("store.copy");
/// The storage id of this copy, written in the first commit (step 2, 4.5). It is not the vault's id.
pub const KIND_STORAGE_ID: Name = Name::new("store.storage_id");
/// The table of the readers' cursors (ST-8). Its rows stay on this machine and are kept beside
/// the vault's rows, never in a [`View`] (see `core_store::Cursor`).
pub const TABLE_FEED_CURSOR: Name = Name::new("store.feed_cursor");
/// The table of when each thing was last used on this machine (objective 52): one row a thing, keyed by a
/// fingerprint of its table and key ([`PURPOSE_LAST_USE`]), holding a moment. A key and a time, no content. The core
/// writes it in batches (`core_gate::tier_of`).
pub const TABLE_LAST_USE: Name = Name::new("store.last_use");
pub const KIND_LAST_USE: Name = Name::new("store.last_use");

const STORAGE_ID_KEY: &[u8] = b"storage_id";

/// The kinds the Store itself keeps rows of.
pub fn kinds() -> Vec<KindDecl> {
    let mut storage_id = KindDecl::new(KIND_STORAGE_ID, TABLE_COPY, Shape::Table)
        .stays_on_one_machine("the storage id names this copy of the vault, not the vault");
    storage_id.over_live = OverLive::NotImaged;
    let mut last_use = KindDecl::new(KIND_LAST_USE, TABLE_LAST_USE, Shape::Table)
        .stays_on_one_machine("each machine tiers its own copies by the uses of its own acts");
    last_use.over_live = OverLive::Live;
    vec![storage_id, last_use]
}

/// The row of the first commit that names this copy (step 2, 4.5: "Store: a storage id of this
/// copy"). The id is made by the Gate from randomness Secret hands it.
pub fn storage_id_draft(storage_id: Id, place: Place) -> Draft {
    Draft::of(RowKey::new(TABLE_COPY, STORAGE_ID_KEY), KIND_STORAGE_ID, place, &storage_id)
}

/// The storage id of this copy, once the first commit is in.
pub fn read_storage_id(view: &dyn View) -> Option<Id> {
    view.get(&RowKey::new(TABLE_COPY, STORAGE_ID_KEY))?.read()
}

#[cfg(test)]
#[derive(Serialize, Deserialize, Debug, PartialEq)]
struct NoteBody {
    title: String,
    words: u32,
}

// Version 1 row frozen on 1 Dec 2026, before the readers field.
#[cfg(test)]
pub(crate) const GOLDEN_ROW_V1: &str = "0184a4626f6479c4130182a57469746c65a3746561a5776f72647303a46b696e64aa6e6f7465732e6e6f7465a5706c61636584a56661636574a557686f6c65a5776f726c64c42101d0778e103ec7e3fe9229ad54a3a1626a05e1ac70af308b40cb28ec5fd7b5365fa770726f6a65637481a34f6e65c42101d9658b211d596c85d55b1cead3bc2c5ea75f842b330882231150fe177e368417ac72656c6174696f6e73686970a557686f6c65a57374616d7084a377686fc42101ef56d386ccd91e3cb265363bc61034db05a93adc1a4e73979f3c64d30a11307ea47768656ecf0000019ad7358400a56261736973c42101c44f134556f92c83007fa0a6d8bf207794e3099962144b929be81d4fb37924a4a76d616368696e65c42101e4568bf82ed31ea4aa4e646619fddbd5e43df0651c5e6f9931f837d26af2b0f6";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scope::Axis;
    use core_base::hex;

    const P: Purpose = Purpose::new("test.rows.store");
    fn id(s: &str) -> Id {
        Id::of(P, &[s.as_bytes()])
    }

    fn golden_row() -> Row {
        let place = Place { project: Axis::One(id("project")), ..Place::whole_world(id("world")) };
        let stamp = Stamp { who: id("ann"), when: Moment(1_764_547_200_000), basis: id("act"), machine: id("machine") };
        let draft = Draft::in_form(RowKey::by_id(Name::new("notes.note"), id("note")), Name::new("notes.note"), place, &NoteBody { title: "tea".into(), words: 3 }).unwrap();
        Row::new(draft.kind, draft.place, stamp, draft.body)
    }

    /// The version of the golden row: the pin of exactly those bytes.
    const GOLDEN_ROW_VERSION: &str = "01b9104404a8f0ab27cc5502d06da8312f645906c7a32d1797b34243ec003be23d";

    #[test]
    fn t16_the_golden_row_of_version_1_keeps_its_bytes_and_its_version() {
        let row = golden_row();
        let stored = row.to_stored();
        assert_eq!(hex::encode(&stored), GOLDEN_ROW_V1, "the stored form of a row changed: that is a new version, beside this one");
        let frozen = hex::decode_vec(GOLDEN_ROW_V1).unwrap();
        assert_eq!(Row::from_stored(&frozen), Ok(row.clone()));
        let version_of = |stored: &[u8]| crate::form::pin_of_stored(PURPOSE_ROW_VERSION, stored);
        assert_eq!(version_of(&frozen).to_hex(), GOLDEN_ROW_VERSION);
        assert_eq!(row.read_in_form::<NoteBody>(), Ok(NoteBody { title: "tea".into(), words: 3 }));
        let mut later = row.clone();
        later.stamp.when = Moment(1_764_547_200_001);
        assert_ne!(version_of(&later.to_stored()), version_of(&frozen));
    }

    #[test]
    fn t16_only_the_one_way_of_writing_a_value_is_read() {
        use crate::form::{FORM_V1, FormError, decode, field};
        let stored = golden_row().body;
        assert_eq!(stored[0], FORM_V1);
        assert_eq!(decode::<NoteBody>(&stored), Ok(NoteBody { title: "tea".into(), words: 3 }));
        assert_eq!(field::<String>(&stored, "title"), Ok("tea".to_string()));
        assert_eq!(field::<u32>(&stored, "words"), Ok(3));
        for key in ["title", "absent"] {
            assert!(matches!(field::<u32>(&stored, key), Err(FormError::Unreadable(_))));
        }
        let trailing = [&stored[..], &[0xc0]].concat();
        for (bad, why) in [
            (&[][..], FormError::Empty),
            (&[2, 0x80], FormError::OtherVersion(2)),
            (&trailing, FormError::NotCanonical),
        ] {
            assert_eq!(decode::<NoteBody>(bad), Err(why.clone()));
            assert_eq!(field::<u32>(bad, "words"), Err(why));
        }
        let duplicate = b"\x01\x82\xa5words\x01\xa5words\x02";
        assert!(matches!(field::<u32>(duplicate, "words"), Err(FormError::Unreadable(_))));
        let reversed = b"\x01\x82\xa5words\x03\xa5title\xa3tea";
        assert_eq!(decode::<NoteBody>(reversed), Err(FormError::NotCanonical));
        assert!(matches!(decode::<NoteBody>(&[FORM_V1, 0x01]), Err(FormError::Unreadable(_))));
    }

    #[test]
    fn t16_a_body_that_gains_a_defaulted_field_still_reads_the_golden_row() {
        #[derive(Serialize, Deserialize, Debug, PartialEq)]
        struct NoteBodyLater {
            title: String,
            words: u32,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            language: Option<String>,
        }
        let frozen = hex::decode_vec(GOLDEN_ROW_V1).unwrap();
        let row = Row::from_stored(&frozen).unwrap();
        let body: NoteBodyLater = row.read_in_form().expect("the later type reads the old body");
        assert_eq!(body, NoteBodyLater { title: "tea".into(), words: 3, language: None });
        let again = Row { body: crate::form::encode(&body).unwrap(), ..row };
        assert_eq!(again.to_stored(), frozen, "written again by the later type, the row keeps its bytes and so its version");
        let broken = Row { body: vec![crate::form::FORM_V1, 0x01], ..again };
        assert!(matches!(broken.read_in_form::<NoteBodyLater>(), Err(crate::form::FormError::Unreadable(_))));
    }

    #[test]
    fn large_bytes_are_bound_to_a_row_by_the_batch_and_the_use_follows_the_row() {
        let key = RowKey::by_id(Name::new("mail.attachment"), id("attachment"));
        let hash = BlobHash::of(b"a scanned page");
        let place = Place::whole_world(id("world"));
        let batch = Batch::new().put(Draft::of(key.clone(), Name::new("mail.attachment"), place, &"page.pdf".to_string())).use_blob(key.clone(), hash);
        assert!(!Batch::new().use_blob(key.clone(), hash).is_empty(), "a use alone is a change");
        let joined = Batch::new().and(batch.clone());
        assert_eq!(joined.uses, vec![BlobUse { key: key.clone(), hash }]);
        let stamp = Stamp { who: id("ann"), when: Moment(1), basis: id("act"), machine: id("machine") };
        let change = Change::from_batch(batch, &stamp);
        assert!(matches!(&change.ops[0], Op::Put { key: k, .. } if *k == key));
        assert_eq!(change.ops[1], Op::UseBlobFor { key, hash }, "the row stands before its use is written, and the use names the row");
    }
}

#[cfg(test)]
mod row_forms {
    use super::*;
    use crate::scope::Axis;
    use proptest::prelude::*;

    fn id(seed: u64) -> Id {
        Id::of(Purpose::new("test.rows.store"), &[&seed.to_be_bytes()])
    }

    fn axis() -> impl Strategy<Value = Axis> {
        prop::option::of(0..4u64).prop_map(|n| n.map_or(Axis::Whole, |n| Axis::One(id(n))))
    }

    fn place() -> impl Strategy<Value = Place> {
        (0..3u64, axis(), axis(), axis()).prop_map(|(world, facet, relationship, project)| {
            Place { world: id(world), facet, relationship, project }
        })
    }

    #[derive(Serialize, Deserialize)]
    struct Positional(#[serde(with = "row_positional")] Row, u64);

    proptest! {
        #[test]
        fn stored_and_positional_rows_preserve_scope_stamp_and_readers(
            place in place(), when in any::<u64>(), tail in any::<u64>(),
            body in prop::collection::vec(any::<u8>(), 0..64), band in prop::option::of(0u8..4),
        ) {
            let stamp = Stamp { who: id(1), when: Moment(when), basis: id(2), machine: id(3) };
            let row = Row::new(Name::new("notes.note"), place, stamp, body)
                .with_readers(band.map(Readers::level));
            let stored = row.to_stored();
            let back = Row::from_stored(&stored).unwrap();
            prop_assert_eq!(&back, &row);
            prop_assert_eq!(back.version(), row.version());
            prop_assert_eq!(back.to_stored(), stored);

            // A field follows the positional row even when the row has no readers.
            let wire = postcard::to_allocvec(&Positional(back, tail)).unwrap();
            let (Positional(decoded, next), rest) = postcard::take_from_bytes(&wire).unwrap();
            prop_assert!(rest.is_empty());
            prop_assert_eq!(next, tail);
            prop_assert_eq!(decoded, row);
        }

        #[test]
        fn a_stamped_draft_keeps_its_subject_and_named_fields(
            seed in any::<u64>(), place in place(), title in "[a-z é本]{0,16}", words in any::<u32>(),
            suffix in prop::collection::vec(any::<u8>(), 0..12),
        ) {
            let kind = Name::new("notes.note");
            let subject = id(seed);
            let mut key = RowKey::by_id(kind.clone(), subject);
            key.key.push(KEY_PART);
            key.key.extend(suffix);
            let body = NoteBody { title, words };
            let draft = Draft::in_form(key.clone(), kind, place, &body).unwrap();
            let stamp = Stamp { who: id(1), when: Moment(seed), basis: id(2), machine: id(3) };
            let (out_key, row) = draft.stamped(&stamp);
            prop_assert!(key_in_parts(&out_key.key));
            prop_assert_eq!(subject_of_key(&out_key.key), Some(subject));
            prop_assert_eq!(out_key, key);
            prop_assert_eq!(row.place, place);
            prop_assert_eq!(row.stamp, stamp);
            prop_assert_eq!(row.field_in_form::<u32>("words"), Ok(words));
            prop_assert_eq!(row.field_in_form::<String>("title"), Ok(body.title.clone()));
            prop_assert_eq!(row.read_in_form::<NoteBody>(), Ok(body));
        }

        #[test]
        fn scope_intersection_is_preserved_by_the_stored_form(a in place(), b in place()) {
            let stored = crate::form::encode(&(a, b)).unwrap();
            let (x, y): (Place, Place) = crate::form::decode(&stored).unwrap();
            prop_assert_eq!(x.relation(&y), a.relation(&b));
            prop_assert_eq!(x.stricter(&y), b.stricter(&a));
            if let Some(s) = x.stricter(&y) {
                prop_assert!(s.is_inside(&a) && s.is_inside(&b));
            }
            if a.is_inside(&b) {
                prop_assert_eq!(x.stricter(&y), Some(a));
            }
        }
    }
}
