//! The reads: a tree and a file at a commit, the conflicts, a diff, a blame, the fold of a chain, a pointer, and
//! the entry that tells the pack `artifacts` the versions of a repository.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{BeliefState, ClaimBody, ClaimId, EdgeBody, EntityBody, EntityId, Filter, TABLE_CLAIM, TABLE_EDGE, TABLE_ENTITY, claim_of_key};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{BlobHash, ByteRange, RowKey};
use core_pack_api::Answer;
use serde::{Deserialize, Serialize};

use super::writes::PARSED_FILE_CEILING;
use super::{Act, CHAIN_CEILING, Commit, answer, not_there, read};
use crate::code_locator::decoded_text;
use crate::commit_chain::{CommitLink, fold_chain};
use crate::conflict_claim::{ConflictResolution, OpenConflict};
use crate::forms::*;
use crate::rows::{id_text, tree_hash, unhex};
use crate::semantic_diff::{code_text_diff, semantic_code_diff};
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

    fn commit_seen(commit: &Commit) -> CommitSeen {
        let stored = &commit.stored;
        CommitSeen { commit: commit.id, kind: stored.kind, parent: stored.parent, reverted_to: stored.reverted_to, message: commit.message.clone(), writer: commit.row.stamp.who, written: commit.row.stamp.when, evidence: stored.evidence.clone(), tree_hash: stored.tree_hash, fold: stored.fold }
    }

    pub(super) fn read(&self, args: ReadArgs) -> Result<Answer, Refusal> {
        let (at, _) = self.in_repository(args.repository)?;
        match &args.what {
            ReadWhat::Conflicts => return answer(&ReadAnswer::Conflicts(at.conflicts(args.repository))),
            ReadWhat::Symbols { path } => return answer(&ReadAnswer::Symbols(at.symbols_seen(args.repository, path.as_deref()))),
            _ => {}
        }
        let commit = at.commit_named(args.repository, args.at)?;
        let tree = at.tree(&commit.stored)?;
        match args.what {
            ReadWhat::File { path, from, len } => {
                // NEED[G37]: a path that is a document is read at the version the commit names, through its handle.
                let TreePath::Bytes { hash, bytes: total, mode } = *tree.get(&path).ok_or_else(|| not_there("the path at that commit"))?;
                let bytes = at.file_bytes(args.repository, &hash, from.min(total), len.min(total.saturating_sub(from)))?;
                answer(&ReadAnswer::File { commit: commit.id, hash, mode, total, bytes })
            }
            _ => answer(&ReadAnswer::Tree { commit: Self::commit_seen(&commit), tree }),
        }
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

    /// The text of one file content, where the vault holds it, it is not past the ceiling and it decodes.
    pub(super) fn text(&self, repository: Id, entry: Option<&TreePath>) -> Option<String> {
        let TreePath::Bytes { hash, bytes, .. } = entry?;
        let held = self.file_bytes(repository, hash, 0, *bytes).ok().filter(|_| *bytes <= PARSED_FILE_CEILING)?;
        decoded_text(&held).map(str::to_owned)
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
            let units = side(old).zip(side(new)).and_then(|(old, new)| code_text_diff(path, &old, &new).ok()).unwrap_or_default();
            diffs.push(PathDiff { path: path.clone(), change, units });
        }
        answer(&diffs)
    }

    /// The units of one file content, each with the hash of its text: the definitions the semantic change list
    /// names; a file that is no text, is not parsed or is not in the vault is one unit, named by its bytes' hash.
    fn units(&self, repository: Id, path: &str, entry: &TreePath) -> BTreeMap<String, [u8; 32]> {
        let TreePath::Bytes { hash, .. } = entry;
        let parsed = self.text(repository, Some(entry)).and_then(|text| semantic_code_diff(path, "", &text).ok());
        let units: BTreeMap<String, [u8; 32]> = parsed.into_iter().flatten().filter_map(|change| Some((change.symbol, change.after?.content_hash))).collect();
        if units.is_empty() { BTreeMap::from([(WHOLE_FILE_UNIT.to_owned(), *hash)]) } else { units }
    }

    /// By unit and by who and why, not by line: for each unit at a commit, the commit that last changed it, with
    /// who recorded that commit and its message. A unit that moved to another path is a removal and an addition.
    // NEED[G37]: by operation needs the file's document; a snapshot of bytes names no operation, and no
    // authorship is made up: the writer is the one who recorded the commit.
    pub(super) fn blame(&self, args: BlameArgs) -> Result<Answer, Refusal> {
        let (at, _) = self.in_repository(args.repository)?;
        let tip = at.commit(args.repository, args.at)?;
        let tree = at.tree(&tip.stored)?;
        // Each unit that is still followed, with the hash of its text at `at`, and the last commit that holds it so.
        let mut open: BTreeMap<(&String, String), [u8; 32]> = BTreeMap::new();
        for (path, entry) in tree.iter().filter(|(path, _)| args.path.as_ref().is_none_or(|only| only == *path)) {
            open.extend(at.units(args.repository, path, entry).into_iter().map(|(unit, hash)| ((path, unit), hash)));
        }
        let mut last: BTreeMap<(&String, String), Id> = open.keys().map(|unit| (unit.clone(), tip.id)).collect();
        let mut commits: HashMap<Id, Commit> = HashMap::new();
        let mut next = tip.stored.parent;
        commits.insert(tip.id, tip);
        while let Some(commit) = next.filter(|_| !open.is_empty() && commits.len() < CHAIN_CEILING).and_then(|id| at.commit(args.repository, id).ok()) {
            // An ancestor whose tree is gone ends the walk: what is known so far is answered.
            let Ok(older) = at.tree(&commit.stored) else { break };
            let paths: BTreeSet<&String> = open.keys().map(|(path, _)| *path).collect();
            for path in paths {
                // The same bytes hold the same units; other bytes are read for the units they hold; no file, none.
                let held = match older.get(path) {
                    Some(entry) if Some(entry) == tree.get(path) => continue,
                    Some(entry) => at.units(args.repository, path, entry),
                    None => BTreeMap::new(),
                };
                open.retain(|(of, unit), hash| *of != path || held.get(unit) == Some(hash));
            }
            last.extend(open.keys().map(|unit| (unit.clone(), commit.id)));
            next = commit.stored.parent.filter(|parent| !commits.contains_key(parent));
            commits.insert(commit.id, commit);
        }
        let blames: Vec<UnitBlame> = last.into_iter().map(|((path, unit), id)| (path, unit, &commits[&id])).map(|(path, unit, commit)| UnitBlame { path: path.clone(), unit, commit: commit.id, writer: commit.row.stamp.who, written: commit.row.stamp.when, message: commit.message.clone() }).collect();
        answer(&blames)
    }

    /// Every hash and fold of the chain under `head` computed again and compared with what is stored.
    pub(super) fn verify(&self, args: VerifyArgs) -> Result<Answer, Refusal> {
        let (at, _) = self.in_repository(args.repository)?;
        at.commit(args.repository, args.head)?;
        let differs = |what: String| Refusal::new(words::FOLD_DIFFERS, what);
        let (mut links, mut stored, mut stack) = (HashMap::new(), HashMap::new(), vec![args.head]);
        // An explicit stack, so that a long chain completes.
        while let Some(id) = stack.pop() {
            if links.contains_key(&id) || links.len() >= CHAIN_CEILING {
                continue;
            }
            // A commit that is gone is left out: the fold of the chain then says which link misses it.
            let Some(commit) = at.commit_of_any(id) else { continue };
            let again = tree_hash(&commit.message, &at.tree(&commit.stored)?);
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
        while let Some(commit) = next.filter(|_| chain.len() < CHAIN_CEILING).and_then(|id| at.commit(repository, id).ok()) {
            next = commit.stored.parent;
            chain.push(commit);
        }
        let mut versions = Vec::new();
        for (number, commit) in chain.iter().rev().enumerate().map(|(index, commit)| (index as u64 + 1, commit)) {
            let bytes = at.tree(&commit.stored)?.values().map(|TreePath::Bytes { bytes, .. }| *bytes).sum();
            versions.push(VersionSeen { number, hash: BlobHash(commit.stored.tree_hash), bytes, before: number.checked_sub(1).filter(|before| *before > 0), made_from: None, name: name.clone(), media_type: TREE_MEDIA_TYPE.to_owned(), archived: false, writer: commit.row.stamp.who, written: commit.row.stamp.when });
        }
        answer(&versions)
    }
}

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
