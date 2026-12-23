//! The writes: a repository, a commit with its tree, a revert, a pointer's move, a change, a conflict, a capture.

use std::collections::{BTreeMap, BTreeSet};

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::document::DocumentId;
use core_pack_api::rows::memory::{ClaimBody, ClaimId, EntityBody, EntityId, Filter, NewClaim, NewEdge, NewEntity, NewRecord, RecordBody, RecordId, Source, Stake, TABLE_EDGE, TABLE_ENTITY, TABLE_RECORD, claim_key, edge_key, record_key};
use core_pack_api::rows::scope::{Place, Window, level};
use core_pack_api::rows::store::{Batch, BlobHash, Draft, Expected, RowKey};
use core_pack_api::{Answer, HeardChanges};

use super::{Act, Commit, done, invalid, not_there};
use crate::commit_chain::{CommitKind, commit_fold};
use crate::conflict_claim::{ConflictResolution, OpenConflict, check_branch_label};
use crate::file_mode::validate_code_file_mode;
use crate::forms::*;
use crate::repository_path::{check_repository_path, check_text_field};
use crate::rows::{CommitStored, StoredTree, check_tree, hex, id_text, manifest_lines, tree_hash, unhex};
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
/// How many edges one read of a symbol's edges asks for: more than a definition's edges in most files, and the
/// most rows a read is handed past the symbol's own.
pub(crate) const EDGE_PAGE_ROWS: usize = 32;

/// The keys of the edges that leave each of `symbols`. `page(prefix, after)` is one read of at most
/// [`EDGE_PAGE_ROWS`] rows whose key starts with `prefix` and sorts after `after`; it stops at the first key
/// outside the prefix. A page that comes back full is followed by the one after its last key; a shorter one ends
/// the symbol. Never a read with no limit: that one runs from the symbol's key to the END of the table.
/// THE COST: for each symbol its own edges and at most one page more, `edges + symbols x EDGE_PAGE_ROWS` rows
/// at most, whatever else the table holds (other repositories, other places, other packs).
pub(crate) fn edge_keys_leaving<'a>(symbols: impl Iterator<Item = &'a Id>, mut page: impl FnMut(&[u8], Option<&[u8]>) -> Vec<RowKey>) -> Vec<RowKey> {
    let mut keys: Vec<RowKey> = Vec::new();
    for symbol in symbols {
        let (prefix, mut after) = (symbol.to_stored(), None::<Vec<u8>>);
        loop {
            let read = page(&prefix, after.as_deref());
            let full = read.len() >= EDGE_PAGE_ROWS;
            after = read.last().map(|key| key.key.clone());
            keys.extend(read);
            if !full {
                break;
            }
        }
    }
    keys
}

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

    /// A file of a repository made a document with its first text, at the repository's own place and written from
    /// it. Its key is made from the act, as a repository's: Memory makes no id from a row's content (the path).
    /// One document for each file: a path that stands answers its file again for the same text, and is refused for
    /// another (the document is edited with `documents.edit`). A text past `code.file.document_bytes` stays bytes.
    pub(super) fn file_open(&self, args: FileOpenArgs) -> Result<Answer, Refusal> {
        check_repository_path(&args.path).map_err(invalid)?;
        let (at, repository) = self.in_repository(args.repository)?;
        let ceiling = at.text_ceiling();
        if ceiling > 0 && args.text.len() as u64 > ceiling {
            return Err(Refusal::new(words::INVALID, format!("the text is longer than the Setting {} lets a file document be: it is committed as bytes; a larger value, or 0 for no ceiling, would let it through", keys::FILE_DOCUMENT_BYTES)));
        }
        if let Some(file) = at.standing_file(args.repository, &args.path) {
            return match at.document_at(file, None) {
                Some(read) if read.text == args.text => done(&FileOpened { file }, Batch::new(), words::FILE_OPENED),
                _ => Err(Refusal::new(words::INVALID, format!("the path is the file document {} already: its text is edited with documents.edit", id_text(file)))),
            };
        }
        let fields = BTreeMap::from([("repository".to_owned(), id_text(args.repository)), ("path".to_owned(), args.path.clone())]);
        let new = NewEntity { origin: at.cx.act.to_stored().to_vec(), place: at.place, label: args.path, fields, level: level::PRIVATE, document: Some(args.text), source: Source::UserStated, written_from: vec![repository] };
        let (EntityId(file), batch) = at.core.memory().put_entity(at.view, at.kind(&kinds::FILE), &at.writer(), new)?;
        done(&FileOpened { file }, batch, words::FILE_OPENED)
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

    /// The tree a caller handed in, checked, with the rows of the bytes it brought and their hashes.
    fn tree_handed(&self, repository: Id, handed: TreeHanded) -> Result<(TreeMap, Batch, BTreeSet<[u8; 32]>), Refusal> {
        let (mut tree, mut batch, mut kept) = (TreeMap::new(), Batch::new(), BTreeSet::new());
        let named_once = || Refusal::new(words::INVALID, "a tree names a path once");
        let (bytes, named) = match handed {
            TreeHanded::Hashes(hashes) => {
                // A version is pinned by this pack's own read of the file's head, never named by a caller.
                if hashes.values().any(|entry| matches!(entry, TreePath::Document { .. })) {
                    return Err(Refusal::new(words::INVALID, "a tree by hashes names bytes only: a file document is handed by its entity and read here"));
                }
                tree = hashes;
                (Vec::new(), Vec::new())
            }
            TreeHanded::Files(files) => (files, Vec::new()),
            TreeHanded::Documents { files, bytes } => (bytes, files),
        };
        for file in bytes {
            check_repository_path(&file.path).map_err(invalid)?;
            validate_code_file_mode(file.mode).map_err(invalid)?;
            let (hash, with) = self.keep_bytes(repository, &file.bytes, &mut kept, batch)?;
            batch = with;
            if tree.insert(file.path, TreePath::Bytes { hash: hash.0, bytes: file.bytes.len() as u64, mode: file.mode }).is_some() {
                return Err(named_once());
            }
        }
        for file in &named {
            check_repository_path(&file.path).map_err(invalid)?;
            validate_code_file_mode(file.mode).map_err(invalid)?;
            self.file_of(repository, file.file)?;
        }
        // One file is named under one path: a second name would be a second history of one file.
        if named.iter().map(|file| file.file).collect::<BTreeSet<_>>().len() != named.len() {
            return Err(Refusal::new(words::INVALID, "a tree names one file document under one path"));
        }
        // Every file read in the act's ONE view: the pins are of one moment.
        let asked: Vec<_> = named.iter().map(|file| (DocumentId::head(EntityId(file.file)), None)).collect();
        for (file, read) in named.into_iter().zip(self.core.memory().read_many_at(self.view, &asked)) {
            let read = read.ok_or_else(|| not_there("the file's document"))?;
            if tree.insert(file.path, TreePath::Document { file: file.file, version: read.version, mode: file.mode }).is_some() {
                return Err(named_once());
            }
        }
        check_tree(&tree).map_err(invalid)?;
        Ok((tree, batch, kept))
    }

    /// A tree as its rows keep it: every path goes into a name row written FROM the file document or the bytes it
    /// names and from the repository (the erase of either takes the name; a path is a name a person chose, whatever
    /// the file holds), and the tree row keeps the name row's id. Bytes the vault does not hold yet (a tree by
    /// hashes of a repository kept by pointer) are no row to write from: their name is written from the repository
    /// alone, and a capture cannot add the bytes as its source (CODEH-N10).
    fn put_names(&self, repository_id: Id, repository: &RowKey, tree: TreeMap, mut batch: Batch, kept: &BTreeSet<[u8; 32]>) -> Result<(StoredTree, Batch), Refusal> {
        let (memory, writer, act) = (self.core.memory(), self.writer(), self.cx.act.to_stored());
        let mut stored = StoredTree::default();
        for (number, (path, entry)) in tree.into_iter().enumerate() {
            let (field, named_from) = match &entry {
                TreePath::Document { file, .. } => (("file", id_text(*file)), Some(RowKey::by_id(TABLE_ENTITY, *file))),
                TreePath::Bytes { hash, .. } => {
                    let key = Self::blob_key(repository_id, hash);
                    let held = kept.contains(hash) || self.row(&key, &kinds::BLOB).is_some();
                    (("blob", hex(hash)), held.then_some(key))
                }
            };
            let fields = BTreeMap::from([(field.0.to_owned(), field.1)]);
            let origin = [&act[..], b"/name/", &(number as u64).to_le_bytes()].concat();
            let written_from = named_from.into_iter().chain([repository.clone()]).collect();
            let new = NewRecord {
                place: self.place,
                text: path,
                fields,
                source: Source::UserStated,
                level: level::PRIVATE,
                written_from,
                origin,
                occurred: None,
            };
            let (RecordId(name), with) = memory.put_record_in_batch(self.view, self.kind(&kinds::PATH_NAME), &writer, new, &batch)?;
            stored.named.insert(name, entry);
            batch = batch.and(with);
        }
        Ok((stored, batch))
    }

    /// The commit's Record and, for a new tree, its snapshot Records, in one batch.
    fn put_commit(&self, repository: &RowKey, message: String, mut stored: CommitStored, tree: Option<&StoredTree>, mut batch: Batch) -> Result<(Id, Batch), Refusal> {
        let (memory, writer) = (self.core.memory(), self.writer());
        let act = self.cx.act.to_stored();
        let record = |text: String, fields: BTreeMap<String, String>, origin: Vec<u8>| NewRecord {
            place: self.place,
            text,
            fields,
            source: Source::UserStated,
            level: level::PRIVATE,
            written_from: vec![repository.clone()],
            origin,
            occurred: None,
        };
        if let Some(tree) = tree {
            // The key's value is the size of one part: a larger tree is kept in more Records and is not refused.
            let part = self.cx.settings.get(&keys::SNAPSHOT_FILES).and_then(Value::as_int).unwrap_or(keys::SNAPSHOT_FILES_DEFAULT).max(1) as usize;
            let lines = manifest_lines(tree);
            for (number, lines) in lines.chunks(part).enumerate() {
                let fields = BTreeMap::from([("repository".to_owned(), id_text(stored.repository))]);
                let origin = [&act[..], b"/tree/", &(number as u64).to_le_bytes()].concat();
                let (RecordId(snapshot), with) = memory.put_record(self.view, self.kind(&kinds::SNAPSHOT), &writer, record(lines.concat(), fields, origin))?;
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
        let (tree, batch, kept) = at.tree_handed(args.repository, args.tree)?;
        let (tree, batch) = at.put_names(args.repository, &repository, tree, batch, &kept)?;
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
        // With no ceiling the walk still ends: a commit met twice ends it (rows changed below the Gate, or another
        // machine's, can name each other as parents).
        let (mut walk, mut walked, ceiling) = (Some(parent.id), BTreeSet::new(), at.chain_ceiling());
        while let Some(commit) = walk.filter(|commit| *commit != to.id && walked.insert(*commit)) {
            // A walk cut short does not say "no ancestor": the word is the ceiling's own.
            if walked.len() > ceiling {
                return Err(at.chain_too_long());
            }
            walk = at.commit_of_any(commit).and_then(|commit| commit.stored.parent);
        }
        if walk != Some(to.id) {
            return Err(Refusal::new(words::INVALID, "a revert names its parent or an ancestor of it"));
        }
        let message = format!("revert to {}", to.id.to_hex());
        let tree_hash = tree_hash(&message, &at.stored_tree(&to.stored)?);
        let fold = commit_fold(CommitKind::Revert, &tree_hash, Some(at.cx.act), Some(parent.stored.fold), Some(to.stored.fold));
        // The tree is the older commit's own: the same snapshot Records, no second copy.
        let stored = CommitStored { repository: args.repository, kind: CommitKind::Revert, parent: Some(parent.id), reverted_to: Some(to.id), snapshots: to.stored.snapshots.clone(), tree_hash, fold, receipt: at.cx.act, evidence: Vec::new() };
        let (commit, batch) = at.put_commit(&repository, message, stored, None, Batch::new())?;
        done(&CommitRecorded { commit }, batch, words::REVERTED)
    }

    /// One link of the chain computed again: the commit's tree hash from its snapshot, its fold from its parent's.
    fn link_folds(&self, commit: &Commit) -> Result<(), Refusal> {
        let differs = |what: &str| Refusal::new(words::FOLD_DIFFERS, format!("{what} of the commit {} differs from the stored one", commit.id.short()));
        if tree_hash(&commit.message, &self.stored_tree(&commit.stored)?) != commit.stored.tree_hash {
            return Err(differs("the tree's hash"));
        }
        // A link whose other end is not there (or is another repository's) does not fold.
        let fold_of = |link: Option<Id>| link.map(|id| self.commit(commit.stored.repository, id).map(|commit| commit.stored.fold).map_err(|_| differs("a link"))).transpose();
        let fold = commit_fold(commit.stored.kind, &commit.stored.tree_hash, Some(commit.stored.receipt), fold_of(commit.stored.parent)?, fold_of(commit.stored.reverted_to)?);
        if fold != commit.stored.fold { Err(differs("the fold")) } else { Ok(()) }
    }

    /// The old rule: only a commit whose chain folds is advanced to. Every link from `to` back to the nearest
    /// commit that a pointer of the repository stands on (the moved pointer or another: head, green, a branch) is
    /// computed again: that commit was advanced to under this same rule. With no such commit below `to` the chain
    /// folds back to the root. The pointers are read under the repository's own prefix of the pack's own table: its
    /// pointers and no other row. What it does not see: a row changed below a commit a pointer stands on
    /// (`code.verify` folds the whole chain and finds it).
    fn chain_folds(&self, to: Commit) -> Result<(), Refusal> {
        let (ceiling, repository, mut links) = (self.chain_ceiling(), to.stored.repository, 0);
        let pointers = self.view.scan(&kinds::POINTER, &[&repository.to_stored()[..], b"/"].concat());
        let stood_on: BTreeSet<Id> = pointers.into_iter().filter(|(_, row)| row.kind == kinds::POINTER && row.place.is_inside(&self.place)).filter_map(|(_, row)| row.read_in_form::<PointerSeen>().ok()).map(|seen| seen.to).collect();
        let mut next = Some(to);
        while let Some(commit) = next.filter(|commit| !stood_on.contains(&commit.id)) {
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
        at.chain_folds(to)?;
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
        let new = NewRecord {
            place: at.place,
            text: args.intent,
            fields,
            source: Source::UserStated,
            level: level::PRIVATE,
            written_from: vec![repository],
            origin: at.cx.act.to_stored().to_vec(),
            occurred: None,
        };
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

    /// The rows of the files of `repository` that a path of `paths` names: the file document opened at it, and every
    /// file document or bytes a commit's tree gave it (its name rows). A claim that copies such a path is written
    /// from them, so the erase of any one of those files takes the claim and the path with it. A path is a name a
    /// person chose, whatever the file holds: bytes are a source as a document is.
    fn files_named(&self, repository: Id, paths: &[String]) -> Vec<RowKey> {
        let asked: BTreeSet<&str> = paths.iter().map(String::as_str).collect();
        let of_my_kind = Filter { kinds: vec![kinds::PATH_NAME], inside: Some(self.place), ..Filter::default() };
        let names: Vec<(RowKey, RecordBody)> = self.core.memory().read_rows(self.view, &TABLE_RECORD, &of_my_kind, 0).into_iter().filter_map(|seen| Some((seen.key, seen.row.read::<RecordBody>()?))).filter(|(_, body)| asked.contains(body.text.as_str())).collect();
        let renamed = names.iter().filter_map(|(_, body)| body.fields.get("file").and_then(|file| crate::rows::text_id(file)));
        let opened = paths.iter().filter_map(|path| self.standing_file(repository, path));
        let files: BTreeSet<Id> = renamed.chain(opened).filter(|file| self.file_of(repository, *file).is_ok()).collect();
        // Bytes are a row of a plain table, which a claim's newer version may not name as a source: the claim is
        // written from the bytes' name rows, each written from the bytes, and the erase of the bytes takes them all.
        let of_this_repository = |body: &RecordBody| unhex(body.fields.get("blob")?)?.try_into().ok().filter(|hash: &[u8; 32]| self.row(&Self::blob_key(repository, hash), &kinds::BLOB).is_some());
        let bytes: BTreeSet<RowKey> = names.iter().filter(|(_, body)| of_this_repository(body).is_some()).map(|(key, _)| key.clone()).collect();
        files.into_iter().map(|file| RowKey::by_id(TABLE_ENTITY, file)).chain(bytes).collect()
    }

    /// A conflict is data: a Claim about the repository over the evidence the caller is shown, written from every
    /// file document its paths name.
    pub(super) fn conflict_record(&self, args: ConflictRecordArgs) -> Result<Answer, Refusal> {
        let (at, _) = self.in_repository(args.repository)?;
        let files = at.files_named(args.repository, &args.paths);
        let open = OpenConflict::new(id_text(args.repository), args.branch, args.trees, args.paths, args.proposals).map_err(invalid)?;
        let new = at.conflict_claim(args.repository, open.to_bytes(), args.evidence.into_iter().chain(files).collect());
        let (ClaimId(conflict), batch) = at.core.memory().state_claim(at.view, at.kind(&kinds::CONFLICT), &at.writer(), new)?;
        done(&ConflictNamed { conflict }, batch, words::CONFLICT_RECORDED)
    }

    /// A resolution is a newer claim that names the chosen tree; the open one stays readable.
    pub(super) fn conflict_resolve(&self, args: ConflictResolveArgs) -> Result<Answer, Refusal> {
        let (at, _) = self.in_repository(args.repository)?;
        let key = claim_key(EntityId(args.repository), ClaimId(args.conflict));
        let claim = at.core.memory().read_row(at.view, &key).and_then(|row| row.read::<ClaimBody>());
        let open = claim.and_then(|claim| OpenConflict::from_bytes(&unhex(&claim.value)?).ok()).ok_or_else(|| not_there("the open conflict"))?;
        let files = at.files_named(args.repository, &args.paths);
        let resolution = ConflictResolution::new(open.repository(), open.branch(), args.conflict, args.resolved_tree, args.paths).map_err(invalid)?;
        let new = at.conflict_claim(args.repository, resolution.to_bytes(), files);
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
            if !matches!(tree.get(&file.path), Some(TreePath::Bytes { hash: named, .. }) if *named == hash) {
                return Err(Refusal::new(words::INVALID, "a captured file's bytes are not the bytes the commit's tree names for its path"));
            }
            let before = kept.len();
            batch = at.keep_bytes(args.repository, &file.bytes, &mut kept, batch)?.1;
            files += (kept.len() - before) as u64;
        }
        // A file document is in the vault by its kind: only bytes can be outside.
        let outside = |entry: &TreePath| matches!(entry, TreePath::Bytes { hash, .. } if !kept.contains(hash) && at.row(&Self::blob_key(args.repository, hash), &kinds::BLOB).is_none());
        let left_outside = tree.values().filter(|entry| outside(entry)).count() as u64;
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
            let refused_key = RowKey::new(kinds::INGEST, [&repository.to_stored()[..], b"/refused"].concat());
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
                    match at.symbols(repository, &tree, of_repository) {
                        Ok((symbols, with)) => {
                            batch = batch.and(with);
                            symbols
                        }
                        // The repository's symbols stay as they were and the stretch goes on; the word is kept
                        // beside the ingest's row, so a reader sees why its commit did not move.
                        Err(refused) => {
                            let kept = IngestRefused { commit: green.to, word: refused.word };
                            let draft = Draft::in_form(refused_key, kinds::INGEST, row.place, &kept).map_err(|_| Refusal::new(words::INVALID, "the refused ingest's row does not encode"))?;
                            batch = batch.put(draft);
                            continue;
                        }
                    }
                }
            };
            if at.row(&refused_key, &kinds::INGEST).is_some() {
                batch = batch.delete(refused_key);
            }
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
            // an edit above a symbol does not move its id. In a file document "where" is the file's entity, never
            // its path: a rename keeps the symbol and its edges (old `code_symbol/keys.rs`, FIX 7809).
            let stands_in = match tree.get(*path) {
                Some(TreePath::Document { file, .. }) => [b"doc:".as_slice(), &file.to_stored()].concat(),
                _ => path.as_bytes().to_vec(),
            };
            let origin = Id::of(SYMBOL_ID, &[&repository.to_stored(), &stands_in, kind.as_bytes(), name.as_bytes(), &ordinal.to_le_bytes()]);
            let fields = BTreeMap::from([("repository".to_owned(), id_text(repository)), ("path".to_owned(), (*path).clone()), ("kind".to_owned(), (*kind).to_owned()), ("lines".to_owned(), format!("{start}-{end}"))]);
            // A symbol is written from its repository and from the bytes or the file document it was read from: an
            // erase of either takes it.
            let read_from = tree.get(*path).map(|entry| match entry {
                TreePath::Bytes { hash, .. } => Self::blob_key(repository, hash),
                TreePath::Document { file, .. } => RowKey::by_id(TABLE_ENTITY, *file),
            });
            let written_from: Vec<RowKey> = std::iter::once(source.clone()).chain(read_from).collect();
            let new = NewEntity { origin: origin.to_stored().to_vec(), place: self.place, label: name.clone(), fields, level: level::PRIVATE, document: None, source: Source::Inferred, written_from };
            let (id, with) = memory.put_entity(self.view, self.kind(&kinds::SYMBOL), &writer, new)?;
            ids.push(id);
            batch = batch.and(with);
        }
        // Each edge once, by its key; a unit is not related to itself.
        let edges: BTreeMap<RowKey, (usize, usize, Name, f32)> = related.into_iter().filter(|(from, to, ..)| ids[*from] != ids[*to]).map(|edge| (edge_key(ids[edge.0], ids[edge.1], &edge.2), edge)).collect();
        // An edge that stands is not put again: Memory refuses a second row under one key (`memory.row_exists`), and
        // an edge's key says all of it (its two ends and its relation).
        for (from, to, relation, weight) in edges.iter().filter(|(key, _)| self.view.get(key).is_none()).map(|(_, edge)| edge.clone()) {
            let new = NewEdge { from: ids[from], to: ids[to], relation, weight, place: self.place, level: level::PRIVATE, written_from: Vec::new() };
            let with = memory.put_edge_in_batch(self.view, self.kind(&kinds::EDGE), &writer, new, &batch)?;
            batch = batch.and(with);
        }
        // What the tree no longer gives: the symbols of this repository that were not put again, and every edge
        // that leaves a symbol of this repository and was not put again. An edge's key starts with the symbol it
        // leaves: the edges are read by that prefix in pages ([`edge_keys_leaving`]), this repository's and no other's.
        let kept: BTreeSet<Id> = ids.iter().map(|id| id.0).collect();
        let edges_of_my_kind = Filter { kinds: vec![kinds::EDGE], inside: Some(self.place), ..Filter::default() };
        let gone: Vec<&(RowKey, Id)> = stood.iter().filter(|(_, id)| !kept.contains(id)).collect();
        let page = |prefix: &[u8], after: Option<&[u8]>| memory.read_rows_after(self.view, &TABLE_EDGE, &edges_of_my_kind, prefix, after, EDGE_PAGE_ROWS).into_iter().map(|seen| seen.key).collect();
        for key in edge_keys_leaving(kept.iter().chain(gone.iter().map(|(_, id)| id)), page) {
            if !edges.contains_key(&key) {
                batch = batch.and(memory.delete_own_kind(self.view, &writer, &key)?);
            }
        }
        for (key, _) in gone {
            batch = batch.and(memory.delete_own_kind(self.view, &writer, key)?);
        }
        Ok((ids.len() as u64, batch))
    }

    /// The file document of `repository` opened at `path`, among the files the act is shown at its place.
    // NEED[CODEH-N1]: read by kind and place, the project's files; a filter on a field would read one repository's.
    fn standing_file(&self, repository: Id, path: &str) -> Option<Id> {
        let of_my_kind = Filter { kinds: vec![kinds::FILE], inside: Some(self.place), ..Filter::default() };
        let repository = id_text(repository);
        let named = |body: &EntityBody| body.fields.get("repository") == Some(&repository) && body.fields.get("path").is_some_and(|named| named == path);
        let mut files = self.core.memory().read_rows(self.view, &TABLE_ENTITY, &of_my_kind, 0).into_iter();
        files.find(|seen| seen.row.read::<EntityBody>().is_some_and(|body| named(&body))).and_then(|seen| Id::from_stored(&seen.key.key))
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// A stand-in for the table of edges that reads as Memory's paged read does: `limit` rows from the first key
    /// of the page (0: to the END of the table), cut at the first key outside the prefix. It counts every row a
    /// read is handed.
    struct EdgeTable {
        keys: BTreeSet<Vec<u8>>,
        handed: Cell<usize>,
    }

    impl EdgeTable {
        fn of(repositories: &[(&[Id], usize)]) -> EdgeTable {
            EdgeTable { keys: repositories.iter().flat_map(|(symbols, each)| edges(symbols, *each)).collect(), handed: Cell::new(0) }
        }

        fn read(&self, prefix: &[u8], after: Option<&[u8]>, limit: usize) -> Vec<RowKey> {
            let from = after.map(|key| [key, &[0]].concat()).filter(|past| past.as_slice() > prefix).unwrap_or_else(|| prefix.to_vec());
            let read: Vec<&Vec<u8>> = self.keys.range(from..).take(if limit == 0 { usize::MAX } else { limit }).collect();
            self.handed.set(self.handed.get() + read.len());
            read.into_iter().take_while(|key| key.starts_with(prefix)).map(|key| RowKey::new(TABLE_EDGE, key.clone())).collect()
        }

        /// The paged read of the edges that leave `symbols`: how many it found, and the rows it was handed.
        fn paged(&self, symbols: &[Id]) -> (usize, usize) {
            self.handed.set(0);
            let found = edge_keys_leaving(symbols.iter(), |prefix, after| self.read(prefix, after, EDGE_PAGE_ROWS)).len();
            (found, self.handed.get())
        }
    }

    fn symbols(repository: &str, count: usize) -> Vec<Id> {
        (0..count as u64).map(|number| Id::of(SYMBOL_ID, &[repository.as_bytes(), &number.to_le_bytes()])).collect()
    }

    /// Each symbol is related to the next `each` symbols of its repository.
    fn edges(symbols: &[Id], each: usize) -> Vec<Vec<u8>> {
        let key = |from: usize, step: usize| edge_key(EntityId(symbols[from]), EntityId(symbols[(from + step) % symbols.len()]), &relations::MENTIONS).key;
        (0..symbols.len()).flat_map(|from| (1..=each).map(move |step| key(from, step))).collect()
    }

    /// The cost the comment of [`edge_keys_leaving`] names: a repository's own edges and one page for each of its
    /// symbols, whatever stands beside it in the table.
    #[test]
    fn the_edges_of_a_repository_are_read_in_its_own_edges_and_one_page_for_each_symbol_however_large_the_repository_beside_it() {
        let bound = |symbols: usize, edges: usize| edges + symbols * EDGE_PAGE_ROWS;
        let (small, large, larger) = (symbols("small", 4), symbols("large", 300), symbols("larger", 3_000));
        let (beside_large, beside_larger) = (EdgeTable::of(&[(&small, 2), (&large, 3)]), EdgeTable::of(&[(&small, 2), (&larger, 3)]));
        for table in [&beside_large, &beside_larger] {
            let (found, handed) = table.paged(&small);
            assert_eq!(found, 8, "every edge of the small repository and no other");
            assert!(handed <= bound(4, 8), "{handed} rows for the small repository beside {} rows", table.keys.len());
        }
        // Each repository's own read grows with its own size alone.
        assert_eq!(beside_large.paged(&large).0, 900);
        let (found, handed) = beside_larger.paged(&larger);
        assert_eq!(found, 9_000);
        assert!(handed <= bound(3_000, 9_000), "{handed} rows for the larger repository");

        // The read this replaces asked with no limit: each symbol's read ran on to the END of the table.
        beside_larger.handed.set(0);
        small.iter().for_each(|symbol| drop(beside_larger.read(&symbol.to_stored(), None, 0)));
        assert!(beside_larger.handed.get() > 10 * bound(4, 8), "a read with no limit is handed the table: {} rows", beside_larger.handed.get());
    }

    /// A page that comes back full is followed by the next: no edge of a symbol with many is left unread.
    #[test]
    fn a_symbol_with_more_edges_than_one_page_or_exactly_a_pages_worth_gives_every_one_of_them() {
        let others = symbols("others", 200);
        for many in [EDGE_PAGE_ROWS - 1, EDGE_PAGE_ROWS, EDGE_PAGE_ROWS + 1, 2 * EDGE_PAGE_ROWS, 70] {
            let hub = symbols("hub", many + 1);
            let from_hub: Vec<Vec<u8>> = hub[1..].iter().map(|to| edge_key(EntityId(hub[0]), EntityId(*to), &relations::MENTIONS).key).collect();
            let table = EdgeTable { keys: from_hub.iter().cloned().chain(edges(&others, 3)).collect(), handed: Cell::new(0) };
            let (found, handed) = table.paged(&hub[..1]);
            assert_eq!(found, many, "every edge that leaves the symbol");
            assert!(handed <= many + EDGE_PAGE_ROWS, "{handed} rows for {many} edges");
        }
    }
}
