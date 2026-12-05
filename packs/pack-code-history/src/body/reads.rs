//! The reads: a tree and a file at a commit, the conflicts, a diff, a blame, the fold of a chain, a pointer, and
//! the entry that tells the pack `artifacts` the versions of a repository.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{BeliefState, ClaimBody, ClaimId, EdgeBody, EntityBody, EntityId, Filter, RecordBody, RecordId, TABLE_CLAIM, TABLE_EDGE, TABLE_ENTITY, claim_of_key, record_key};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{BlobHash, ByteRange, RowKey};
use core_pack_api::Answer;
use serde::{Deserialize, Serialize};

use super::{Act, Commit, answer, not_there, read};
use crate::code_locator::decoded_text;
use crate::commit_chain::{CommitLink, fold_chain};
use crate::conflict_claim::{ConflictResolution, OpenConflict};
use crate::forms::*;
use crate::rows::{id_text, tree_hash, unhex, version_bytes};
use crate::semantic_diff::{code_text_diff, semantic_code_diff};
use crate::unit_blame::{Units, blame_units};
use crate::{kinds, words};

impl Act<'_> {
    /// A stretch of one file content of a repository; `code.version_missing` where the vault does not hold it.
    pub(super) fn file_bytes(&self, repository: Id, hash: &[u8; 32], from: u64, len: u64) -> Result<Vec<u8>, Refusal> {
        let key = Self::blob_key(repository, hash);
        // CHOICE[CODEH-10]: bytes that are gone (never captured, or erased) are a missing version of that path.
        self.row(&key, &kinds::BLOB).ok_or_else(|| Refusal::new(words::VERSION_MISSING, "the bytes of that path at that commit are not in the vault"))?;
        if len == 0 { Ok(Vec::new()) } else { self.core.read_blob(self.view, &key, &BlobHash(*hash), ByteRange { from, len }) }
    }

    fn commit_named(&self, repository: Id, at: At) -> Result<Commit, Refusal> {
        let commit = match at {
            At::Commit(commit) => commit,
            At::Pointer(pointer) => self.pointer(repository, &pointer).ok_or_else(|| not_there("the pointer"))?.1.to,
        };
        self.commit(repository, commit)
    }

    fn commit_seen(&self, commit: &Commit) -> CommitSeen {
        let stored = &commit.stored;
        CommitSeen { commit: commit.id, kind: stored.kind, parent: stored.parent, reverted_to: stored.reverted_to, message: commit.message.clone(), writer: self.actor_shown(commit.row.stamp.who), written: commit.row.stamp.when, evidence: stored.evidence.clone(), tree_hash: stored.tree_hash, fold: stored.fold }
    }

    pub(super) fn read(&self, args: ReadArgs) -> Result<Answer, Refusal> {
        let (at, _) = self.in_repository(args.repository)?;
        match &args.what {
            ReadWhat::Conflicts => return answer(&ReadAnswer::Conflicts(at.conflicts(args.repository))),
            ReadWhat::Symbols { path } => return answer(&ReadAnswer::Symbols(at.symbols_seen(args.repository, path.as_deref()))),
            ReadWhat::Change { change } => return answer(&ReadAnswer::Change(at.change_seen(args.repository, *change)?)),
            _ => {}
        }
        let commit = at.commit_named(args.repository, args.at)?;
        if args.what == ReadWhat::Commit {
            return answer(&ReadAnswer::Commit(at.commit_seen(&commit)));
        }
        let (tree, unnamed) = at.tree_read(&commit.stored)?;
        // A path that matches no name of a tree whose entry lost its name may be that entry's: a missing version
        // (sentence 7, CHOICE[CODEH-10]). The erase took the name, so the erased path and a path never there are not
        // told apart, and the why names no erase: a probe learns neither a name nor that an erase happened.
        let no_path = || if unnamed { Refusal::new(words::VERSION_MISSING, "the path names no version that this commit's tree holds") } else { not_there("the path at that commit") };
        match args.what {
            ReadWhat::File { path, from, len } => match tree.get(&path).ok_or_else(no_path)? {
                TreePath::Bytes { hash, bytes: total, mode } => {
                    let (hash, total, mode) = (*hash, *total, *mode);
                    let bytes = at.file_bytes(args.repository, &hash, from.min(total), len.min(total.saturating_sub(from)))?;
                    answer(&ReadAnswer::File { commit: commit.id, hash, mode, total, bytes })
                }
                // The text the commit pinned, read again at its version; an erased operation of it: a missing version.
                TreePath::Document { file, version, mode } => {
                    let read = at.document_at(*file, Some(version)).ok_or_else(|| Refusal::new(words::VERSION_MISSING, "the file's document at the version that commit pinned is not there"))?;
                    answer(&text_answer(commit.id, &read.text, *mode, from, len))
                }
            },
            ReadWhat::Live { path } => match tree.get(&path).ok_or_else(no_path)? {
                TreePath::Document { file, mode, .. } => {
                    let read = at.document_at(*file, None).ok_or_else(|| not_there("the file's document"))?;
                    answer(&text_answer(commit.id, &read.text, *mode, 0, u64::MAX))
                }
                TreePath::Bytes { .. } => Err(Refusal::new(words::INVALID, "the path at that commit is bytes: only a file document is read as it stands")),
            },
            _ => answer(&ReadAnswer::Tree { commit: at.commit_seen(&commit), tree }),
        }
    }

    /// A change of this repository that the act is shown, live or withdrawn (archived): another repository's, or one
    /// out of reach, is not there.
    fn change_seen(&self, repository: Id, change: Id) -> Result<ChangeSeen, Refusal> {
        let key = record_key(RecordId(change));
        let archived = || self.core.memory().read_archived_row(self.view, &key).filter(|row| row.kind == kinds::CHANGE && row.place.is_inside(&self.place));
        let (row, withdrawn) = match self.row(&key, &kinds::CHANGE) {
            Some(row) => (row, false),
            None => (archived().ok_or_else(|| not_there("the change"))?, true),
        };
        let body = row.read::<RecordBody>().filter(|body| body.fields.get("repository") == Some(&id_text(repository))).ok_or_else(|| not_there("the change"))?;
        let base = body.fields.get("base").and_then(|base| unhex(base)).and_then(|base| Id::from_stored(&base)).ok_or_else(|| not_there("the change's base"))?;
        Ok(ChangeSeen { change, base, intent: body.text, withdrawn })
    }

    /// Every conflict claim about the repository that the act is shown, oldest first.
    fn conflicts(&self, repository: Id) -> Vec<ConflictSeen> {
        let of_my_kind = Filter { kinds: vec![kinds::CONFLICT], inside: Some(self.place), ..Filter::default() };
        let mut seen: Vec<(Moment, ConflictSeen)> = Vec::new();
        for row in self.core.memory().read_rows(self.view, &TABLE_CLAIM, &of_my_kind, 0) {
            let Some((ClaimId(conflict), claim)) = claim_of_key(&row.key).map(|(_, id)| id).zip(row.row.read::<ClaimBody>()) else { continue };
            let Some(value) = unhex(&claim.value).filter(|_| claim.subject == EntityId(repository)) else { continue };
            let read = OpenConflict::from_bytes(&value).map(ConflictClaim::Open).or_else(|_| ConflictResolution::from_bytes(&value).map(ConflictClaim::Resolved));
            if let Ok(claim_read) = read {
                seen.push((row.row.stamp.when, ConflictSeen { conflict, believed: claim.belief == BeliefState::Believed, claim: claim_read }));
            }
        }
        seen.sort_by_key(|(when, seen)| (*when, seen.conflict));
        seen.into_iter().map(|(_, seen)| seen).collect()
    }

    /// The symbols of the repository that the act is shown, each with the edges that leave it.
    fn symbols_seen(&self, repository: Id, path: Option<&str>) -> Vec<SymbolSeen> {
        let memory = self.core.memory();
        let rows = |kind: Name, table: Name| memory.read_rows(self.view, &table, &Filter { kinds: vec![kind], inside: Some(self.place), ..Filter::default() }, 0);
        let mut seen: BTreeMap<Id, SymbolSeen> = BTreeMap::new();
        for row in rows(kinds::SYMBOL, TABLE_ENTITY) {
            let Some((symbol, mut body)) = Id::from_stored(&row.key.key).zip(row.row.read::<EntityBody>()) else { continue };
            let mut field = |name: &str| body.fields.remove(name).unwrap_or_default();
            let (of, at, kind, lines) = (field("repository"), field("path"), field("kind"), field("lines"));
            if of == id_text(repository) && path.is_none_or(|only| only == at) {
                seen.insert(symbol, SymbolSeen { symbol, name: body.label, kind, path: at, lines, neighbours: Vec::new() });
            }
        }
        for edge in rows(kinds::EDGE, TABLE_EDGE).into_iter().filter_map(|row| row.row.read::<EdgeBody>()) {
            if let Some(from) = seen.get_mut(&edge.from.0) {
                from.neighbours.push(Neighbour { relation: edge.relation.as_str().to_owned(), symbol: edge.to.0 });
            }
        }
        let first_line = |symbol: &SymbolSeen| symbol.lines.split('-').next().and_then(|line| line.parse::<u32>().ok());
        let mut seen: Vec<SymbolSeen> = seen.into_values().collect();
        seen.iter_mut().for_each(|symbol| symbol.neighbours.sort_by(|a, b| (&a.relation, a.symbol).cmp(&(&b.relation, b.symbol))));
        seen.sort_by(|a, b| (&a.path, first_line(a), &a.name, a.symbol).cmp(&(&b.path, first_line(b), &b.name, b.symbol)));
        seen
    }

    /// The text of one file content, where the vault holds it, it is not past the ceiling and it decodes. The
    /// lengths are compared first (the one the tree names and the one the bytes' own row holds): no byte of a file
    /// past the ceiling is read, in the ingest, the diff and the blame.
    /// A file document is read at the version its tree pinned, and its text past the ceiling is not given.
    pub(super) fn text(&self, repository: Id, entry: Option<&TreePath>) -> Option<String> {
        let (hash, bytes) = match entry? {
            TreePath::Bytes { hash, bytes, .. } => (hash, bytes),
            TreePath::Document { file, version, .. } => {
                let read = self.document_at(*file, Some(version))?;
                return text_stretch(self.text_ceiling(), read.text.len() as u64, read.text.len() as u64).map(|_| read.text);
            }
        };
        let stored: u64 = self.row(&Self::blob_key(repository, hash), &kinds::BLOB)?.read()?;
        let whole = text_stretch(self.text_ceiling(), *bytes, stored)?;
        decoded_text(&self.file_bytes(repository, hash, 0, whole).ok()?).map(str::to_owned)
    }

    /// By unit of code between two recorded trees.
    pub(super) fn diff(&self, args: DiffArgs) -> Result<Answer, Refusal> {
        let (at, _) = self.in_repository(args.repository)?;
        let from = at.tree(&at.commit(args.repository, args.from)?.stored)?;
        let to = at.tree(&at.commit(args.repository, args.to)?.stored)?;
        let paths: BTreeSet<&String> = from.keys().chain(to.keys()).filter(|path| args.path.as_ref().is_none_or(|only| only == *path)).collect();
        let mut diffs = Vec::new();
        for path in paths {
            let (old, new) = (from.get(path), to.get(path));
            let change = match (old, new) {
                (Some(old), Some(new)) if old == new => continue,
                (Some(_), Some(_)) => PathChange::Changed,
                (None, _) => PathChange::Added,
                (_, None) => PathChange::Removed,
            };
            // A side that is absent is the empty text; a side that is no text or not in the vault gives no units.
            let side = |entry: Option<&TreePath>| if entry.is_none() { Some(String::new()) } else { at.text(args.repository, entry) };
            let (old_text, new_text) = (side(old), side(new));
            // The same file document pinned again at another version whose text is the same, at the same mode, did
            // not change; another file or another mode under one path did.
            let same_file = matches!((old, new), (Some(TreePath::Document { file: a, mode: m, .. }), Some(TreePath::Document { file: b, mode: n, .. })) if a == b && m == n);
            if same_file && old_text.is_some() && old_text == new_text {
                continue;
            }
            let units = old_text.zip(new_text).and_then(|(old, new)| code_text_diff(path, &old, &new).ok()).unwrap_or_default();
            diffs.push(PathDiff { path: path.clone(), change, units });
        }
        answer(&diffs)
    }

    /// The units of one file content, each with the hash of its text: the definitions the semantic change list
    /// names; a file that is no text, is not parsed or is not in the vault is one unit, named by its bytes' hash.
    fn units(&self, repository: Id, path: &str, entry: &TreePath) -> Units {
        let text = self.text(repository, Some(entry));
        // The one unit of a file not parsed: the bytes' hash; a document's text as read, or its pin where it is missing.
        let hash = match (entry, &text) {
            (TreePath::Bytes { hash, .. }, _) => *hash,
            (TreePath::Document { .. }, Some(text)) => BlobHash::of(text.as_bytes()).0,
            (TreePath::Document { file, version, .. }, None) => BlobHash::of(&[&file.to_stored()[..], &version_bytes(version)].concat()).0,
        };
        let parsed = text.and_then(|text| semantic_code_diff(path, "", &text).ok());
        let units: BTreeMap<String, [u8; 32]> = parsed.into_iter().flatten().filter_map(|change| Some((change.symbol, change.after?.content_hash))).collect();
        if units.is_empty() { BTreeMap::from([(WHOLE_FILE_UNIT.to_owned(), hash)]) } else { units }
    }

    /// By unit and by who and why, not by line: for each unit at a commit, the commit that last changed it, with
    /// who recorded that commit and its message. A unit that moved to another path is a removal and an addition.
    // NEED[G37]: by operation needs the file's document; a snapshot of bytes names no operation, and no
    // authorship is made up: the writer is the one who recorded the commit.
    pub(super) fn blame(&self, args: BlameArgs) -> Result<Answer, Refusal> {
        let (at, _) = self.in_repository(args.repository)?;
        let tip = at.commit(args.repository, args.at)?;
        let tree = at.tree(&tip.stored)?;
        let (ceiling, mut seen, mut next, mut too_long) = (at.chain_ceiling(), HashSet::from([tip.id]), tip.stored.parent, false);
        // The next older commit with its tree. A parent that is not there, one walked before or one whose tree is
        // gone ends the walk: what is known so far is answered. A walk past its ceiling is refused, below.
        let older = || {
            let id = next?;
            too_long = seen.len() >= ceiling;
            let commit = at.commit(args.repository, id).ok().filter(|_| !too_long && seen.insert(id))?;
            next = commit.stored.parent;
            Some((id, at.tree(&commit.stored).ok()?))
        };
        let followed = tree.iter().filter(|(path, _)| args.path.as_ref().is_none_or(|only| only == *path));
        let blamed = blame_units(tip.id, followed, older, |path, entry| at.units(args.repository, path, entry));
        if too_long {
            return Err(at.chain_too_long());
        }
        let mut commits: HashMap<Id, Commit> = HashMap::from([(tip.id, tip)]);
        let mut blames = Vec::new();
        for (path, unit, id) in blamed {
            if !commits.contains_key(&id) {
                commits.insert(id, at.commit(args.repository, id)?);
            }
            let commit = &commits[&id];
            blames.push(UnitBlame { path, unit, commit: id, writer: at.actor_shown(commit.row.stamp.who), written: commit.row.stamp.when, message: commit.message.clone() });
        }
        answer(&blames)
    }

    /// Every hash and fold of the chain under `head` computed again and compared with what is stored.
    pub(super) fn verify(&self, args: VerifyArgs) -> Result<Answer, Refusal> {
        let (at, _) = self.in_repository(args.repository)?;
        at.commit(args.repository, args.head)?;
        let differs = |what: String| Refusal::new(words::FOLD_DIFFERS, what);
        let (mut links, mut stored, mut stack, ceiling) = (HashMap::new(), HashMap::new(), vec![args.head], at.chain_ceiling());
        // An explicit stack, so that a long chain completes.
        while let Some(id) = stack.pop() {
            if links.contains_key(&id) {
                continue;
            }
            // A chain past the ceiling is not said to differ: it may fold. The word is the ceiling's own.
            if links.len() >= ceiling {
                return Err(at.chain_too_long());
            }
            // A commit that is gone is left out: the fold of the chain then says which link misses it.
            let Some(commit) = at.commit_of_any(id) else { continue };
            let again = tree_hash(&commit.message, &at.stored_tree(&commit.stored)?);
            if again != commit.stored.tree_hash {
                return Err(differs(format!("the tree of the commit {} does not hash to its stored hash", id.short())));
            }
            let link = &commit.stored;
            stack.extend(link.parent.into_iter().chain(link.reverted_to));
            stored.insert(id, link.fold);
            links.insert(id, CommitLink { repository: link.repository, kind: link.kind, tree_hash: again, receipt: Some(link.receipt), parent: link.parent, reverted_to: link.reverted_to });
        }
        let folds = fold_chain(args.head, &links, &stored).map_err(|refused| differs(format!("the chain does not fold: {refused:?}")))?;
        answer(&Verified { commits: folds.len() as u64, fold: folds[&args.head] })
    }

    /// Where a pointer stands; `None` where it names nothing or the act is not shown the repository.
    pub(super) fn pointer_read(&self, args: PointerReadArgs) -> Result<Answer, Refusal> {
        let seen = self.in_repository(args.repository).ok().and_then(|(at, _)| at.pointer(args.repository, &args.pointer)).map(|(_, seen)| seen);
        answer(&seen)
    }

    /// The filler's entry for `artifacts.kind.versions`: the versions of a repository are the commits under its
    /// head, the first the oldest; a version's hash is its tree's hash and its bytes the bytes of its files.
    pub(super) fn artifact_versions(&self, args: &[u8]) -> Result<Answer, Refusal> {
        let ArtifactAsked { artifact } = read(args)?;
        let repository = Id::from_stored(&artifact.key).filter(|id| Self::repository_key(*id) == artifact).ok_or_else(|| not_there("the repository"))?;
        let (at, _) = self.in_repository(repository)?;
        let name = at.row(&artifact, &kinds::REPOSITORY).and_then(|row| row.read::<EntityBody>()).ok_or_else(|| not_there("the repository"))?.label;
        let mut chain = Vec::new();
        let mut next = at.pointer(repository, POINTER_HEAD).map(|(_, seen)| seen.to);
        let (ceiling, mut walked) = (at.chain_ceiling(), HashSet::new());
        while let Some(commit) = next.and_then(|id| at.commit(repository, id).ok()) {
            // Versions are numbered from the oldest: a walk cut short would number them wrongly.
            if chain.len() >= ceiling {
                return Err(at.chain_too_long());
            }
            // With no ceiling the walk still ends: a commit met twice is a chain that does not fold.
            if !walked.insert(commit.id) {
                return Err(Refusal::new(words::FOLD_DIFFERS, "the chain under head names a commit twice"));
            }
            next = commit.stored.parent;
            chain.push(commit);
        }
        let (mut versions, mut lengths) = (Vec::new(), HashMap::new());
        for (number, commit) in chain.iter().rev().enumerate().map(|(index, commit)| (index as u64 + 1, commit)) {
            // A file document's length at a pin is read once for the whole chain: most pins stand over many commits.
            // A pin whose version is missing (an erased operation) has no length and adds nothing: the sum is the same
            // as with 0, and the form of `artifacts` has no mark for a version that is not whole (a line for the lead).
            // A refusal would leave every version of the repository unreadable after one erase.
            let mut length = |entry: &TreePath| match entry {
                TreePath::Bytes { bytes, .. } => Some(*bytes),
                TreePath::Document { file, version, .. } => *lengths.entry((*file, version.clone())).or_insert_with(|| at.document_at(*file, Some(version)).map(|read| read.text.len() as u64)),
            };
            // Every entry the tree row keeps, its name standing or taken: bytes keep their length after their erase
            // took the name, so a version of bytes is as long after the erase as before it. The read by name
            // still refuses a tree whose name does not read.
            at.tree(&commit.stored)?;
            let stored = at.stored_tree(&commit.stored)?;
            let bytes = stored.bytes.values().chain(stored.named.values()).filter_map(&mut length).sum();
            // The writer as code.read and code.blame name it: an erased author is not named (actor_shown).
            let writer = at.actor_shown(commit.row.stamp.who).unwrap_or_else(writer_withheld);
            versions.push(VersionSeen { number, hash: BlobHash(commit.stored.tree_hash), bytes, before: number.checked_sub(1).filter(|before| *before > 0), made_from: None, name: name.clone(), media_type: TREE_MEDIA_TYPE.to_owned(), archived: false, writer, written: commit.row.stamp.when });
        }
        answer(&versions)
    }
}

/// A stretch of a file document's text as `code.read` answers it: `len` bytes from `from`, cut at the text's end.
fn text_answer(commit: Id, text: &str, mode: u32, from: u64, len: u64) -> ReadAnswer {
    let total = text.len() as u64;
    let from = from.min(total);
    let to = from + len.min(total - from);
    ReadAnswer::File { commit, hash: BlobHash::of(text.as_bytes()).0, mode, total, bytes: text.as_bytes()[from as usize..to as usize].to_vec() }
}

/// The stretch of a file that is read as text: the whole of it, or `None`, and then no byte of it is read. `None`
/// where the length its tree names or the length its own row holds is past the ceiling (0: no ceiling), or where
/// the two differ (a tree that names another length names other bytes).
pub fn text_stretch(ceiling: u64, named: u64, stored: u64) -> Option<u64> {
    (named == stored && (ceiling == 0 || stored <= ceiling)).then_some(stored)
}

/// The writer a version names where the act is not shown its recorder (an erased author): an id made from this
/// purpose alone, which names no person. The form of `artifacts` holds a writer, not an optional one.
pub fn writer_withheld() -> Id {
    Id::of(WRITER_WITHHELD, &[])
}

const WRITER_WITHHELD: core_pack_api::base::fingerprint::Purpose = core_pack_api::base::fingerprint::Purpose::new("code.writer.withheld");

/// The one unit of a file the grammar does not read (the semantic change list's name for it).
pub const WHOLE_FILE_UNIT: &str = "file";

/// The media type of a version that is a tree of files.
pub const TREE_MEDIA_TYPE: &str = "inode/directory";

// NAMES[artifacts]: the request and the answer of `artifacts.kind.versions`, copied from that pack's published
// names (this crate cannot name its crate); a test compares one request and one answer byte for byte.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactAsked {
    pub artifact: RowKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionAsked {
    pub artifact: RowKey,
    pub version: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionSeen {
    pub number: u64,
    pub hash: BlobHash,
    pub bytes: u64,
    pub before: Option<u64>,
    pub made_from: Option<VersionAsked>,
    pub name: String,
    pub media_type: String,
    pub archived: bool,
    pub writer: Id,
    pub written: Moment,
}
