//! The writes: a repository, a commit with its tree, a revert, a pointer's move, a change, a conflict, a capture.

use std::collections::{BTreeMap, BTreeSet};

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{ClaimBody, ClaimId, EntityBody, EntityId, Filter, NewClaim, NewEdge, NewEntity, NewRecord, RecordId, Source, Stake, TABLE_EDGE, TABLE_ENTITY, claim_key, edge_key, record_key};
use core_pack_api::rows::scope::{Place, Window, level};
use core_pack_api::rows::store::{Batch, BlobHash, Draft, Expected, RowKey};
use core_pack_api::{Answer, HeardChanges};

use super::{Act, Commit, done, invalid, not_there};
use crate::commit_chain::{CommitKind, commit_fold};
use crate::conflict_claim::{ConflictResolution, OpenConflict, check_branch_label};
use crate::file_mode::validate_code_file_mode;
use crate::forms::*;
use crate::repository_path::{check_repository_path, check_text_field};
use crate::rows::{CommitStored, check_tree, hex, id_text, manifest, tree_hash, unhex};
use crate::cjs_symbols::{CjsRelationKind, import_pairs, is_cjs_source_path, parse_cjs_file};
use crate::rust_symbols::{ADJACENT_EDGE_WEIGHT, DefinitionsByName, MENTIONS_EDGE_WEIGHT, adjacent_definition_pairs, is_rust_source_path, parse_rust_definitions};
use crate::{SYMBOL_ID, keys, kinds, relations, words};

/// The longest name of a repository and the longest text that says where it is or came from (old
/// `MAX_REPO_REF_BYTES` and the path bound): bounds of the forms' decoders.
const NAME_MAX_BYTES: usize = 1_024;
const PLACE_TEXT_MAX_BYTES: usize = 4_096;
/// The weight of a lexical relation of a CommonJS file (a call, a reference, an import): a fact of the source.
const LEXICAL_EDGE_WEIGHT: f32 = 1.0;
/// The symbols a place holds, by the text of the repository's id each names: its row's key and its id.
type SymbolsStood = BTreeMap<String, Vec<(RowKey, Id)>>;

impl Act<'_> {
    pub(super) fn register(&self, args: RegisterArgs) -> Result<Answer, Refusal> {
        check_text_field(&args.name, NAME_MAX_BYTES, "a repository's name is 1 to 1,024 bytes").map_err(invalid)?;
        let mut fields = BTreeMap::new();
        match &args.kept {
            Kept::InVault => fields.insert("kept".to_owned(), "vault".to_owned()),
            Kept::ByPointer { folder } => {
                check_text_field(folder, PLACE_TEXT_MAX_BYTES, "the folder outside is 1 to 4,096 bytes").map_err(invalid)?;
                fields.insert("folder".to_owned(), folder.clone());
                // Data with no copy: the row says that the bytes are in a folder outside the vault.
                fields.insert("kept".to_owned(), "pointer".to_owned())
            }
        };
        if !args.came_from.is_empty() {
            check_text_field(&args.came_from, PLACE_TEXT_MAX_BYTES, "where it came from is at most 4,096 bytes").map_err(invalid)?;
            fields.insert("came_from".to_owned(), args.came_from);
        }
        let new = NewEntity { origin: self.cx.act.to_stored().to_vec(), place: self.place, label: args.name, fields, level: level::PRIVATE, document: None, source: Source::UserStated, written_from: Vec::new() };
        let (EntityId(repository), batch) = self.core.memory().put_entity(self.view, self.kind(&kinds::REPOSITORY), &self.writer(), new)?;
        done(&RepositoryNamed { repository }, batch, words::REGISTERED)
    }

    /// The archive of a repository (nothing is deleted), and its restore.
    pub(super) fn archive(&self, named: RepositoryNamed, archive: bool) -> Result<Answer, Refusal> {
        let key = Self::repository_key(named.repository);
        if archive {
            self.repository(named.repository)?;
            done(&named, self.core.memory().archive(self.view, &self.writer(), &key)?, words::ARCHIVED)
        } else {
            // The archived row is checked as the archive checks the live one: a repository inside the act's place.
            let archived = self.core.memory().read_archived_row(self.view, &key).filter(|row| row.kind == kinds::REPOSITORY && row.place.is_inside(&self.place));
            archived.ok_or_else(|| not_there("the archived repository"))?;
            done(&named, self.core.memory().restore(self.view, &self.writer(), &key)?, words::RESTORED)
        }
    }

    /// The row of one file content and its bytes, unless the vault already holds them for this repository.
    fn keep_bytes(&self, repository: Id, bytes: &[u8], kept: &mut BTreeSet<[u8; 32]>, batch: Batch) -> Result<(BlobHash, Batch), Refusal> {
        let hash = BlobHash::of(bytes);
        let key = Self::blob_key(repository, &hash.0);
        if !kept.insert(hash.0) || self.row(&key, &kinds::BLOB).is_some() {
            return Ok((hash, batch));
        }
        let staged = self.core.stage_blob(bytes)?;
        Ok((hash, batch.put(Draft::of(key.clone(), kinds::BLOB, self.place, &(bytes.len() as u64))).use_blob(key, staged)))
    }

    /// The tree a caller handed in, checked, with the rows of the bytes it brought.
    fn tree_handed(&self, repository: Id, handed: TreeHanded) -> Result<(TreeMap, Batch), Refusal> {
        let (mut tree, mut batch, mut kept) = (TreeMap::new(), Batch::new(), BTreeSet::new());
        match handed {
            TreeHanded::Hashes(hashes) => tree = hashes,
            TreeHanded::Files(files) => {
                for file in files {
                    check_repository_path(&file.path).map_err(invalid)?;
                    validate_code_file_mode(file.mode).map_err(invalid)?;
                    let (hash, with) = self.keep_bytes(repository, &file.bytes, &mut kept, batch)?;
                    batch = with;
                    if tree.insert(file.path, TreePath::Bytes { hash: hash.0, bytes: file.bytes.len() as u64, mode: file.mode }).is_some() {
                        return Err(Refusal::new(words::INVALID, "a tree names a path once"));
                    }
                }
            }
        }
        check_tree(&tree).map_err(invalid)?;
        Ok((tree, batch))
    }

    /// The commit's Record and, for a new tree, its snapshot Records, in one batch.
    fn put_commit(&self, repository: &RowKey, message: String, mut stored: CommitStored, tree: Option<&TreeMap>, mut batch: Batch) -> Result<(Id, Batch), Refusal> {
        let (memory, writer) = (self.core.memory(), self.writer());
        let act = self.cx.act.to_stored();
        let record = |text: String, fields: BTreeMap<String, String>, origin: Vec<u8>| NewRecord { place: self.place, text, fields, source: Source::UserStated, level: level::PRIVATE, written_from: vec![repository.clone()], origin };
        if let Some(tree) = tree {
            // The key's value is the size of one part: a larger tree is kept in more Records and is not refused.
            let part = self.cx.settings.get(&keys::SNAPSHOT_FILES).and_then(Value::as_int).unwrap_or(keys::SNAPSHOT_FILES_DEFAULT).max(1) as usize;
            let paths: Vec<_> = tree.iter().collect();
            for (number, paths) in paths.chunks(part).enumerate() {
                let fields = BTreeMap::from([("repository".to_owned(), id_text(stored.repository))]);
                let origin = [&act[..], b"/tree/", &(number as u64).to_le_bytes()].concat();
                let (RecordId(snapshot), with) = memory.put_record(self.view, self.kind(&kinds::SNAPSHOT), &writer, record(manifest(paths.iter().copied()), fields, origin))?;
                stored.snapshots.push(snapshot);
                batch = batch.and(with);
            }
        }
        let (RecordId(commit), with) = memory.put_record(self.view, self.kind(&kinds::COMMIT), &writer, record(message, stored.to_fields(), act.to_vec()))?;
        Ok((commit, batch.and(with)))
    }

    pub(super) fn commit_record(&self, args: CommitRecordArgs) -> Result<Answer, Refusal> {
        let (at, repository) = self.in_repository(args.repository)?;
        let parent = args.parent.map(|parent| at.commit(args.repository, parent)).transpose()?;
        let (tree, batch) = at.tree_handed(args.repository, args.tree)?;
        let tree_hash = tree_hash(&args.message, &tree);
        let fold = commit_fold(CommitKind::Commit, &tree_hash, Some(at.cx.act), parent.as_ref().map(|parent| parent.stored.fold), None);
        let stored = CommitStored { repository: args.repository, kind: CommitKind::Commit, parent: args.parent, reverted_to: None, snapshots: Vec::new(), tree_hash, fold, receipt: at.cx.act, evidence: args.evidence };
        let (commit, batch) = at.put_commit(&repository, args.message, stored, Some(&tree), batch)?;
        done(&CommitRecorded { commit }, batch, words::COMMITTED)
    }

    /// A revert adds a commit; every commit stays.
    pub(super) fn revert(&self, args: RevertArgs) -> Result<Answer, Refusal> {
        let (at, repository) = self.in_repository(args.repository)?;
        let parent = at.commit(args.repository, args.parent)?;
        let to = at.commit(args.repository, args.to)?;
        // The old rule: a revert names its parent or an ancestor of it.
        let (mut walk, mut steps, ceiling) = (Some(parent.id), 0, at.chain_ceiling());
        while let Some(commit) = walk.filter(|commit| *commit != to.id) {
            steps += 1;
            // A walk cut short does not say "no ancestor": the word is the ceiling's own.
            if steps > ceiling {
                return Err(at.chain_too_long());
            }
            walk = at.commit_of_any(commit).and_then(|commit| commit.stored.parent);
        }
        if walk.is_none() {
            return Err(Refusal::new(words::INVALID, "a revert names its parent or an ancestor of it"));
        }
        let message = format!("revert to {}", to.id.to_hex());
        let tree_hash = tree_hash(&message, &at.tree(&to.stored)?);
        let fold = commit_fold(CommitKind::Revert, &tree_hash, Some(at.cx.act), Some(parent.stored.fold), Some(to.stored.fold));
        // The tree is the older commit's own: the same snapshot Records, no second copy.
        let stored = CommitStored { repository: args.repository, kind: CommitKind::Revert, parent: Some(parent.id), reverted_to: Some(to.id), snapshots: to.stored.snapshots.clone(), tree_hash, fold, receipt: at.cx.act, evidence: Vec::new() };
        let (commit, batch) = at.put_commit(&repository, message, stored, None, Batch::new())?;
        done(&CommitRecorded { commit }, batch, words::REVERTED)
    }

    /// One link of the chain computed again: the commit's tree hash from its snapshot, its fold from its parent's.
    fn link_folds(&self, commit: &Commit) -> Result<(), Refusal> {
        let differs = |what: &str| Refusal::new(words::FOLD_DIFFERS, format!("{what} of the commit {} differs from the stored one", commit.id.short()));
        if tree_hash(&commit.message, &self.tree(&commit.stored)?) != commit.stored.tree_hash {
            return Err(differs("the tree's hash"));
        }
        // A link whose other end is not there (or is another repository's) does not fold.
        let fold_of = |link: Option<Id>| link.map(|id| self.commit(commit.stored.repository, id).map(|commit| commit.stored.fold).map_err(|_| differs("a link"))).transpose();
        let fold = commit_fold(commit.stored.kind, &commit.stored.tree_hash, Some(commit.stored.receipt), fold_of(commit.stored.parent)?, fold_of(commit.stored.reverted_to)?);
        if fold != commit.stored.fold { Err(differs("the fold")) } else { Ok(()) }
    }

    /// The old rule: only a commit whose chain folds is advanced to. Every link from `to` back to the commit the
    /// pointer stands on now is computed again (that commit was advanced to under this same rule); a first
    /// advance, or one to a commit that is no descendant of it, folds back to the root. What it does not see: a
    /// row changed below the commit the pointer stands on (`code.verify` folds the whole chain and finds it).
    fn chain_folds(&self, to: Commit, stands: Option<Id>) -> Result<(), Refusal> {
        let (ceiling, repository, mut links, mut next) = (self.chain_ceiling(), to.stored.repository, 0, Some(to));
        while let Some(commit) = next.filter(|commit| Some(commit.id) != stands) {
            if links >= ceiling {
                return Err(self.chain_too_long());
            }
            links += 1;
            self.link_folds(&commit)?;
            // The parent was read by the link's fold: a parent that is not there has refused above.
            next = commit.stored.parent.map(|parent| self.commit(repository, parent)).transpose()?;
        }
        Ok(())
    }

    pub(super) fn pointer_advance(&self, args: PointerAdvanceArgs) -> Result<Answer, Refusal> {
        let (at, _) = self.in_repository(args.repository)?;
        if args.pointer != POINTER_HEAD && args.pointer != POINTER_GREEN {
            check_branch_label(&args.pointer).map_err(invalid)?;
        }
        let to = at.commit(args.repository, args.to)?;
        let key = Self::pointer_key(args.repository, &args.pointer);
        let stands = at.pointer(args.repository, &args.pointer);
        let from = stands.as_ref().map(|(_, seen)| seen.to);
        // Only a commit whose chain folds is advanced to.
        at.chain_folds(to, from)?;
        if from != args.expected {
            return Err(Refusal::new(words::POINTER_MOVED, "the pointer does not name the expected commit"));
        }
        let seen = PointerSeen { to: args.to, from, moves: stands.as_ref().map_or(0, |(_, seen)| seen.moves) + 1 };
        // One writer: the move lands only on the row it read.
        let expected = stands.map_or(Expected::Absent, |(row, _)| Expected::Version(row.version()));
        let draft = Draft::in_form(key.clone(), kinds::POINTER, at.place, &seen).map_err(|_| Refusal::new(words::INVALID, "the pointer's row does not encode"))?;
        done(&PointerAdvanced { to: args.to, from }, Batch::new().expect(key, expected).put(draft), words::ADVANCED)
    }

    pub(super) fn change_open(&self, args: ChangeOpenArgs) -> Result<Answer, Refusal> {
        let (at, repository) = self.in_repository(args.repository)?;
        at.commit(args.repository, args.base)?;
        let fields = BTreeMap::from([("repository".to_owned(), id_text(args.repository)), ("base".to_owned(), id_text(args.base))]);
        let new = NewRecord { place: at.place, text: args.intent, fields, source: Source::UserStated, level: level::PRIVATE, written_from: vec![repository], origin: at.cx.act.to_stored().to_vec() };
        let (RecordId(change), batch) = at.core.memory().put_record(at.view, at.kind(&kinds::CHANGE), &at.writer(), new)?;
        done(&ChangeNamed { change }, batch, words::OPENED)
    }

    /// A withdrawn change is archived: nothing that gave way is dropped.
    pub(super) fn change_withdraw(&self, named: ChangeNamed) -> Result<Answer, Refusal> {
        self.record(named.change, &kinds::CHANGE).ok_or_else(|| not_there("the change"))?;
        done(&named, self.core.memory().archive(self.view, &self.writer(), &record_key(RecordId(named.change)))?, words::WITHDRAWN)
    }

    fn conflict_claim(&self, repository: Id, value: Vec<u8>, written_from: Vec<RowKey>) -> NewClaim {
        NewClaim { subject: EntityId(repository), predicate: kinds::CONFLICT, value: hex(&value), holds: Window::ALWAYS, place: self.place, source: Source::UserStated, stake: Stake::Ordinary, level: level::PRIVATE, written_from, origin: self.cx.act.to_stored().to_vec() }
    }

    /// A conflict is data: a Claim about the repository over the evidence the caller is shown.
    pub(super) fn conflict_record(&self, args: ConflictRecordArgs) -> Result<Answer, Refusal> {
        let (at, _) = self.in_repository(args.repository)?;
        let open = OpenConflict::new(id_text(args.repository), args.branch, args.trees, args.paths, args.proposals).map_err(invalid)?;
        let new = at.conflict_claim(args.repository, open.to_bytes(), args.evidence);
        let (ClaimId(conflict), batch) = at.core.memory().state_claim(at.view, at.kind(&kinds::CONFLICT), &at.writer(), new)?;
        done(&ConflictNamed { conflict }, batch, words::CONFLICT_RECORDED)
    }

    /// A resolution is a newer claim that names the chosen tree; the open one stays readable.
    pub(super) fn conflict_resolve(&self, args: ConflictResolveArgs) -> Result<Answer, Refusal> {
        let (at, _) = self.in_repository(args.repository)?;
        let key = claim_key(EntityId(args.repository), ClaimId(args.conflict));
        let claim = at.core.memory().read_row(at.view, &key).and_then(|row| row.read::<ClaimBody>());
        let open = claim.and_then(|claim| OpenConflict::from_bytes(&unhex(&claim.value)?).ok()).ok_or_else(|| not_there("the open conflict"))?;
        let resolution = ConflictResolution::new(open.repository(), open.branch(), args.conflict, args.resolved_tree, args.paths).map_err(invalid)?;
        let new = at.conflict_claim(args.repository, resolution.to_bytes(), Vec::new());
        let (ClaimId(conflict), batch) = at.core.supersede_own_claim(at.view, at.kind(&kinds::CONFLICT), &at.writer(), &key, new)?;
        done(&ConflictNamed { conflict }, batch, words::RESOLVED)
    }

    /// The guard before "data with no copy": the bytes of a tree kept by pointer are copied into the vault.
    pub(super) fn capture(&self, args: CaptureArgs) -> Result<Answer, Refusal> {
        let (at, _) = self.in_repository(args.repository)?;
        let tree = at.tree(&at.commit(args.repository, args.commit)?.stored)?;
        let (mut batch, mut kept, mut files) = (Batch::new(), BTreeSet::new(), 0);
        for file in &args.files {
            let hash = BlobHash::of(&file.bytes).0;
            if tree.get(&file.path).is_none_or(|TreePath::Bytes { hash: named, .. }| *named != hash) {
                return Err(Refusal::new(words::INVALID, "a captured file's bytes are not the bytes the commit's tree names for its path"));
            }
            let before = kept.len();
            batch = at.keep_bytes(args.repository, &file.bytes, &mut kept, batch)?.1;
            files += (kept.len() - before) as u64;
        }
        let left_outside = tree.values().filter(|TreePath::Bytes { hash, .. }| !kept.contains(hash) && at.row(&Self::blob_key(args.repository, hash), &kinds::BLOB).is_none()).count() as u64;
        done(&Captured { commit: args.commit, files, left_outside }, batch, words::CAPTURED)
    }

    /// The entry that hears a pointer's move. For the green pointer of a repository it reads the files that
    /// changed since the commit it last read and keeps what it found, once for the commit green names now.
    // CHOICE[CODEH-8]: the job and its verb are this one entry.
    // NEED[G37]: a symbol's span as a cursor on its file's document, and an id that follows a renamed file.
    pub(super) fn ingest(&self, input: &[u8]) -> Result<Answer, Refusal> {
        let heard = HeardChanges::read(input)?;
        let (mut batch, mut seen, mut ran) = (Batch::new(), BTreeSet::new(), 0u64);
        // The symbols of each place the stretch reaches, read ONCE for the stretch however many repositories moved.
        let mut stood: Vec<(Place, SymbolsStood)> = Vec::new();
        // A pointer's key is the repository's stored id (33 bytes), `/`, and its name: a branch `x/green` is not green.
        for change in heard.changes.iter().filter(|change| change.kind == kinds::POINTER && change.key.key.get(33..) == Some(b"/green".as_slice())) {
            let Some(repository) = change.key.key.get(..33).and_then(Id::from_stored).filter(|_| seen.insert(change.key.clone())) else { continue };
            // The row as it stands now: a late run runs once, at the newest. A row that is gone is not read.
            let Some(row) = self.view.get(&change.key) else { continue };
            let at = Act { decl: self.decl, cx: self.cx, view: self.view, core: self.core, place: row.place };
            // A repository this act is not shown (archived, or gone) is skipped: nothing of the stretch is refused.
            let Some((_, green)) = at.pointer(repository, POINTER_GREEN).filter(|_| at.repository(repository).is_ok()) else { continue };
            let key = RowKey::new(kinds::INGEST, [&repository.to_stored()[..], b"/ingest"].concat());
            let before = at.row(&key, &kinds::INGEST).and_then(|row| row.read_in_form::<Ingested>().ok());
            if before.is_some_and(|before| before.commit == green.to) {
                continue;
            }
            let Ok(tree) = at.commit(repository, green.to).and_then(|commit| at.tree(&commit.stored)) else { continue };
            let older = before.and_then(|before| at.commit(repository, before.commit).and_then(|commit| at.tree(&commit.stored)).ok()).unwrap_or_default();
            let changed: Vec<&String> = tree.iter().filter(|(path, entry)| older.get(*path) != Some(entry)).map(|(path, _)| path).chain(older.keys().filter(|path| !tree.contains_key(*path))).collect();
            // The symbols are made again only when a file the grammar reads changed, came or went.
            let symbols = match before {
                Some(before) if !changed.iter().any(|path| is_rust_source_path(path) || is_cjs_source_path(path)) => before.symbols,
                _ => {
                    // One refusal would stop the whole stretch for every repository: this one is left as it was.
                    let place = stood.iter().position(|(place, _)| *place == row.place).unwrap_or_else(|| {
                        stood.push((row.place, at.symbols_stood()));
                        stood.len() - 1
                    });
                    let of_repository = stood[place].1.get(&id_text(repository)).map_or(&[][..], Vec::as_slice);
                    let Ok((symbols, with)) = at.symbols(repository, &tree, of_repository) else { continue };
                    batch = batch.and(with);
                    symbols
                }
            };
            let files = changed.len() as u64;
            let kept = Ingested { commit: green.to, runs: before.map_or(0, |before| before.runs) + 1, files, symbols };
            let draft = Draft::in_form(key, kinds::INGEST, row.place, &kept).map_err(|_| Refusal::new(words::INVALID, "the ingest's row does not encode"))?;
            batch = batch.put(draft);
            ran += 1;
        }
        Ok(Answer { output: postcard::to_allocvec(&ran).expect("plain data"), batch, ..Answer::default() })
    }

    /// The symbols of a tree and their edges, made again in ONE batch: an Entity for each Rust definition and each
    /// CommonJS declaration of the files the vault holds, an edge of Memory's graph for each relation between
    /// two of them, and the delete of every symbol and edge of the repository that the tree no longer gives.
    fn symbols(&self, repository: Id, tree: &TreeMap, stood: &[(RowKey, Id)]) -> Result<(u64, Batch), Refusal> {
        let mut batch = Batch::new();
        let (memory, writer, source) = (self.core.memory(), self.writer(), Self::repository_key(repository));
        // Every unit in the global order (files by path, each in the order of its walk): where it stands, its
        // kind, its name, which of its namesakes it is, and its lines. An edge names two of them by their index.
        let mut units: Vec<(&String, &'static str, String, u32, (u32, u32))> = Vec::new();
        let mut related: Vec<(usize, usize, Name, f32)> = Vec::new();
        let (mut rust, mut cjs, mut cjs_first) = (Vec::new(), Vec::new(), Vec::new());
        for (path, entry) in tree {
            let first = units.len();
            if is_rust_source_path(path) {
                let Some(found) = self.text(repository, Some(entry)).and_then(|text| parse_rust_definitions(path, &text).ok()) else { continue };
                related.extend(adjacent_definition_pairs(&found).into_iter().map(|(from, to)| (first + from, first + to, relations::ADJACENT, ADJACENT_EDGE_WEIGHT)));
                units.extend(found.iter().map(|definition| (path, definition.kind, definition.name.clone(), definition.ordinal, (definition.start_line, definition.end_line))));
                rust.extend(found.into_iter().enumerate().map(|(index, definition)| (first + index, definition)));
            } else if is_cjs_source_path(path) {
                let Some(file) = self.text(repository, Some(entry)).and_then(|text| parse_cjs_file(path, &text).ok().flatten()) else { continue };
                let relation = |kind| match kind {
                    CjsRelationKind::Calls => relations::CALLS,
                    CjsRelationKind::Refs => relations::REFS,
                    CjsRelationKind::Imports => relations::IMPORTS,
                };
                related.extend(file.relations.iter().map(|(owner, kind, target)| (first + owner, first + target, relation(*kind), LEXICAL_EDGE_WEIGHT)));
                units.extend(file.symbols.iter().map(|symbol| (path, symbol.kind, symbol.name.clone(), symbol.ordinal, (symbol.start_line, symbol.end_line))));
                cjs_first.push(first);
                cjs.push(file);
            }
        }
        // A Rust definition mentions the definitions of the names in its body, in whatever file they stand.
        let by_name = DefinitionsByName::new(rust.iter().map(|(_, definition)| definition.name.as_str()));
        for (index, (from, definition)) in rust.iter().enumerate() {
            related.extend(by_name.mention_targets(index, &definition.mentions).map(|to| (*from, rust[to].0, relations::MENTIONS, MENTIONS_EDGE_WEIGHT)));
        }
        // A CommonJS file that requires another captured file imports that file's module (its symbol 0).
        related.extend(import_pairs(&cjs).into_iter().map(|((file, owner), required)| (cjs_first[file] + owner, cjs_first[required], relations::IMPORTS, LEXICAL_EDGE_WEIGHT)));

        let mut ids = Vec::new();
        for (path, kind, name, ordinal, (start, end)) in &units {
            // The id is made under the repository's identity, from where the unit stands and not from its text:
            // an edit above a symbol does not move its id.
            let origin = Id::of(SYMBOL_ID, &[&repository.to_stored(), path.as_bytes(), kind.as_bytes(), name.as_bytes(), &ordinal.to_le_bytes()]);
            let fields = BTreeMap::from([("repository".to_owned(), id_text(repository)), ("path".to_owned(), (*path).clone()), ("kind".to_owned(), (*kind).to_owned()), ("lines".to_owned(), format!("{start}-{end}"))]);
            // A symbol is written from its repository and from the bytes it was read from: an erase of either takes it.
            let written_from: Vec<RowKey> = std::iter::once(source.clone()).chain(tree.get(*path).map(|TreePath::Bytes { hash, .. }| Self::blob_key(repository, hash))).collect();
            let new = NewEntity { origin: origin.to_stored().to_vec(), place: self.place, label: name.clone(), fields, level: level::PRIVATE, document: None, source: Source::Inferred, written_from };
            let (id, with) = memory.put_entity(self.view, self.kind(&kinds::SYMBOL), &writer, new)?;
            ids.push(id);
            batch = batch.and(with);
        }
        // Each edge once, by its key; a unit is not related to itself.
        let edges: BTreeMap<RowKey, (usize, usize, Name, f32)> = related.into_iter().filter(|(from, to, ..)| ids[*from] != ids[*to]).map(|edge| (edge_key(ids[edge.0], ids[edge.1], &edge.2), edge)).collect();
        for (from, to, relation, weight) in edges.values().cloned() {
            let new = NewEdge { from: ids[from], to: ids[to], relation, weight, place: self.place, level: level::PRIVATE, written_from: Vec::new() };
            let with = memory.put_edge_in_batch(self.view, self.kind(&kinds::EDGE), &writer, new, &batch)?;
            batch = batch.and(with);
        }
        // What the tree no longer gives: the symbols of this repository that were not put again, and every edge
        // that leaves a symbol of this repository and was not put again. An edge's key starts with the symbol it
        // leaves: the edges are read by that prefix, this repository's and no other's.
        let kept: BTreeSet<Id> = ids.iter().map(|id| id.0).collect();
        let edges_of_my_kind = Filter { kinds: vec![kinds::EDGE], inside: Some(self.place), ..Filter::default() };
        let gone: Vec<&(RowKey, Id)> = stood.iter().filter(|(_, id)| !kept.contains(id)).collect();
        for from in kept.iter().chain(gone.iter().map(|(_, id)| id)) {
            for seen in memory.read_rows_after(self.view, &TABLE_EDGE, &edges_of_my_kind, &from.to_stored(), None, 0) {
                if !edges.contains_key(&seen.key) {
                    batch = batch.and(memory.delete_own_kind(self.view, &writer, &seen.key)?);
                }
            }
        }
        for (key, _) in gone {
            batch = batch.and(memory.delete_own_kind(self.view, &writer, key)?);
        }
        Ok((ids.len() as u64, batch))
    }

    /// The symbols the act is shown at its place, by the repository each names.
    // NEED[CODEH-N1]: Memory's read filters by kind, place and window; with a filter on a field (or entity keys
    // under a prefix of the pack's choosing) this would read one repository's symbols and not the project's.
    fn symbols_stood(&self) -> SymbolsStood {
        let of_my_kind = Filter { kinds: vec![kinds::SYMBOL], inside: Some(self.place), ..Filter::default() };
        let mut stood = SymbolsStood::new();
        for seen in self.core.memory().read_rows(self.view, &TABLE_ENTITY, &of_my_kind, 0) {
            let named = seen.row.read::<EntityBody>().and_then(|mut body| body.fields.remove("repository"));
            if let Some((id, repository)) = Id::from_stored(&seen.key.key).zip(named) {
                stood.entry(repository).or_default().push((seen.key, id));
            }
        }
        stood
    }
}
