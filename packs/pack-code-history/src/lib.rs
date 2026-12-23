//! Pack `code` (crate `pack-code-history`): what the vault keeps of a repository's code and of how it came to be.
//!
//! A repository is an Entity; a commit is a Record whose tree is kept in snapshot Records (each path as bytes by
//! hash, the bytes as large bytes of the snapshot's row); a pointer is a row one writer moves; a conflict is a
//! Claim. Every name the pack declares is a constant here. The forms other packs build against: [`forms`].
//! The pure parts (parsers, the fold, the claim, the locator) are the modules `PORTED.md` lists.
//!
//! A file as a document (`kinds::FILE`, the verb `code.file.open`; the pack `documents` edits it through the Gate's
//! door) is pinned by a commit's tree since 0.2.0: the tree row keeps the file's entity and the ids of the version's
//! operations, and the path the tree gives it stands in a name row written from the file (`kinds::PATH_NAME`), so
//! the file's erase takes the name with the text.

pub mod cjs_symbols;
pub mod code_locator;
pub mod body;
pub mod code_refusal;
pub mod commit_chain;
pub mod conflict_claim;
pub mod declaration;
pub mod file_mode;
pub mod forms;
pub mod line_index;
pub mod repository_path;
pub mod rows;
pub mod rust_symbols;
pub mod semantic_diff;
pub mod tree_partition;
pub mod unit_blame;

#[cfg(test)]
mod tests;

pub use body::{CodeBody, body};
pub use declaration::declaration;

use core_pack_api::base::register::Name;

/// The pack's name. A build's crate is `pack-code-history`; every declared name sits under `code`.
pub const PACK: Name = Name::new("code");

pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A repository: an Entity of Memory's with no document, keyed by its id; its label is its name.
    pub const REPOSITORY: Name = Name::new("code.repository");
    /// The tree of a commit, or a part of it: a Record whose text is one line per path; it uses the files' bytes.
    pub const SNAPSHOT: Name = Name::new("code.snapshot");
    /// A commit: a Record whose text is its message.
    pub const COMMIT: Name = Name::new("code.commit");
    /// A pointer: a row of the table `code.pointer`, keyed `<the repository's stored id>/<the pointer's name>`,
    /// read by anyone in its place. Other packs HEAR this kind.
    pub const POINTER: Name = Name::new("code.pointer");
    /// A change against a base commit: a Record whose text is its intent.
    pub const CHANGE: Name = Name::new("code.change");
    /// A conflict: a Claim about the repository; a resolution is a newer claim that replaces it.
    pub const CONFLICT: Name = Name::new("code.conflict");
    /// The bytes of one file content of a repository: a row of the table `code.blob`, keyed
    /// `<the repository's stored id>/<the 32 bytes of the hash>`; its body is the length, and it uses the bytes.
    /// It declares no reader rule: its rows are given to this pack's body alone, never to a pack that hears.
    pub const BLOB: Name = Name::new("code.blob");
    /// A unit of code (a Rust definition) of the tree green names: an Entity whose label is its name. Made again
    /// by the ingest at each move of green.
    pub const SYMBOL: Name = Name::new("code.symbol");
    /// An edge of Memory's graph between two symbols: one mentions the other, or they are neighbours in a file.
    pub const EDGE: Name = Name::new("code.edge");
    /// What the ingest last made for a repository: a row of the table `code.ingest`, keyed
    /// `<the repository's stored id>/ingest`; ids and counts only.
    pub const INGEST: Name = Name::new("code.ingest");
    /// A file of a repository as a DOCUMENT: an Entity with a text document, written from its repository (its
    /// erase takes it), its label the path. The pack `documents` edits, forks and accepts it through the Gate's
    /// door (`writer_admission`); no other pack writes it. Since 0.2.0.
    pub const FILE: Name = Name::new("code.file");
    /// The path one commit's tree gives one file document: a Record whose text is the path, written FROM the file
    /// and from its repository, so the erase of either takes it. The tree row names it by its id and holds no path. Since 0.2.0.
    pub const PATH_NAME: Name = Name::new("code.path_name");
}

pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const REPO_REGISTER: Name = Name::new("code.repo.register");
    pub const REPO_CAPTURE: Name = Name::new("code.repo.capture");
    pub const REPO_ARCHIVE: Name = Name::new("code.repo.archive");
    pub const REPO_RESTORE: Name = Name::new("code.repo.restore");
    pub const READ: Name = Name::new("code.read");
    pub const DIFF: Name = Name::new("code.diff");
    pub const BLAME: Name = Name::new("code.blame");
    pub const VERIFY: Name = Name::new("code.verify");
    pub const CHANGE_OPEN: Name = Name::new("code.change.open");
    pub const CHANGE_WITHDRAW: Name = Name::new("code.change.withdraw");
    pub const COMMIT_RECORD: Name = Name::new("code.commit.record");
    pub const REVERT: Name = Name::new("code.revert");
    pub const POINTER_ADVANCE: Name = Name::new("code.pointer.advance");
    pub const POINTER_READ: Name = Name::new("code.pointer.read");
    pub const CONFLICT_RECORD: Name = Name::new("code.conflict.record");
    pub const CONFLICT_RESOLVE: Name = Name::new("code.conflict.resolve");
    /// The job that hears a pointer's move, and the verb of its name that only the core calls.
    pub const SYMBOLS_INGEST: Name = Name::new("code.symbols.ingest");
    /// The entry that fills `artifacts.kind.versions` for a repository: its versions are the commits under head.
    pub const ARTIFACT_VERSIONS: Name = Name::new("code.artifact.versions");
    /// A file of a repository made a document with its first text (`code.file`). Since 0.2.0.
    pub const FILE_OPEN: Name = Name::new("code.file.open");
}

/// The pack whose verbs a file's document admits as its writers: `documents` edits, forks and accepts it.
pub const FILE_WRITERS: Name = Name::new("documents");

pub mod keys {
    use core_pack_api::base::register::Name;
    /// How many paths one snapshot Record holds; a larger tree is kept in parts of this size and is not refused.
    pub const SNAPSHOT_FILES: Name = Name::new("code.snapshot.files");
    /// Today's value (old `CODEBASE_SNAPSHOT_MAX_FILES`).
    pub const SNAPSHOT_FILES_DEFAULT: i64 = 100_000;
    /// The most bytes of one file that the ingest, the diff and the blame read as text; a longer file stays bytes
    /// (one unit, no symbol) and no byte of it is read. 0: no ceiling. Refuses nothing. Offered at the vault alone:
    /// the ingest is a job that hears at the vault and reads the values of its one act.
    pub const FILE_DOCUMENT_BYTES: Name = Name::new("code.file.document_bytes");
    /// No ceiling until the Owner sets one (old `MAX_FILE_BYTES`: 64 MiB).
    pub const FILE_DOCUMENT_BYTES_DEFAULT: i64 = 0;
    // NEED[G37]: the brief's key `code.index.at` (which version of a file the index reads: the tested tree or each
    // edit) is declared when a file is a document; until then no code would read it, and the ingest reads the tree
    // green names.
    /// The Owner's own ceiling on the commits one walk of a chain reads (a verify, an advance's fold, a blame, a
    /// revert's ancestor rule, the versions of a repository): with a value over 0 a longer walk answers
    /// `code.chain_too_long` and names this key. 0: no ceiling.
    pub const CHAIN_COMMITS: Name = Name::new("code.chain.commits");
    /// The old rule: a walk is never refused past a step count.
    pub const CHAIN_COMMITS_DEFAULT: i64 = 0;
}

pub mod words {
    use core_pack_api::base::register::Name;
    /// The pointer does not name the commit the caller expected.
    pub const POINTER_MOVED: Name = Name::new("code.pointer_moved");
    /// A path's bytes at that commit are not in the vault.
    pub const VERSION_MISSING: Name = Name::new("code.version_missing");
    /// A fold computed again differs from the stored one, or the chain does not fold.
    pub const FOLD_DIFFERS: Name = Name::new("code.fold_differs");
    /// A repository, a commit, a change or a conflict that is not there, or that the caller is not shown.
    pub const NOT_THERE: Name = Name::new("code.not_there");
    /// An input that breaks a rule of its form; the text names the rule.
    pub const INVALID: Name = Name::new("code.invalid");
    /// A walk of a chain met more commits than the ceiling the Owner set in `code.chain.commits`; the chain itself may fold.
    pub const CHAIN_TOO_LONG: Name = Name::new("code.chain_too_long");
    pub const ERROR_WORDS: &[Name] = &[POINTER_MOVED, VERSION_MISSING, FOLD_DIFFERS, NOT_THERE, INVALID, CHAIN_TOO_LONG];

    pub const REGISTERED: Name = Name::new("code.registered");
    pub const CAPTURED: Name = Name::new("code.captured");
    pub const ARCHIVED: Name = Name::new("code.archived");
    pub const OPENED: Name = Name::new("code.opened");
    pub const WITHDRAWN: Name = Name::new("code.withdrawn");
    pub const COMMITTED: Name = Name::new("code.committed");
    pub const ADVANCED: Name = Name::new("code.advanced");
    pub const REVERTED: Name = Name::new("code.reverted");
    pub const CONFLICT_RECORDED: Name = Name::new("code.conflict_recorded");
    pub const RESOLVED: Name = Name::new("code.resolved");
    pub const RESTORED: Name = Name::new("code.restored");
    pub const FILE_OPENED: Name = Name::new("code.file_opened");
    pub const RECEIPT_WORDS: &[Name] = &[FILE_OPENED, RESTORED, REGISTERED, CAPTURED, ARCHIVED, OPENED, WITHDRAWN, COMMITTED, ADVANCED, REVERTED, CONFLICT_RECORDED, RESOLVED];
}

/// The relations of the edges between symbols.
pub mod relations {
    use core_pack_api::base::register::Name;
    /// A definition names another in its body.
    pub const MENTIONS: Name = Name::new("code.mentions");
    /// Two definitions stand next to each other in one file.
    pub const ADJACENT: Name = Name::new("code.adjacent");
    /// The three lexical relations of a CommonJS file: a call, a reference, and a `require` of another file.
    pub const CALLS: Name = Name::new("code.calls");
    pub const REFS: Name = Name::new("code.refs");
    pub const IMPORTS: Name = Name::new("code.imports");
}

/// The purpose of a symbol's id: the repository, the path, the kind, the name and which of its namesakes it is.
pub const SYMBOL_ID: core_pack_api::base::fingerprint::Purpose = core_pack_api::base::fingerprint::Purpose::new("code.symbol.id");

/// The one effect its writes reach: the pack's rows change. Unguarded.
pub const EFFECT_ROWS: Name = Name::new("code.rows");

/// The port of the pack `artifacts` this pack fills for the kind `code.repository`, and the operation it fills.
pub mod leaned {
    use core_pack_api::base::register::Name;
    pub const ARTIFACTS_KIND: Name = Name::new("artifacts.kind");
    pub const ARTIFACTS_KIND_VERSIONS: Name = Name::new("artifacts.kind.versions");
    pub const FORM_ARTIFACT_ASKED: Name = Name::new("artifacts.form.artifact_asked");
    pub const FORM_VERSIONS: Name = Name::new("artifacts.form.versions");
}
