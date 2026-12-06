//! The body of the pack `code`: each verb reads through the view it is handed and answers a batch.
//!
//! A row is read at the act's place and nowhere else: a repository, a commit or a pointer out of reach reads as one
//! that is not there (`code.not_there`). Writes answer ids and counts, never a path or a word of a file.

pub mod reads;
mod writes;

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::document::{DocumentId, DocumentRead, Version};
use core_pack_api::rows::memory::{EntityBody, EntityId, RecordBody, RecordId, TABLE_ENTITY, WriteContext, Writer, WriterClass, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::code_refusal::CodeRefusal;
use crate::forms::{PointerSeen, TreeMap, TreePath};
use crate::repository_path::check_repository_path;
use crate::rows::{CommitStored, StoredTree, hex, id_text, read_manifest};
use crate::{declaration, keys, kinds, verbs, words};

pub fn body() -> CodeBody {
    CodeBody(declaration())
}

pub struct CodeBody(Declaration);

impl CompiledBody for CodeBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.0.verbs.iter().find(|verb| &verb.name == name).ok_or_else(|| Refusal::new(words::INVALID, "no verb of this pack has that name"))?;
        let act = Act { decl: &self.0, cx, view, core, place: cx.place };
        if name == &verbs::SYMBOLS_INGEST {
            return act.ingest(input);
        }
        let args = read_input(verb, &cx.place, input)?.args;
        match name {
            _ if name == &verbs::REPO_REGISTER => act.register(read(&args)?),
            _ if name == &verbs::REPO_CAPTURE => act.capture(read(&args)?),
            _ if name == &verbs::REPO_ARCHIVE => act.archive(read(&args)?, true),
            _ if name == &verbs::REPO_RESTORE => act.archive(read(&args)?, false),
            _ if name == &verbs::FILE_OPEN => act.file_open(read(&args)?),
            _ if name == &verbs::CHANGE_OPEN => act.change_open(read(&args)?),
            _ if name == &verbs::CHANGE_WITHDRAW => act.change_withdraw(read(&args)?),
            _ if name == &verbs::COMMIT_RECORD => act.commit_record(read(&args)?),
            _ if name == &verbs::REVERT => act.revert(read(&args)?),
            _ if name == &verbs::POINTER_ADVANCE => act.pointer_advance(read(&args)?),
            _ if name == &verbs::CONFLICT_RECORD => act.conflict_record(read(&args)?),
            _ if name == &verbs::CONFLICT_RESOLVE => act.conflict_resolve(read(&args)?),
            _ if name == &verbs::READ => act.read(read(&args)?),
            _ if name == &verbs::DIFF => act.diff(read(&args)?),
            _ if name == &verbs::BLAME => act.blame(read(&args)?),
            _ if name == &verbs::VERIFY => act.verify(read(&args)?),
            _ if name == &verbs::POINTER_READ => act.pointer_read(read(&args)?),
            _ => act.artifact_versions(&args),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn read<T: DeserializeOwned>(args: &[u8]) -> Result<T, Refusal> {
    postcard::from_bytes(args).map_err(|_| Refusal::new(words::INVALID, "the arguments do not read as the verb's form"))
}

fn invalid(refused: CodeRefusal) -> Refusal {
    Refusal::new(words::INVALID, refused.to_string())
}

fn not_there(what: &str) -> Refusal {
    Refusal::new(words::NOT_THERE, format!("{what} is not there"))
}

/// A write's answer: ids and counts, the batch, and the word its receipt ends in.
fn done<T: Serialize>(output: &T, batch: Batch, word: Name) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(output).expect("plain data"), batch, ..Answer::default() }.ending_in(word))
}

fn answer<T: Serialize>(output: &T) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(output).expect("plain data"), ..Answer::default() })
}

/// A commit as it was read: its row (who wrote it and when), its message and its stored link.
struct Commit {
    id: Id,
    row: Row,
    message: String,
    stored: CommitStored,
}

/// One act: what the body was handed, and the place its rows are read and written at.
struct Act<'a> {
    decl: &'a Declaration,
    cx: &'a ActContext,
    view: &'a dyn View,
    core: &'a dyn CoreCalls,
    place: Place,
}

impl Act<'_> {
    fn kind(&self, name: &Name) -> &KindDecl {
        self.decl.kinds.iter().find(|kind| &kind.name == name).expect("a kind this pack declares")
    }

    /// The whole number a key of the pack holds for this act.
    fn int(&self, key: &Name, default: i64) -> u64 {
        self.cx.settings.get(key).and_then(Value::as_int).unwrap_or(default).max(0) as u64
    }

    /// The most commits one walk of a chain reads in this act (the key `code.chain.commits`; 0, its default, is no
    /// ceiling: the old rule, a walk is never refused past a step count).
    fn chain_ceiling(&self) -> usize {
        match self.int(&keys::CHAIN_COMMITS, keys::CHAIN_COMMITS_DEFAULT) {
            0 => usize::MAX,
            ceiling => ceiling as usize,
        }
    }

    /// The answer of a walk that met more commits than its ceiling: a word of its own, never the word of a chain
    /// that does not fold, and it names the Setting that would let the walk through.
    fn chain_too_long(&self) -> Refusal {
        Refusal::new(words::CHAIN_TOO_LONG, format!("the chain holds more commits than the ceiling the Setting {} sets for one walk; a larger value, or 0 for no ceiling, would let it through", keys::CHAIN_COMMITS))
    }

    /// The most bytes of one file read as text in this act (the key `code.file.document_bytes`; 0 is no ceiling).
    fn text_ceiling(&self) -> u64 {
        self.int(&keys::FILE_DOCUMENT_BYTES, keys::FILE_DOCUMENT_BYTES_DEFAULT)
    }

    /// The actor a row's stamp names, while the act's view still shows that person's row: the old rule "an erased
    /// author is not kept", as far as a read can keep it. An existence check; no row of People is read.
    // NEED[CODEH-N2]: the stored stamp is the core's and still names an erased actor.
    fn actor_shown(&self, who: Id) -> Option<Id> {
        self.view.get(&RowKey::by_id(TABLE_ENTITY, who)).map(|_| who)
    }

    /// Who writes in this act, as the Gate proved it.
    fn writer(&self) -> WriteContext {
        let writer = self.core.memory().writer().unwrap_or(Writer { id: self.cx.actor.id, class: WriterClass::Human });
        WriteContext { writer, at: self.cx.at }
    }

    /// A row of `kind` at `key` that this act is shown, inside the act's place.
    fn row(&self, key: &RowKey, kind: &Name) -> Option<Row> {
        self.view.get(key).filter(|row| &row.kind == kind && row.place.is_inside(&self.place))
    }

    fn repository_key(repository: Id) -> RowKey {
        RowKey::by_id(TABLE_ENTITY, repository)
    }

    /// The repository's row, or `code.not_there`.
    // CHOICE[CODEH-1]: a repository is a row in a project (the place of the act), not a world of its own.
    fn repository(&self, repository: Id) -> Result<RowKey, Refusal> {
        let key = Self::repository_key(repository);
        self.row(&key, &kinds::REPOSITORY).map(|_| key).ok_or_else(|| not_there("the repository"))
    }

    /// This act at the repository's own place: every row of a repository is read and written there, so that the
    /// readers of its project read them whatever wider place the caller acted at.
    fn in_repository(&self, repository: Id) -> Result<(Act<'_>, RowKey), Refusal> {
        let key = Self::repository_key(repository);
        let row = self.row(&key, &kinds::REPOSITORY).ok_or_else(|| not_there("the repository"))?;
        Ok((Act { decl: self.decl, cx: self.cx, view: self.view, core: self.core, place: row.place }, key))
    }

    fn record(&self, id: Id, kind: &Name) -> Option<(Row, RecordBody)> {
        let row = self.row(&record_key(RecordId(id)), kind)?;
        let body = row.read::<RecordBody>()?;
        Some((row, body))
    }

    /// A commit by its id, of whatever repository.
    fn commit_of_any(&self, id: Id) -> Option<Commit> {
        let (row, body) = self.record(id, &kinds::COMMIT)?;
        let stored = CommitStored::from_fields(&body.fields)?;
        Some(Commit { id, row, message: body.text, stored })
    }

    /// A commit of `repository`, or `code.not_there`.
    fn commit(&self, repository: Id, id: Id) -> Result<Commit, Refusal> {
        self.commit_of_any(id).filter(|commit| commit.stored.repository == repository).ok_or_else(|| not_there("the commit"))
    }

    /// A commit's tree as its snapshot Records keep it (what its hash is computed from); `code.version_missing`
    /// where one is gone.
    fn stored_tree(&self, commit: &CommitStored) -> Result<StoredTree, Refusal> {
        let mut tree = StoredTree::default();
        for snapshot in &commit.snapshots {
            let read = self.record(*snapshot, &kinds::SNAPSHOT).and_then(|(_, body)| read_manifest(&body.text, &mut tree));
            read.ok_or_else(|| Refusal::new(words::VERSION_MISSING, "a part of the commit's tree is not there"))?;
        }
        Ok(tree)
    }

    /// A commit's tree by path, and whether an entry of it lost its name: a file document or bytes whose name row
    /// is gone (the erase of the file or of the bytes took it) is left out, and a path the caller names that
    /// matches no name of this tree is then a missing version, never "not there". A name row that is not the
    /// entry's, or whose path breaks the path rule or names a path twice, does not read: the tree is a missing
    /// version.
    fn tree_read(&self, commit: &CommitStored) -> Result<(TreeMap, bool), Refusal> {
        let stored = self.stored_tree(commit)?;
        let (mut tree, mut unnamed) = (stored.bytes, false);
        let does_not_read = || Refusal::new(words::VERSION_MISSING, "a name of the commit's tree does not read");
        for (name, entry) in stored.named {
            let Some((_, body)) = self.record(name, &kinds::PATH_NAME) else {
                unnamed = true;
                continue;
            };
            let names = match &entry {
                TreePath::Document { file, .. } => body.fields.get("file") == Some(&id_text(*file)),
                TreePath::Bytes { hash, .. } => body.fields.get("blob") == Some(&hex(hash)),
            };
            if !names || check_repository_path(&body.text).is_err() || tree.insert(body.text, entry).is_some() {
                return Err(does_not_read());
            }
        }
        Ok((tree, unnamed))
    }

    /// The paths of a commit's tree whose names stand.
    fn tree(&self, commit: &CommitStored) -> Result<TreeMap, Refusal> {
        Ok(self.tree_read(commit)?.0)
    }

    fn pointer_key(repository: Id, pointer: &str) -> RowKey {
        RowKey::new(kinds::POINTER, [&repository.to_stored()[..], b"/", pointer.as_bytes()].concat())
    }

    fn pointer(&self, repository: Id, pointer: &str) -> Option<(Row, PointerSeen)> {
        let row = self.row(&Self::pointer_key(repository, pointer), &kinds::POINTER)?;
        let seen = row.read_in_form::<PointerSeen>().ok()?;
        Some((row, seen))
    }

    /// The file document `file` of `repository` (`code.file`), or `code.not_there`.
    fn file_of(&self, repository: Id, file: Id) -> Result<(), Refusal> {
        let body = self.row(&RowKey::by_id(TABLE_ENTITY, file), &kinds::FILE).and_then(|row| row.read::<EntityBody>());
        body.filter(|body| body.fields.get("repository") == Some(&id_text(repository))).map(drop).ok_or_else(|| not_there("the file of the repository"))
    }

    /// A file's document read through the door at `version` (`None`: as it stands); `None` where the act is not
    /// shown it or an operation of the version is erased.
    fn document_at(&self, file: Id, version: Option<&Version>) -> Option<DocumentRead> {
        self.core.memory().read_at(self.view, DocumentId::head(EntityId(file)), version)
    }

    /// The key of the row that holds one file content of a repository.
    fn blob_key(repository: Id, hash: &[u8; 32]) -> RowKey {
        RowKey::new(kinds::BLOB, [&repository.to_stored()[..], b"/", &hash[..]].concat())
    }
}
