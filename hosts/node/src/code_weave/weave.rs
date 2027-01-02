//! The file documents of one repository.
//!
//! A file a writer edits is ONE text document for as long as it lives. Its path and its mode are not its identity: they
//! are kept by attributed operations of their own ([`MetaOp`]), so a rename moves the name and leaves the document, its
//! operations and every cursor on it where they were. A file nobody edited, and a file that is no plain text (bytes
//! that are not UTF-8, a NUL, a byte order mark, a symbolic link), stays exact bytes by their hash.
//!
//! Every operation, of text, of a path or of bytes, has one provenance row written in the same batch: who, with which
//! model at which effort, why, in which session, and the operations it was made on.
//!
//! A commit is a FRONTIER: for each path the document and the version it was at, or the hash of its bytes. Nothing is
//! ever taken out: a revert opens a fork of each changed document at the older tested version, writes the operations
//! that make the head read as it did, and moves the head to a new frontier.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io;

use core_base::fingerprint::{Id, Purpose, file_hash};
use core_base::register::{Name, Refusal};
use core_memory::text_ops::{self, op_of_key};
use core_memory::{NewEntity, edit_text, entity_id, fork_document, put_entity_with_document};
use core_rows::document::{DocumentId, DocumentRead, OpId, TextChange, TextCursor, Version};
use core_rows::layout::DocumentCut;
use core_rows::memory::{EntityId, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_rows::scope::{Moment, Place, level};
use core_rows::store::{
    Batch, BlobHash, Change, DocumentForm, Draft, Expected, KindDecl, Row, RowKey, Shape, Stamp,
    View, Want,
};
use core_rows::text_diff::{ChangedRun, changed_runs, changed_words};
use core_store::{Store, WriteHandle};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::git_object::{GitOid, MODE_EXEC, MODE_FILE, MODE_LINK};
use super::read_stack::snapshot::ForkHash;

/// A file of a repository as a document: the kind the code pack declares.
pub const KIND_FILE: Name = Name::new("code.file");
const TABLE_OP: Name = Name::new("code.weave_op");
const TABLE_META: Name = Name::new("code.weave_meta");
const TABLE_BYTES: Name = Name::new("code.weave_bytes");
const TABLE_BLOB: Name = Name::new("code.weave_blob");
const TABLE_FRONTIER: Name = Name::new("code.weave_frontier");
const TABLE_FORK: Name = Name::new("code.weave_fork");
const TABLE_TESTED: Name = Name::new("code.weave_tested");
const TABLE_HEAD: Name = Name::new("code.weave_head");
const TABLE_HEAD_MOVE: Name = Name::new("code.weave_head_move");
pub(super) const TABLE_GIT_COMMIT: Name = Name::new("code.weave_git_commit");
pub(super) const TABLE_GIT_BLOB: Name = Name::new("code.weave_git_blob");

const PURPOSE: Purpose = Purpose::new("code.weave");

/// The longest path a tree names.
const PATH_MAX_BYTES: usize = 4_096;

core_base::typed_id!(
    /// A commit of the vault: a tree of files, each at a version, with its parents and its provenance.
    pub FrontierId, "code.weave.frontier"
);

/// Why the weave refused.
#[derive(Debug)]
pub enum WeaveError {
    /// Memory or the Store refused.
    Refused(Refusal),
    /// Git or the disk refused.
    Io(io::Error),
    /// A row of the weave does not read as its form.
    Unreadable(&'static str),
    /// The provenance leaves out what its writer's class must say.
    Provenance(&'static str),
    /// A path no tree may name.
    BadPath(String),
    NoSuchPath(String),
    PathTaken(String),
    NoSuchFrontier(FrontierId),
    /// No frontier holds the tree of this name.
    NoSuchFork(ForkHash),
    /// A revert or a tested export names a frontier that no test receipt stands for.
    NotTested(FrontierId),
    /// A push whose old commit is not the one the head stands at.
    Stale {
        expected: Option<GitOid>,
        found: Option<GitOid>,
    },
    /// A push that rewrites history: what gave way is taken back by a revert, never by a rewrite.
    NotFastForward,
    /// A pushed entry this tree does not hold (a submodule, an odd mode, a path that is not UTF-8).
    Unsupported {
        path: String,
        why: &'static str,
    },
    /// A commit whose parent the vault never saw.
    UnknownParent(GitOid),
    /// The tree built is not the tree a kept commit names.
    TreeDiffers {
        frontier: FrontierId,
    },
    /// The weave was opened for reading alone ([`CodeWeave::open_read_only`]).
    ReadOnly,
}

impl fmt::Display for WeaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WeaveError::Refused(refusal) => write!(f, "{}: {}", refusal.word, refusal.why),
            WeaveError::Io(error) => error.fmt(f),
            WeaveError::Unreadable(what) => write!(f, "{what} does not read as its form"),
            WeaveError::Provenance(why) => f.write_str(why),
            WeaveError::BadPath(path) => write!(f, "no tree names the path {path:?}"),
            WeaveError::NoSuchPath(path) => write!(f, "no file stands at {path:?}"),
            WeaveError::PathTaken(path) => write!(f, "a file stands at {path:?} already"),
            WeaveError::NoSuchFrontier(id) => write!(f, "no frontier {id}"),
            WeaveError::NoSuchFork(fork) => write!(f, "no frontier holds the tree {fork:?}"),
            WeaveError::NotTested(id) => write!(f, "no test receipt stands for the frontier {id}"),
            WeaveError::Stale { expected, found } => write!(
                f,
                "the push starts at {expected:?} and the head stands at {found:?}"
            ),
            WeaveError::NotFastForward => f.write_str("the push rewrites history"),
            WeaveError::Unsupported { path, why } => write!(f, "{path:?}: {why}"),
            WeaveError::UnknownParent(oid) => write!(f, "the vault never saw the parent {oid}"),
            WeaveError::TreeDiffers { frontier } => write!(
                f,
                "the tree of {frontier} is not the tree its kept commit names"
            ),
            WeaveError::ReadOnly => f.write_str("this repository is opened for reading alone"),
        }
    }
}

impl std::error::Error for WeaveError {}

impl From<Refusal> for WeaveError {
    fn from(refusal: Refusal) -> WeaveError {
        WeaveError::Refused(refusal)
    }
}

impl From<io::Error> for WeaveError {
    fn from(error: io::Error) -> WeaveError {
        WeaveError::Io(error)
    }
}

pub type Woven<T> = Result<T, WeaveError>;

/// Who made an operation, with what, and why. The moment and the cause stand beside it in the operation's row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provenance {
    /// The proved writer, by the name the vault knows them under.
    pub actor: String,
    pub class: ActorClass,
    /// The model that wrote. A person writes without one.
    pub model: Option<String>,
    /// The effort the model ran at.
    pub effort: Option<String>,
    /// Why, in a line.
    pub intent: String,
    pub session_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActorClass {
    Human,
    Agent,
    /// A writer outside the vault's people: a stock Git peer that is no member.
    Outside,
}

impl Provenance {
    /// An agent says its model, its effort and its session; everyone says who they are and why.
    pub(super) fn check(&self) -> Woven<()> {
        let said = |text: &str| !text.trim().is_empty();
        if !said(&self.actor) || !said(&self.intent) {
            return Err(WeaveError::Provenance(
                "an operation names its actor and its intent",
            ));
        }
        let agent = [
            self.model.as_deref(),
            self.effort.as_deref(),
            Some(self.session_id.as_str()),
        ];
        if self.class == ActorClass::Agent && !agent.iter().all(|field| field.is_some_and(said)) {
            return Err(WeaveError::Provenance(
                "an agent's operation names its model, its effort and its session",
            ));
        }
        Ok(())
    }

    /// The actor's id in every row: a hash of the name.
    pub fn actor_id(&self) -> Id {
        Id::of(PURPOSE, &[b"actor", self.actor.as_bytes()])
    }

    fn source(&self) -> Source {
        match self.class {
            ActorClass::Human => Source::UserStated,
            ActorClass::Agent => Source::Generated,
            ActorClass::Outside => Source::Imported,
        }
    }
}

/// One act on the repository: its provenance and the moment the host read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Act {
    pub by: Provenance,
    pub at: Moment,
}

impl Act {
    fn writer(&self) -> WriteContext {
        let class = match self.by.class {
            ActorClass::Human => WriterClass::Human,
            ActorClass::Agent => WriterClass::Agent,
            ActorClass::Outside => WriterClass::Outside,
        };
        WriteContext {
            writer: Writer {
                id: self.by.actor_id(),
                class,
            },
            at: self.at,
        }
    }
}

/// The provenance row of one text operation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpProvenance {
    pub file: EntityId,
    pub op: OpId,
    /// The operations it was made on: the causal frontier its writer saw.
    pub cause: Version,
    pub by: Provenance,
    pub at: Moment,
}

/// A rename: the name moves, the document stays.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenameOp {
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MetaChange {
    Opened {
        path: String,
        mode: u32,
    },
    Renamed(RenameOp),
    Mode {
        from: u32,
        to: u32,
    },
    /// The path leaves the tree. The document and its history stay.
    Deleted,
    /// A revert puts a deleted file back at `path`.
    Restored {
        path: String,
        mode: u32,
    },
}

/// One operation on a document's `meta` map.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MetaOp {
    pub id: Id,
    pub file: EntityId,
    pub change: MetaChange,
    /// The operations of this map it was made on.
    pub cause: Vec<Id>,
    pub by: Provenance,
    pub at: Moment,
}

/// What a document's `meta` map folds to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileMeta {
    pub path: String,
    pub mode: u32,
    pub deleted: bool,
    heads: Vec<Id>,
}

/// One change of a file kept as bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BytesChange {
    Put { hash: [u8; 32], len: u64, mode: u32 },
    Removed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BytesOp {
    /// Its place in the one order of this repository's byte operations.
    pub number: u64,
    pub path: String,
    pub change: BytesChange,
    /// Where the same bytes stood before, for a rename.
    pub renamed_from: Option<String>,
    /// The byte operation this path stood at.
    pub cause: Option<u64>,
    pub by: Provenance,
    pub at: Moment,
}

/// What one path holds in the tree as it stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Live {
    Document {
        file: EntityId,
        mode: u32,
    },
    Bytes {
        hash: [u8; 32],
        len: u64,
        mode: u32,
        number: u64,
    },
}

/// What one path holds in a frontier. `hash` is the plain BLAKE3 of the bytes the path reads as.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Entry {
    Document {
        file: EntityId,
        version: Version,
        mode: u32,
        hash: [u8; 32],
        len: u64,
    },
    Bytes {
        mode: u32,
        hash: [u8; 32],
        len: u64,
    },
}

impl Entry {
    pub fn mode(&self) -> u32 {
        match self {
            Entry::Document { mode, .. } | Entry::Bytes { mode, .. } => *mode,
        }
    }
    pub fn hash(&self) -> [u8; 32] {
        match self {
            Entry::Document { hash, .. } | Entry::Bytes { hash, .. } => *hash,
        }
    }
    pub fn file(&self) -> Option<EntityId> {
        match self {
            Entry::Document { file, .. } => Some(*file),
            Entry::Bytes { .. } => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FrontierKind {
    Commit,
    Revert {
        to: FrontierId,
    },
    /// Made from a commit a Git peer pushed.
    Pushed,
}

/// A commit of the vault.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frontier {
    pub id: FrontierId,
    pub kind: FrontierKind,
    pub parents: Vec<FrontierId>,
    pub entries: BTreeMap<String, Entry>,
    pub message: String,
    pub by: Provenance,
    pub at: Moment,
}

/// The receipt of a move of the head: where from, where to, and the forks a revert opened.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeadMove {
    pub number: u64,
    pub from: Option<FrontierId>,
    pub to: FrontierId,
    pub reverted_to: Option<FrontierId>,
    /// Each document the revert changed, as the fork it opened at the older tested version.
    pub forks: Vec<DocumentId>,
    pub by: Provenance,
    pub at: Moment,
}

/// A stretch of a document one operation wrote, and who wrote it: blame by operation, not by commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlameRun {
    /// Characters `from..to` of the text read.
    pub from: usize,
    pub to: usize,
    pub op: OpProvenance,
}

/// The repository's documents, in the Store that keeps them.
pub struct CodeWeave {
    store: Store,
    /// `None`: opened for reading alone, and every act is refused before its first row.
    write: Option<WriteHandle>,
    place: Place,
    machine: Id,
    repository: Id,
    file_kind: KindDecl,
    live: BTreeMap<String, Live>,
    /// The next byte operation's number, and the last one of each path.
    next_bytes: u64,
    last_bytes: BTreeMap<String, u64>,
}

/// The file kind: an entity with one text document.
fn file_kind() -> KindDecl {
    KindDecl::new(
        KIND_FILE,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    )
}

/// Whether a file of this mode and these bytes can be a document and come back byte for byte: a plain file of UTF-8
/// text with no NUL and no byte order mark. A document holds characters, so everything else stays bytes.
pub fn text_of(mode: u32, bytes: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(bytes).ok()?;
    (mode != MODE_LINK && !text.starts_with('\u{feff}') && !text.contains('\0')).then_some(text)
}

/// A path a tree may name: no empty part, no `.` or `..`, nothing Git would take for its own folder.
pub fn check_path(path: &str) -> Woven<()> {
    let bad = |part: &str| {
        part.is_empty()
            || part == "."
            || part == ".."
            || part.eq_ignore_ascii_case(".git")
            || part.contains('\0')
    };
    if path.len() > PATH_MAX_BYTES || path.split('/').any(bad) {
        return Err(WeaveError::BadPath(path.to_owned()));
    }
    Ok(())
}

fn check_mode(path: &str, mode: u32) -> Woven<()> {
    if [MODE_FILE, MODE_EXEC, MODE_LINK].contains(&mode) {
        return Ok(());
    }
    Err(WeaveError::Unsupported {
        path: path.to_owned(),
        why: "a tree holds plain files, executables and links",
    })
}

/// The runs of lines in which `new` differs from `base`, in order; more than the one diff of this house takes on is one
/// run from the first changed line to the last.
pub(super) fn line_runs(base: &str, new: &str) -> Vec<ChangedRun> {
    // Each distinct line stands as one character of a private alphabet, so that diff reads lines.
    fn spell<'t>(of: &'t str, alphabet: &mut BTreeMap<&'t str, char>) -> Option<String> {
        let mut letters = String::new();
        for line in of.split_inclusive('\n') {
            let next = alphabet.len() as u32;
            letters.push(match alphabet.get(line) {
                Some(letter) => *letter,
                None => *alphabet
                    .entry(line)
                    .or_insert(char::from_u32(0x1_0000 + next)?),
            });
        }
        Some(letters)
    }
    let mut alphabet = BTreeMap::new();
    let spelt = spell(base, &mut alphabet).zip(spell(new, &mut alphabet));
    if let Some(runs) = spelt.and_then(|(base, new)| changed_runs(&base, &new)) {
        return runs;
    }
    let (old, fresh): (Vec<&str>, Vec<&str>) = (
        base.split_inclusive('\n').collect(),
        new.split_inclusive('\n').collect(),
    );
    let head = old
        .iter()
        .zip(&fresh)
        .take_while(|(old, new)| old == new)
        .count();
    let tail = old[head..]
        .iter()
        .rev()
        .zip(fresh[head..].iter().rev())
        .take_while(|(old, new)| old == new)
        .count();
    vec![ChangedRun {
        base: (head, old.len() - tail),
        text: (head, fresh.len() - tail),
    }]
}

/// The changes that turn `read` into `text`: whole lines are matched first, then the words inside each changed run of
/// lines, so an anchor in a line nobody touched is never moved and one inside a changed line keeps its word.
pub(super) fn changes_to(read: &DocumentRead, text: &str) -> Vec<TextChange> {
    let (base, new) = (Lines::of(&read.text), Lines::of(text));
    let mut changes = Vec::new();
    for run in line_runs(&read.text, text) {
        let (old, fresh) = (base.slice(run.base), new.slice(run.text));
        let start = base.chars[run.base.0];
        let letters: Vec<char> = fresh.chars().collect();
        let words = changed_words(old, fresh)
            .into_iter()
            .filter(|word| word.base.0 != word.base.1 || word.text.0 != word.text.1);
        changes.extend(words.map(|word| TextChange {
            from: read.cursor(start + word.base.0),
            to: read.cursor(start + word.base.1),
            insert: letters[word.text.0..word.text.1].iter().collect(),
        }));
    }
    changes
}

/// Where each line of a text starts, in bytes and in characters, with the end of the text last.
struct Lines<'a> {
    text: &'a str,
    bytes: Vec<usize>,
    chars: Vec<usize>,
}

impl<'a> Lines<'a> {
    fn of(text: &'a str) -> Lines<'a> {
        let (mut bytes, mut chars) = (vec![0], vec![0]);
        for line in text.split_inclusive('\n') {
            bytes.push(bytes[bytes.len() - 1] + line.len());
            chars.push(chars[chars.len() - 1] + line.chars().count());
        }
        Lines { text, bytes, chars }
    }
    fn slice(&self, lines: (usize, usize)) -> &'a str {
        &self.text[self.bytes[lines.0]..self.bytes[lines.1]]
    }
}

fn decoded<T: Serialize + DeserializeOwned>(row: &Row, what: &'static str) -> Woven<T> {
    row.read_in_form().map_err(|_| WeaveError::Unreadable(what))
}

/// The text operations a batch of Memory's puts, in the order they were made.
fn ops_in(batch: &Batch) -> Vec<(OpId, Version)> {
    let puts = batch.wants.iter().filter_map(|want| match want {
        Want::Put(draft) if draft.kind == text_ops::KIND_DOCUMENT_OP => Some(draft),
        _ => None,
    });
    puts.filter_map(|draft| {
        let (_, op) = op_of_key(&draft.key)?;
        let row: text_ops::OpRow = postcard::from_bytes(&draft.body).ok()?;
        Some((op, row.op.cause))
    })
    .collect()
}

impl CodeWeave {
    /// The documents of `repository` in `store`, at `place`. What stands is read from the rows: nothing is kept
    /// between two opens but them.
    pub fn open(
        store: Store,
        write: WriteHandle,
        place: Place,
        machine: Id,
        repository: Id,
    ) -> Woven<CodeWeave> {
        CodeWeave::over(store, Some(write), place, machine, repository)
    }

    /// The same documents for reading alone, beside the host that writes the Store: [`core_store::OpenedAs::Reader`]
    /// gives no write handle, so none can be made here. Every act answers [`WeaveError::ReadOnly`], also one that
    /// would have changed nothing. It reads the moment its Store was opened at.
    pub fn open_read_only(
        store: Store,
        place: Place,
        machine: Id,
        repository: Id,
    ) -> Woven<CodeWeave> {
        CodeWeave::over(store, None, place, machine, repository)
    }

    fn over(
        store: Store,
        write: Option<WriteHandle>,
        place: Place,
        machine: Id,
        repository: Id,
    ) -> Woven<CodeWeave> {
        let mut weave = CodeWeave {
            store,
            write,
            place,
            machine,
            repository,
            file_kind: file_kind(),
            live: BTreeMap::new(),
            next_bytes: 0,
            last_bytes: BTreeMap::new(),
        };
        weave.reload()?;
        Ok(weave)
    }

    /// Lets the Store go, for whoever opens it again. No write handle comes back from a weave that only read.
    pub fn close(self) -> (Store, Option<WriteHandle>) {
        (self.store, self.write)
    }

    /// The handle of a weave that may write; asked before an act's first effect, in the rows or outside them.
    pub(super) fn writing(&mut self) -> Woven<&mut WriteHandle> {
        self.write.as_mut().ok_or(WeaveError::ReadOnly)
    }

    pub fn repository(&self) -> Id {
        self.repository
    }

    fn key(&self, table: Name, parts: &[&[u8]]) -> RowKey {
        let mut key = self.repository.to_stored().to_vec();
        parts.iter().for_each(|part| key.extend_from_slice(part));
        RowKey::new(table, key)
    }

    fn rows(&self, table: &Name, under: &[&[u8]]) -> Vec<Row> {
        let prefix = self.key(table.clone(), under).key;
        self.store
            .snapshot()
            .scan(table, &prefix)
            .into_iter()
            .map(|(_, row)| row)
            .collect()
    }

    fn draft<T: Serialize>(&self, table: Name, parts: &[&[u8]], value: &T) -> Woven<Draft> {
        let key = self.key(table.clone(), parts);
        Draft::in_form(key, table, self.place, value)
            .map_err(|_| WeaveError::Unreadable("a row's value"))
    }

    fn land(&mut self, batch: Batch, act: &Act) -> Woven<()> {
        if batch.is_empty() {
            return Ok(());
        }
        let seq = self.store.snapshot().seq().to_le_bytes();
        let basis = Id::of(
            PURPOSE,
            &[
                b"act",
                &self.repository.to_stored(),
                &act.by.actor_id().to_stored(),
                &seq,
            ],
        );
        let stamp = Stamp {
            who: act.by.actor_id(),
            when: act.at,
            basis,
            machine: self.machine,
        };
        self.writing()?.apply(Change::from_batch(batch, &stamp))?;
        Ok(())
    }

    /// Memory's batch with the provenance row of every operation it puts.
    fn attributed(&self, file: EntityId, mut batch: Batch, act: &Act) -> Woven<Batch> {
        for (op, cause) in ops_in(&batch) {
            let row = OpProvenance {
                file,
                op,
                cause,
                by: act.by.clone(),
                at: act.at,
            };
            batch =
                batch.put(self.draft(TABLE_OP, &[&file.0.to_stored(), &op.0.to_stored()], &row)?);
        }
        Ok(batch)
    }

    /// The tree as it stands, read from the rows.
    fn reload(&mut self) -> Woven<()> {
        let mut files: BTreeMap<EntityId, Vec<MetaOp>> = BTreeMap::new();
        for row in self.rows(&TABLE_META, &[]) {
            let op: MetaOp = decoded(&row, "an operation of a file's path")?;
            files.entry(op.file).or_default().push(op);
        }
        // The bytes stand by their own operations alone: one that was put and removed again says nothing of a document
        // that took its path.
        let mut live = BTreeMap::new();
        for op in self.bytes_ops()? {
            self.next_bytes = op.number + 1;
            self.last_bytes.insert(op.path.clone(), op.number);
            match op.change {
                BytesChange::Put { hash, len, mode } => live.insert(
                    op.path,
                    Live::Bytes {
                        hash,
                        len,
                        mode,
                        number: op.number,
                    },
                ),
                BytesChange::Removed => live.remove(&op.path),
            };
        }
        for (file, ops) in files {
            let meta = fold_meta(ops).ok_or(WeaveError::Unreadable("a file's path"))?;
            if !meta.deleted {
                live.insert(
                    meta.path,
                    Live::Document {
                        file,
                        mode: meta.mode,
                    },
                );
            }
        }
        self.live = live;
        Ok(())
    }

    /// Every byte operation, in order.
    pub fn bytes_ops(&self) -> Woven<Vec<BytesOp>> {
        self.rows(&TABLE_BYTES, &[])
            .iter()
            .map(|row| decoded(row, "an operation of bytes"))
            .collect()
    }

    /// The tree as it stands.
    pub fn live(&self) -> &BTreeMap<String, Live> {
        &self.live
    }

    /// The document at a path, where the path is one.
    pub fn file_at(&self, path: &str) -> Option<EntityId> {
        match self.live.get(path)? {
            Live::Document { file, .. } => Some(*file),
            Live::Bytes { .. } => None,
        }
    }

    /// Every operation of a document's `meta` map, oldest first.
    pub fn meta_ops(&self, file: EntityId) -> Woven<Vec<MetaOp>> {
        let rows = self.rows(&TABLE_META, &[&file.0.to_stored()]);
        let ops = rows
            .iter()
            .map(|row| decoded(row, "an operation of a file's path"))
            .collect::<Woven<Vec<MetaOp>>>()?;
        Ok(in_order(ops))
    }

    /// The `meta` map of a document as it stands, `meta["path"]` among it.
    pub fn meta(&self, file: EntityId) -> Woven<Option<FileMeta>> {
        Ok(fold_meta(self.meta_ops(file)?))
    }

    /// The provenance of every text operation of a document.
    pub fn provenance(&self, file: EntityId) -> Woven<Vec<OpProvenance>> {
        self.rows(&TABLE_OP, &[&file.0.to_stored()])
            .iter()
            .map(|row| decoded(row, "an operation's provenance"))
            .collect()
    }

    /// A document at a version; `None`: as it stands.
    pub fn read(&self, file: EntityId, at: Option<&Version>) -> Option<DocumentRead> {
        self.read_line(DocumentId::head(file), at)
    }

    /// Any line of a document: its head, or a fork a revert opened.
    pub fn read_line(&self, line: DocumentId, at: Option<&Version>) -> Option<DocumentRead> {
        text_ops::read_at(&self.store.snapshot(), line, at)
    }

    /// Where a cursor stands in the characters of a document at a version, a deleted character's place kept.
    pub fn cursor_offset(
        &self,
        file: EntityId,
        at: Option<&Version>,
        cursor: &TextCursor,
    ) -> Option<usize> {
        text_ops::cursor_offset(&self.store.snapshot(), DocumentId::head(file), at, cursor)
    }

    /// Who wrote each stretch of a document at a version.
    pub fn blame(&self, file: EntityId, at: Option<&Version>) -> Woven<Vec<BlameRun>> {
        let read = self
            .read(file, at)
            .ok_or(WeaveError::Unreadable("a file's document"))?;
        let known: BTreeMap<OpId, OpProvenance> = self
            .provenance(file)?
            .into_iter()
            .map(|row| (row.op, row))
            .collect();
        let mut runs: Vec<BlameRun> = Vec::new();
        for (offset, place) in read.places.iter().enumerate() {
            match runs.last_mut() {
                Some(run) if run.op.op == place.op => run.to = offset + 1,
                _ => {
                    let op = known
                        .get(&place.op)
                        .cloned()
                        .ok_or(WeaveError::Unreadable("an operation's provenance"))?;
                    runs.push(BlameRun {
                        from: offset,
                        to: offset + 1,
                        op,
                    });
                }
            }
        }
        Ok(runs)
    }

    /// The bytes with this hash.
    pub fn blob(&self, hash: &[u8; 32]) -> Woven<Vec<u8>> {
        self.store
            .blob(&BlobHash(*hash))?
            .ok_or(WeaveError::Unreadable("a file's bytes"))
    }

    /// The bytes an entry of a frontier reads as.
    pub fn bytes_of(&self, entry: &Entry) -> Woven<Vec<u8>> {
        match entry {
            Entry::Bytes { hash, .. } => self.blob(hash),
            Entry::Document { file, version, .. } => {
                let read = self
                    .read(*file, Some(version))
                    .ok_or(WeaveError::Unreadable("a pinned version"))?;
                Ok(read.text.into_bytes())
            }
        }
    }

    // -------------------------------------------------------------------------------------------------------------
    // Operations: each writes its rows and its provenance in one batch. None of them touches `self.live`.
    // -------------------------------------------------------------------------------------------------------------

    fn meta_draft(
        &self,
        file: EntityId,
        change: MetaChange,
        cause: Vec<Id>,
        act: &Act,
    ) -> Woven<Draft> {
        let mut op = MetaOp {
            id: file.0,
            file,
            change,
            cause,
            by: act.by.clone(),
            at: act.at,
        };
        let said = core_rows::form::encode(&op)
            .map_err(|_| WeaveError::Unreadable("an operation of a file's path"))?;
        op.id = Id::of(PURPOSE, &[b"meta", &said]);
        self.draft(TABLE_META, &[&file.0.to_stored(), &op.id.to_stored()], &op)
    }

    pub(super) fn meta_op(&mut self, file: EntityId, change: MetaChange, act: &Act) -> Woven<()> {
        let stands = self
            .meta(file)?
            .ok_or(WeaveError::Unreadable("a file's path"))?;
        let draft = self.meta_draft(file, change, stands.heads, act)?;
        self.land(Batch::new().put(draft), act)
    }

    /// A document with its first text. Its identity is made from the act, never from the path: a file deleted and one
    /// made later at the same path are two files. The Store's sequence moves with every document opened, so no two
    /// openings on one machine share an origin.
    pub(super) fn open_document(
        &mut self,
        path: &str,
        mode: u32,
        text: &str,
        act: &Act,
    ) -> Woven<(EntityId, Version)> {
        let view = self.store.snapshot();
        let origin = [
            &self.repository.to_stored()[..],
            &self.machine.to_stored(),
            &act.at.0.to_le_bytes(),
            &view.seq().to_le_bytes(),
        ]
        .concat();
        let new = NewEntity {
            origin: origin.clone(),
            place: self.place,
            label: path.to_owned(),
            fields: BTreeMap::from([("repository".to_owned(), self.repository.to_hex())]),
            level: level::PRIVATE,
            document: None,
            source: act.by.source(),
            written_from: Vec::new(),
        };
        let (file, batch) =
            put_entity_with_document(&view, &|_| true, &self.file_kind, &act.writer(), new)?;
        debug_assert_eq!(file, entity_id(&KIND_FILE, &origin));
        self.land(batch, act)?;
        // The entity stands before its first text, so that text is an operation like every later one. The file enters
        // the tree with its text, in one batch: an entity whose text never came is in no tree.
        let opened = self.meta_draft(
            file,
            MetaChange::Opened {
                path: path.to_owned(),
                mode,
            },
            Vec::new(),
            act,
        )?;
        let (mut batch, mut pin) = (Batch::new(), Version::default());
        if !text.is_empty() {
            let start = DocumentRead::default().cursor(0);
            let first = TextChange {
                from: start,
                to: start,
                insert: text.to_owned(),
            };
            let view = self.store.snapshot();
            (_, batch) = edit_text(
                &view,
                &self.file_kind,
                &act.writer(),
                DocumentId::head(file),
                &pin,
                vec![first],
                act.by.source(),
                &[],
            )?;
            pin = ops_in(&batch)
                .last()
                .map(|(op, _)| Version::of([*op]))
                .ok_or(WeaveError::Unreadable("a first text"))?;
        }
        let batch = self.attributed(file, batch, act)?.put(opened);
        self.land(batch, act)?;
        Ok((file, pin))
    }

    /// Makes `base` of a document read as `text`, and answers the version that reads so: the last operation made, so
    /// a later or a concurrent operation never joins the pin.
    pub(super) fn edit_document(
        &mut self,
        file: EntityId,
        base: &Version,
        text: &str,
        act: &Act,
    ) -> Woven<Version> {
        let read = self
            .read(file, Some(base))
            .ok_or(WeaveError::Unreadable("a pinned version"))?;
        let changes = changes_to(&read, text);
        if changes.is_empty() {
            return Ok(base.clone());
        }
        let view = self.store.snapshot();
        let (_, batch) = edit_text(
            &view,
            &self.file_kind,
            &act.writer(),
            DocumentId::head(file),
            base,
            changes,
            act.by.source(),
            &[],
        )?;
        let pin = ops_in(&batch)
            .last()
            .map(|(op, _)| Version::of([*op]))
            .ok_or(WeaveError::Unreadable("an edit"))?;
        let batch = self.attributed(file, batch, act)?;
        self.land(batch, act)?;
        Ok(pin)
    }

    /// One operation on a path kept as bytes.
    pub(super) fn bytes_op(
        &mut self,
        path: &str,
        put: Option<(u32, &[u8])>,
        renamed_from: Option<&str>,
        act: &Act,
    ) -> Woven<()> {
        let (number, cause) = (self.next_bytes, self.last_bytes.get(path).copied());
        let mut batch = Batch::new();
        let change = match put {
            None => BytesChange::Removed,
            Some((mode, bytes)) => {
                let (hash, len) = (file_hash(bytes), bytes.len() as u64);
                let key = self.key(TABLE_BLOB, &[&hash]);
                if self.store.snapshot().get(&key).is_none() {
                    let staged = self.writing()?.stage_blob(bytes)?;
                    batch = batch
                        .put(self.draft(TABLE_BLOB, &[&hash], &len)?)
                        .use_blob(key, staged);
                }
                BytesChange::Put { hash, len, mode }
            }
        };
        let op = BytesOp {
            number,
            path: path.to_owned(),
            change,
            renamed_from: renamed_from.map(str::to_owned),
            cause,
            by: act.by.clone(),
            at: act.at,
        };
        let batch = batch.put(self.draft(TABLE_BYTES, &[&number.to_be_bytes()], &op)?);
        self.land(batch, act)?;
        self.next_bytes = number + 1;
        self.last_bytes.insert(path.to_owned(), number);
        Ok(())
    }

    // -------------------------------------------------------------------------------------------------------------
    // A writer's acts on the tree as it stands.
    // -------------------------------------------------------------------------------------------------------------

    fn stands(&self, path: &str) -> Woven<Live> {
        self.live
            .get(path)
            .copied()
            .ok_or_else(|| WeaveError::NoSuchPath(path.to_owned()))
    }

    /// Brings files in as exact bytes, text or not: nobody edited them, so they open no document.
    pub fn bring_in<'a>(
        &mut self,
        files: impl IntoIterator<Item = (&'a str, u32, &'a [u8])>,
        act: &Act,
    ) -> Woven<()> {
        self.writing()?;
        act.by.check()?;
        let files: Vec<_> = files.into_iter().collect();
        for (path, mode, _) in &files {
            check_path(path)?;
            check_mode(path, *mode)?;
            if self.live.contains_key(*path) {
                return Err(WeaveError::PathTaken((*path).to_owned()));
            }
        }
        for (path, mode, bytes) in files {
            self.bytes_op(path, Some((mode, bytes)), None, act)?;
        }
        self.reload()
    }

    /// Writes a file whole. Text a writer writes is a document: a path that stood as bytes opens one with the bytes it
    /// held, under whoever brought them in, and the change is an operation on it. Anything else is put as bytes.
    pub fn write_file(&mut self, path: &str, mode: u32, bytes: &[u8], act: &Act) -> Woven<()> {
        self.writing()?;
        act.by.check()?;
        check_path(path)?;
        check_mode(path, mode)?;
        let text = text_of(mode, bytes);
        match (self.live.get(path).copied(), text) {
            (None, Some(text)) => {
                self.open_document(path, mode, text, act)?;
            }
            (None, None) => self.bytes_op(path, Some((mode, bytes)), None, act)?,
            (Some(Live::Document { file, mode: was }), Some(text)) => {
                let now = self
                    .read(file, None)
                    .ok_or(WeaveError::Unreadable("a file's document"))?
                    .version;
                self.edit_document(file, &now, text, act)?;
                if was != mode {
                    self.meta_op(
                        file,
                        MetaChange::Mode {
                            from: was,
                            to: mode,
                        },
                        act,
                    )?;
                }
            }
            (Some(Live::Document { file, .. }), None) => {
                self.meta_op(file, MetaChange::Deleted, act)?;
                self.bytes_op(path, Some((mode, bytes)), None, act)?;
            }
            (
                Some(Live::Bytes {
                    hash, mode: was, ..
                }),
                Some(text),
            ) if hash != file_hash(bytes) => {
                let old = self.blob(&hash)?;
                let (file, base) = match text_of(was, &old) {
                    Some(old) => self.promote(path, mode, old, act)?,
                    None => {
                        self.bytes_op(path, None, None, act)?;
                        self.open_document(path, mode, text, act)?
                    }
                };
                self.edit_document(file, &base, text, act)?;
            }
            (Some(Live::Bytes { .. }), _) => self.bytes_op(path, Some((mode, bytes)), None, act)?,
        }
        self.reload()
    }

    /// The bytes at `path` become a document with the same text, by the act that brought those bytes in: whoever edits
    /// it next is blamed for the edit alone.
    pub(super) fn promote(
        &mut self,
        path: &str,
        mode: u32,
        text: &str,
        act: &Act,
    ) -> Woven<(EntityId, Version)> {
        let hash = file_hash(text.as_bytes());
        let of_these =
            |op: &BytesOp| matches!(op.change, BytesChange::Put { hash: put, .. } if put == hash);
        let first = self.bytes_ops()?.into_iter().find(of_these);
        let brought = first.map_or_else(
            || act.clone(),
            |op| Act {
                by: op.by,
                at: op.at,
            },
        );
        self.bytes_op(path, None, None, act)?;
        self.open_document(path, mode, text, &brought)
    }

    /// An edit by a writer who read the document at `seen`: it lands beside whatever was written since.
    pub fn edit_seen(
        &mut self,
        path: &str,
        seen: &Version,
        text: &str,
        act: &Act,
    ) -> Woven<Version> {
        self.writing()?;
        act.by.check()?;
        let Live::Document { file, .. } = self.stands(path)? else {
            return Err(WeaveError::NoSuchPath(path.to_owned()));
        };
        self.edit_document(file, seen, text, act)
    }

    /// Moves a file to another path. The document, its operations and every cursor on it stay as they are.
    pub fn rename(&mut self, from: &str, to: &str, act: &Act) -> Woven<()> {
        self.writing()?;
        act.by.check()?;
        check_path(to)?;
        let stands = self.stands(from)?;
        if self.live.contains_key(to) {
            return Err(WeaveError::PathTaken(to.to_owned()));
        }
        match stands {
            Live::Document { file, .. } => self.meta_op(
                file,
                MetaChange::Renamed(RenameOp {
                    from: from.to_owned(),
                    to: to.to_owned(),
                }),
                act,
            )?,
            Live::Bytes { hash, mode, .. } => {
                let bytes = self.blob(&hash)?;
                self.bytes_op(from, None, None, act)?;
                self.bytes_op(to, Some((mode, &bytes)), Some(from), act)?;
            }
        }
        self.reload()
    }

    pub fn set_mode(&mut self, path: &str, mode: u32, act: &Act) -> Woven<()> {
        self.writing()?;
        act.by.check()?;
        check_mode(path, mode)?;
        match self.stands(path)? {
            // A link's bytes are a target and a file's are its text: one never becomes the other by its mode alone.
            _ if mode == MODE_LINK => {
                return Err(WeaveError::Unsupported {
                    path: path.to_owned(),
                    why: "a link is written, not set by a mode",
                });
            }
            Live::Document { file, mode: from } if from != mode => {
                self.meta_op(file, MetaChange::Mode { from, to: mode }, act)?
            }
            Live::Bytes {
                hash, mode: from, ..
            } if from != mode => {
                let bytes = self.blob(&hash)?;
                self.bytes_op(path, Some((mode, &bytes)), None, act)?;
            }
            _ => return Ok(()),
        }
        self.reload()
    }

    pub fn delete(&mut self, path: &str, act: &Act) -> Woven<()> {
        self.writing()?;
        act.by.check()?;
        match self.stands(path)? {
            Live::Document { file, .. } => self.meta_op(file, MetaChange::Deleted, act)?,
            Live::Bytes { .. } => self.bytes_op(path, None, None, act)?,
        }
        self.reload()
    }

    // -------------------------------------------------------------------------------------------------------------
    // Frontiers.
    // -------------------------------------------------------------------------------------------------------------

    pub fn head(&self) -> Option<FrontierId> {
        self.store
            .snapshot()
            .get(&self.key(TABLE_HEAD, &[]))?
            .read_in_form()
            .ok()
    }

    pub fn frontier(&self, id: FrontierId) -> Woven<Frontier> {
        let row = self
            .store
            .snapshot()
            .get(&self.key(TABLE_FRONTIER, &[&id.0.to_stored()]))
            .ok_or(WeaveError::NoSuchFrontier(id))?;
        decoded(&row, "a frontier")
    }

    /// The first frontier that held the tree of this name.
    pub fn frontier_with(&self, fork: ForkHash) -> Option<FrontierId> {
        self.store
            .snapshot()
            .get(&self.key(TABLE_FORK, &[&fork.0]))?
            .read_in_form()
            .ok()
    }

    /// Every move of the head, oldest first.
    pub fn head_moves(&self) -> Woven<Vec<HeadMove>> {
        self.rows(&TABLE_HEAD_MOVE, &[])
            .iter()
            .map(|row| decoded(row, "a move of the head"))
            .collect()
    }

    /// Keeps a test receipt for a frontier: what makes it one a revert and a tested export may name.
    pub fn mark_tested(&mut self, id: FrontierId, receipt: Id, act: &Act) -> Woven<()> {
        self.writing()?;
        act.by.check()?;
        self.frontier(id)?;
        let draft = self.draft(TABLE_TESTED, &[&id.0.to_stored()], &receipt)?;
        self.land(Batch::new().put(draft), act)
    }

    /// The test receipt of a frontier.
    pub fn tested(&self, id: FrontierId) -> Option<Id> {
        self.store
            .snapshot()
            .get(&self.key(TABLE_TESTED, &[&id.0.to_stored()]))?
            .read_in_form()
            .ok()
    }

    pub(super) fn entry_of(&self, file: EntityId, version: Version, mode: u32) -> Woven<Entry> {
        let text = self
            .read(file, Some(&version))
            .ok_or(WeaveError::Unreadable("a pinned version"))?
            .text;
        Ok(Entry::Document {
            file,
            version,
            mode,
            hash: file_hash(text.as_bytes()),
            len: text.len() as u64,
        })
    }

    fn entries_now(&self) -> Woven<BTreeMap<String, Entry>> {
        let mut entries = BTreeMap::new();
        for (path, live) in &self.live {
            let entry = match live {
                Live::Bytes {
                    hash, len, mode, ..
                } => Entry::Bytes {
                    mode: *mode,
                    hash: *hash,
                    len: *len,
                },
                Live::Document { file, mode } => {
                    let read = self
                        .read(*file, None)
                        .ok_or(WeaveError::Unreadable("a file's document"))?;
                    Entry::Document {
                        file: *file,
                        version: read.version,
                        mode: *mode,
                        hash: file_hash(read.text.as_bytes()),
                        len: read.text.len() as u64,
                    }
                }
            };
            entries.insert(path.clone(), entry);
        }
        Ok(entries)
    }

    pub(super) fn put_frontier(
        &mut self,
        kind: FrontierKind,
        parents: Vec<FrontierId>,
        entries: BTreeMap<String, Entry>,
        message: String,
        act: &Act,
    ) -> Woven<FrontierId> {
        for path in entries.keys() {
            // A path under a file: no tree holds both. Every folder above a path is looked up, not its neighbours.
            let above = path.match_indices('/').map(|(at, _)| &path[..at]);
            if let Some(clash) = above
                .into_iter()
                .find(|folder| entries.contains_key(*folder))
            {
                return Err(WeaveError::PathTaken(clash.to_owned()));
            }
        }
        let mut frontier = Frontier {
            id: FrontierId(self.repository),
            kind,
            parents,
            entries,
            message,
            by: act.by.clone(),
            at: act.at,
        };
        let said =
            core_rows::form::encode(&frontier).map_err(|_| WeaveError::Unreadable("a frontier"))?;
        frontier.id = FrontierId::of(&[&said]);
        let mut batch = Batch::new().put(self.draft(
            TABLE_FRONTIER,
            &[&frontier.id.0.to_stored()],
            &frontier,
        )?);
        let fork = ForkHash::of_entries(&frontier.entries);
        if self.frontier_with(fork).is_none() {
            batch = batch.put(self.draft(TABLE_FORK, &[&fork.0], &frontier.id)?);
        }
        self.land(batch, act)?;
        Ok(frontier.id)
    }

    /// Moves the head from where it was read to `to`, with its receipt, in one batch.
    pub(super) fn move_head(
        &mut self,
        to: FrontierId,
        reverted_to: Option<FrontierId>,
        forks: Vec<DocumentId>,
        act: &Act,
    ) -> Woven<()> {
        let key = self.key(TABLE_HEAD, &[]);
        let stands = self.store.snapshot().get(&key);
        let expected = stands
            .as_ref()
            .map_or(Expected::Absent, |row| Expected::Version(row.version()));
        let number = self.rows(&TABLE_HEAD_MOVE, &[]).len() as u64;
        let receipt = HeadMove {
            number,
            from: self.head(),
            to,
            reverted_to,
            forks,
            by: act.by.clone(),
            at: act.at,
        };
        let batch = Batch::new()
            .expect(key, expected)
            .put(self.draft(TABLE_HEAD, &[], &to)?)
            .put(self.draft(TABLE_HEAD_MOVE, &[&number.to_be_bytes()], &receipt)?);
        self.land(batch, act)
    }

    /// Pins the tree as it stands as a commit on the head, and moves the head to it. `tested`: the receipt of the run
    /// that tested this tree.
    pub fn commit(&mut self, message: &str, tested: Option<Id>, act: &Act) -> Woven<FrontierId> {
        self.writing()?;
        act.by.check()?;
        let entries = self.entries_now()?;
        let id = self.put_frontier(
            FrontierKind::Commit,
            self.head().into_iter().collect(),
            entries,
            message.to_owned(),
            act,
        )?;
        if let Some(receipt) = tested {
            self.mark_tested(id, receipt, act)?;
        }
        self.move_head(id, None, Vec::new(), act)?;
        Ok(id)
    }

    /// Takes the tree back to an older TESTED frontier without taking anything out. Each document that reads otherwise
    /// gets a fork opened at the older version and the operations that make its head read as it did; each path, mode
    /// and deletion is answered by one more operation; the head moves to a new frontier that holds the older tree.
    pub fn revert(&mut self, to: FrontierId, act: &Act) -> Woven<FrontierId> {
        self.writing()?;
        act.by.check()?;
        let target = self.frontier(to)?;
        let receipt = self.tested(to).ok_or(WeaveError::NotTested(to))?;
        let mut forks = Vec::new();
        let mut entries = BTreeMap::new();
        for (path, entry) in &target.entries {
            let pinned = match entry {
                Entry::Bytes { .. } => entry.clone(),
                Entry::Document {
                    file,
                    version,
                    mode,
                    ..
                } => {
                    let now = self
                        .read(*file, None)
                        .ok_or(WeaveError::Unreadable("a file's document"))?;
                    let then = self
                        .read(*file, Some(version))
                        .ok_or(WeaveError::Unreadable("a pinned version"))?;
                    let pin = if now.text == then.text {
                        now.version
                    } else {
                        let (fork, pin) = self.take_back(*file, version, &now.version, act)?;
                        forks.push(fork);
                        pin
                    };
                    self.entry_of(*file, pin, *mode)?
                }
            };
            entries.insert(path.clone(), pinned);
        }
        let touched = self.every_file()?;
        self.settle(&entries, &touched, None, act)?;
        let message = format!("Revert to {}", to.0.to_hex());
        let id = self.put_frontier(
            FrontierKind::Revert { to },
            self.head().into_iter().collect(),
            entries,
            message,
            act,
        )?;
        self.mark_tested(id, receipt, act)?;
        self.move_head(id, Some(to), forks, act)?;
        Ok(id)
    }

    fn take_back(
        &mut self,
        file: EntityId,
        to: &Version,
        now: &Version,
        act: &Act,
    ) -> Woven<(DocumentId, Version)> {
        let head = DocumentId::head(file);
        let (fork, batch) = fork_document(
            &self.store.snapshot(),
            &self.file_kind,
            &act.writer(),
            head,
            to,
        )?;
        let batch = self.attributed(file, batch, act)?;
        self.land(batch, act)?;
        let cut = |text: &Version| DocumentCut {
            text: text.clone(),
            layout: None,
        };
        let view = self.store.snapshot();
        let (after, batch) = core_memory::layout_ops::take_back(
            &view,
            &self.file_kind,
            &act.writer(),
            head,
            &cut(to),
            &cut(now),
            act.by.source(),
        )?;
        let batch = self.attributed(file, batch, act)?;
        self.land(batch, act)?;
        Ok((fork, after.text))
    }

    fn every_file(&self) -> Woven<BTreeSet<EntityId>> {
        self.rows(&TABLE_META, &[])
            .iter()
            .map(|row| decoded::<MetaOp>(row, "an operation of a file's path").map(|op| op.file))
            .collect()
    }

    /// Makes the tree as it stands hold `entries`: one more operation for each of `touched` whose path, mode or
    /// standing differs, and for each path of bytes that differs, among `paths` (`None`: every one). Text is not
    /// touched here, and neither is what a writer of the vault changed elsewhere and has not committed.
    pub(super) fn settle(
        &mut self,
        entries: &BTreeMap<String, Entry>,
        touched: &BTreeSet<EntityId>,
        paths: Option<&BTreeSet<String>>,
        act: &Act,
    ) -> Woven<()> {
        let among = |path: &String| paths.is_none_or(|paths| paths.contains(path));
        self.reload()?;
        let wanted: BTreeMap<EntityId, (&String, u32)> = entries
            .iter()
            .filter_map(|(path, entry)| Some((entry.file()?, (path, entry.mode()))))
            .collect();
        for file in touched {
            let stands = self
                .meta(*file)?
                .ok_or(WeaveError::Unreadable("a file's path"))?;
            match wanted.get(file) {
                None if stands.deleted => {}
                None => self.meta_op(*file, MetaChange::Deleted, act)?,
                Some((path, mode)) if stands.deleted => self.meta_op(
                    *file,
                    MetaChange::Restored {
                        path: (*path).clone(),
                        mode: *mode,
                    },
                    act,
                )?,
                Some((path, mode)) => {
                    if stands.path != **path {
                        self.meta_op(
                            *file,
                            MetaChange::Renamed(RenameOp {
                                from: stands.path,
                                to: (*path).clone(),
                            }),
                            act,
                        )?;
                    }
                    if stands.mode != *mode {
                        self.meta_op(
                            *file,
                            MetaChange::Mode {
                                from: stands.mode,
                                to: *mode,
                            },
                            act,
                        )?;
                    }
                }
            }
        }
        let bytes: Vec<(String, [u8; 32], u32)> = self
            .live
            .iter()
            .filter_map(|(path, live)| match live {
                Live::Bytes { hash, mode, .. } if among(path) => Some((path.clone(), *hash, *mode)),
                _ => None,
            })
            .collect();
        for (path, hash, mode) in &bytes {
            if !matches!(entries.get(path), Some(Entry::Bytes { hash: wanted, mode: want, .. }) if wanted == hash && want == mode)
            {
                self.bytes_op(path, None, None, act)?;
            }
        }
        for (path, entry) in entries.iter().filter(|(path, _)| among(path)) {
            let Entry::Bytes { hash, mode, .. } = entry else {
                continue;
            };
            if !bytes
                .iter()
                .any(|(at, have, as_mode)| at == path && have == hash && as_mode == mode)
            {
                let held = self.blob(hash)?;
                self.bytes_op(path, Some((*mode, &held)), None, act)?;
            }
        }
        self.reload()
    }

    /// The frontiers in which the file at `path` of `at` changed, newest first, followed by its document across every
    /// rename: the path it had in each.
    pub fn history(&self, at: FrontierId, path: &str) -> Woven<Vec<(String, Frontier)>> {
        let mut found = Vec::new();
        let (mut waits, mut seen) = (vec![(at, path.to_owned())], BTreeSet::new());
        while let Some((id, path)) = waits.pop() {
            if !seen.insert(id) {
                continue;
            }
            let frontier = self.frontier(id)?;
            let Some(entry) = frontier.entries.get(&path).cloned() else {
                continue;
            };
            let mut same = false;
            for parent in &frontier.parents {
                let before = self.frontier(*parent)?;
                let named = match entry.file() {
                    Some(file) => before
                        .entries
                        .iter()
                        .find(|(_, entry)| entry.file() == Some(file))
                        .or_else(|| before.entries.get_key_value(&path)),
                    None => before.entries.get_key_value(&path),
                };
                if let Some((was, old)) = named {
                    same |=
                        *was == path && old.hash() == entry.hash() && old.mode() == entry.mode();
                    waits.push((*parent, was.clone()));
                }
            }
            if !same {
                found.push((path, frontier));
            }
        }
        found.sort_by_key(|(_, frontier)| std::cmp::Reverse(frontier.at));
        Ok(found)
    }

    // -------------------------------------------------------------------------------------------------------------
    // The rows of the Git side.
    // -------------------------------------------------------------------------------------------------------------

    pub(super) fn git_row<T: Serialize + DeserializeOwned>(
        &self,
        table: Name,
        key: &[u8],
    ) -> Option<T> {
        self.store
            .snapshot()
            .get(&self.key(table, &[key]))?
            .read_in_form()
            .ok()
    }

    pub(super) fn put_git_row<T: Serialize>(
        &mut self,
        table: Name,
        keys: &[&[u8]],
        value: &T,
        act: &Act,
    ) -> Woven<()> {
        let mut batch = Batch::new();
        for key in keys {
            batch = batch.put(self.draft(table.clone(), &[key], value)?);
        }
        self.land(batch, act)
    }
}

/// The operations of a map so that each stands after those it was made on.
fn in_order(mut ops: Vec<MetaOp>) -> Vec<MetaOp> {
    ops.sort_by_key(|op| (op.at, op.id));
    let (mut ordered, mut placed): (Vec<MetaOp>, BTreeSet<Id>) =
        (Vec::with_capacity(ops.len()), BTreeSet::new());
    while !ops.is_empty() {
        // An operation whose cause is not here stands last, in the order of its moment: it is never left out.
        let next = ops
            .iter()
            .position(|op| op.cause.iter().all(|cause| placed.contains(cause)))
            .unwrap_or(0);
        let op = ops.remove(next);
        placed.insert(op.id);
        ordered.push(op);
    }
    ordered
}

/// The map its operations make: each in causal order, so of two renames made apart the later moment names the file,
/// the same on every machine. `None` for no operation.
fn fold_meta(ops: Vec<MetaOp>) -> Option<FileMeta> {
    let caused: BTreeSet<Id> = ops.iter().flat_map(|op| op.cause.iter().copied()).collect();
    let heads = ops
        .iter()
        .map(|op| op.id)
        .filter(|id| !caused.contains(id))
        .collect();
    let mut meta: Option<FileMeta> = None;
    for op in in_order(ops) {
        match (op.change, &mut meta) {
            (MetaChange::Opened { path, mode }, slot @ None) => {
                *slot = Some(FileMeta {
                    path,
                    mode,
                    deleted: false,
                    heads: Vec::new(),
                })
            }
            (MetaChange::Renamed(rename), Some(meta)) => meta.path = rename.to,
            (MetaChange::Mode { to, .. }, Some(meta)) => meta.mode = to,
            (MetaChange::Deleted, Some(meta)) => meta.deleted = true,
            (MetaChange::Restored { path, mode }, Some(meta)) => {
                (meta.path, meta.mode, meta.deleted) = (path, mode, false)
            }
            _ => {}
        }
    }
    meta.map(|meta| FileMeta { heads, ..meta })
}
