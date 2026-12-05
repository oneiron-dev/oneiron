//! The forms of the pack's verbs: what `merge-queue`, `code-workspace`, `git-bridge` and `build-cache` build
//! against. Every form is postcard of the struct as written here, fields in this order. They define no second one.
//!
//! A COMMIT'S ID, A CHANGE'S ID and A REPOSITORY'S ID are the core's `Id` (of the commit's Record, the change's
//! Record and the repository's Entity). A POINTER'S NAME is text: [`POINTER_HEAD`], [`POINTER_GREEN`] or a branch
//! label (`conflict_claim::check_branch_label`). THE TREE MAP is [`TreeMap`]. THE CONFLICT CLAIM is
//! `conflict_claim::OpenConflict` and `ConflictResolution`. THE CODE LOCATOR is `code_locator::CodeLocator`.

use std::collections::BTreeMap;

use core_pack_api::base::fingerprint::Id;
use core_pack_api::document::Version;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

pub use crate::code_locator::CodeLocator;
pub use crate::commit_chain::CommitKind;
pub use crate::conflict_claim::{ConflictResolution, OpenConflict};

/// The pointer every landing moves.
pub const POINTER_HEAD: &str = "head";
/// The pointer that names the newest commit whose tree was tested.
pub const POINTER_GREEN: &str = "green";

/// One path of a tree: bytes by their hash (the core's plain file hash) with their length and git mode, or a file
/// of the repository as a document pinned at a version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TreePath {
    Bytes { hash: [u8; 32], bytes: u64, mode: u32 },
    /// A file's document (`code.file`, its entity `file`) at the version `code.commit.record` read at its head: the
    /// commit's text of the path is the document read at `version`. It holds the entity's id and the ids of the
    /// version's operations, never a word of the text: once an operation of the version is erased, the path reads
    /// `code.version_missing`. Since 0.2.0.
    Document { file: Id, version: Version, mode: u32 },
}

impl TreePath {
    pub fn mode(&self) -> u32 {
        match self {
            TreePath::Bytes { mode, .. } | TreePath::Document { mode, .. } => *mode,
        }
    }
}

/// A path of a tree handed as a file document of the repository (`code.file.open`): `code.commit.record` reads it at
/// its head and pins the version it read. Since 0.2.0.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileNamed {
    pub path: String,
    pub file: Id,
    pub mode: u32,
}

/// The tree map of a commit: every path (checked by `repository_path::check_repository_path`) to what it holds.
pub type TreeMap = BTreeMap<String, TreePath>;

/// One file handed in with its bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileBytes {
    pub path: String,
    pub mode: u32,
    pub bytes: Vec<u8>,
}

/// Where a repository's bytes are kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kept {
    /// In the vault: every snapshot holds its files' bytes.
    InVault,
    /// By pointer to a folder outside (the text names it for a person; nothing here opens it): data with no copy
    /// until `code.repo.capture`.
    ByPointer { folder: String },
}

/// `code.repo.register`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisterArgs {
    pub name: String,
    pub kept: Kept,
    /// Where it came from (a remote's address, a folder), for a person; empty: made here.
    pub came_from: String,
}

/// The answer of `code.repo.register` and of `code.repo.archive`, and the input of `code.repo.archive`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepositoryNamed {
    pub repository: Id,
}

/// `code.repo.capture`: the bytes of paths of one commit's tree, copied into the vault. Each file's hash must be
/// the tree's for its path. A capture may come in several calls; the repository says "kept in the vault" when a
/// call leaves no path of that commit's tree outside.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureArgs {
    pub repository: Id,
    pub commit: Id,
    pub files: Vec<FileBytes>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Captured {
    pub commit: Id,
    /// File contents this call brought into the vault (two paths with the same bytes are one content).
    pub files: u64,
    /// Paths of the commit's tree whose bytes are still outside.
    pub left_outside: u64,
}

/// The tree a commit is recorded with.
// NEED[G37]: `Changes(Vec<Id>)`, the parent's tree with the forks of these changes applied, joins as a variant.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TreeHanded {
    /// Every path with its bytes: they are kept in the vault.
    Files(Vec<FileBytes>),
    /// Every path by hash only: the bytes stay in the folder outside (a repository kept by pointer). A path handed
    /// here as a document is refused: a version is pinned by the read of `Documents`, never named by a caller.
    Hashes(TreeMap),
    /// The paths `files` file documents of this repository, each read at its head in the act's one view and pinned at
    /// the version read (`TreePath::Document`), and the paths `bytes` with their bytes, kept in the vault as `Files`'
    /// are. A path is named once across both. Since 0.2.0.
    Documents { files: Vec<FileNamed>, bytes: Vec<FileBytes> },
}

/// `code.commit.record`. `evidence` is what the caller hands in to say the tree was tested (ids of its own rows,
/// kept and never read here).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitRecordArgs {
    pub repository: Id,
    /// `None`: the first commit of a chain.
    pub parent: Option<Id>,
    pub message: String,
    pub tree: TreeHanded,
    pub evidence: Vec<Id>,
}

/// The answer of `code.commit.record` and of `code.revert`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitRecorded {
    pub commit: Id,
}

/// `code.revert`: a NEW commit on `parent` whose tree is the tree of `to`, which is `parent` or an ancestor of it.
/// It moves no pointer: `code.pointer.advance` does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevertArgs {
    pub repository: Id,
    pub parent: Id,
    pub to: Id,
}

/// `code.pointer.advance`: the pointer moves from `expected` (`None`: it names nothing yet) to `to`, or the call
/// is refused `code.pointer_moved` and nothing is written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointerAdvanceArgs {
    pub repository: Id,
    pub pointer: String,
    pub expected: Option<Id>,
    pub to: Id,
}

/// The answer of an advance: both commits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointerAdvanced {
    pub to: Id,
    pub from: Option<Id>,
}

/// `code.pointer.read`: answers `Option<PointerSeen>`; `None` where the pointer names nothing or the caller is not
/// shown the repository.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointerReadArgs {
    pub repository: Id,
    pub pointer: String,
}

/// A pointer's row as it stands (also its stored form).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointerSeen {
    /// The commit it names.
    pub to: Id,
    /// The commit it named before its last move.
    pub from: Option<Id>,
    /// How many times it was moved.
    pub moves: u64,
}

/// `code.change.open`: a change against `base`, with its intent in one line.
// NEED[G37]: the forks of the files the change edits (`documents.fork` under the change's id) join here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeOpenArgs {
    pub repository: Id,
    pub base: Id,
    pub intent: String,
}

/// The answer of `code.change.open` and of `code.change.withdraw`, and the input of `code.change.withdraw`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeNamed {
    pub change: Id,
}

/// `code.conflict.record`: an open conflict on a branch. `trees` are the base, ours and theirs, each a 40-hex
/// object id (the ported claim's rule); `evidence` are rows the caller is shown, the claim's sources.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConflictRecordArgs {
    pub repository: Id,
    pub branch: String,
    pub trees: [String; 3],
    pub paths: Vec<String>,
    /// None, or the two proposals that met.
    pub proposals: Vec<Id>,
    pub evidence: Vec<RowKey>,
}

/// `code.conflict.resolve`: a newer claim that names the chosen tree; the open one stays readable.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConflictResolveArgs {
    pub repository: Id,
    pub conflict: Id,
    pub resolved_tree: String,
    pub paths: Vec<String>,
}

/// The answer of `code.conflict.record` (the open claim) and of `code.conflict.resolve` (the newer claim).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConflictNamed {
    pub conflict: Id,
}

/// Which commit a read is at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum At {
    /// The commit a pointer names now.
    Pointer(String),
    Commit(Id),
}

/// What `code.read` reads.
// NEED[G37]: `Live { path }` (a file's document as it stands) and a symbol with its neighbours join as variants.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadWhat {
    /// The commit and its whole tree map.
    Tree,
    /// A stretch of one file's bytes: `len` bytes from `from` (cut at the file's end).
    File { path: String, from: u64, len: u64 },
    /// Every conflict claim of the repository the caller is shown, oldest first.
    Conflicts,
    /// The symbols the ingest made for the tree green names (of one path, or of every path), each with the
    /// symbols it is related to. `at` is not read.
    Symbols { path: Option<String> },
    /// The commit `at` names, alone: no tree is read. Since 0.2.0.
    Commit,
    /// A change of the repository and its state; `at` is not read. Since 0.2.0.
    Change { change: Id },
    /// The file document the tree at `at` names for `path`, as it stands now (its head), answered as
    /// `ReadAnswer::File` whole; a path of bytes is refused `code.invalid`. Since 0.2.0.
    Live { path: String },
}

/// `code.read`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadArgs {
    pub repository: Id,
    pub at: At,
    pub what: ReadWhat,
}

/// A commit as a reader sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitSeen {
    pub commit: Id,
    pub kind: CommitKind,
    pub parent: Option<Id>,
    pub reverted_to: Option<Id>,
    pub message: String,
    /// Who recorded it and when: the receipt of the act that wrote it.
    /// Who recorded the commit, while the act is still shown that person's row; `None` for an actor who was
    /// erased, whom the caller is not shown, or who is no person.
    pub writer: Option<Id>,
    pub written: Moment,
    pub evidence: Vec<Id>,
    pub tree_hash: [u8; 32],
    pub fold: Id,
}

/// A conflict claim as a reader sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConflictSeen {
    pub conflict: Id,
    pub believed: bool,
    pub claim: ConflictClaim,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConflictClaim {
    Open(OpenConflict),
    Resolved(ConflictResolution),
}

/// The answer of `code.read`. A reader who is not shown the repository gets the refusal `code.not_there`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadAnswer {
    Tree { commit: CommitSeen, tree: TreeMap },
    /// `total` is the file's whole length. Bytes that are not in the vault, and a document whose pinned version is
    /// erased, are refused `code.version_missing`. A document's `hash` is the core's plain hash of its text as read.
    File { commit: Id, hash: [u8; 32], mode: u32, total: u64, bytes: Vec<u8> },
    Conflicts(Vec<ConflictSeen>),
    /// In the order of path, lines and name.
    Symbols(Vec<SymbolSeen>),
    /// `ReadWhat::Commit`. Since 0.2.0.
    Commit(CommitSeen),
    /// `ReadWhat::Change`. Since 0.2.0.
    Change(ChangeSeen),
}

/// A change as `code.read` gives it: its base commit, its intent, and whether it was withdrawn (archived). Since 0.2.0.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeSeen {
    pub change: Id,
    pub base: Id,
    pub intent: String,
    pub withdrawn: bool,
}

/// A symbol as a reader sees it: the id of its Entity, its name, its kind (`function`, `struct`, `module`, ...),
/// where it stands (`lines` is `<first>-<last>`, 1-based) and its neighbours in Memory's graph, in the order of
/// relation and id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolSeen {
    pub symbol: Id,
    pub name: String,
    pub kind: String,
    pub path: String,
    pub lines: String,
    pub neighbours: Vec<Neighbour>,
}

/// An edge from a symbol: the relation (`code.mentions`, `code.adjacent`, `code.calls`, `code.refs`,
/// `code.imports`) and the symbol it reaches.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Neighbour {
    pub relation: String,
    pub symbol: Id,
}

/// `code.diff`: between the trees of two commits; `path`: one file alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffArgs {
    pub repository: Id,
    pub from: Id,
    pub to: Id,
    pub path: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PathChange {
    Added,
    Removed,
    Changed,
}

/// One path that differs. `units` is the semantic change list rendered as text (`semantic_diff`), for a file
/// whose two sides are text and in the vault; else empty.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathDiff {
    pub path: String,
    pub change: PathChange,
    pub units: String,
}

/// `code.blame`: for each unit of code of the tree at `at` (or of `path` alone), the commit that last changed it.
// NEED[G37]: by operation (who wrote each surviving character) over the file's document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlameArgs {
    pub repository: Id,
    pub at: Id,
    pub path: Option<String>,
}

/// One unit and the commit that last changed it: who recorded that commit, when, and why (its message). `unit` is
/// the identity the semantic change list gives a definition; a file the grammar does not read is one unit, `file`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnitBlame {
    pub path: String,
    pub unit: String,
    pub commit: Id,
    /// Who recorded the commit, while the act is still shown that person's row; `None` for an actor who was
    /// erased, whom the caller is not shown, or who is no person.
    pub writer: Option<Id>,
    pub written: Moment,
    pub message: String,
}

/// `code.verify`: folds the chain under `head` again and compares it with what is stored; refused
/// `code.fold_differs` where one differs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifyArgs {
    pub repository: Id,
    pub head: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verified {
    pub commits: u64,
    pub fold: Id,
}

/// What the ingest keeps for a repository (`code.ingest`, read with `code.read` by nobody: counts and ids only).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ingested {
    /// The green commit the symbols were last made for.
    pub commit: Id,
    pub runs: u64,
    pub files: u64,
    pub symbols: u64,
}

/// A refused run of the ingest for a repository (`code.ingest`, keyed `<the repository's stored id>/refused`, beside
/// its row `Ingested`): the green commit it could not make symbols for and the word it was refused with; never a
/// path or a word of a file. The run that next lands for the repository takes it out. Since 0.2.0.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IngestRefused {
    pub commit: Id,
    pub word: core_pack_api::base::register::Name,
}

/// `code.file.open`: a file of the repository made a document (`code.file`) with its first text. Since 0.2.0. A
/// second open of the path a file was opened at answers that standing file for the same text and is refused for
/// another (the text is edited with `documents.edit`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileOpenArgs {
    pub repository: Id,
    pub path: String,
    pub text: String,
}

/// The answer of `code.file.open`: the file's entity; its document is `DocumentId::head(EntityId(file))`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileOpened {
    pub file: Id,
}

