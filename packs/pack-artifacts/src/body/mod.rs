//! The compiled body: one module per group of verbs. Every verb finds the artifact first, as this act is shown it
//! and inside the act's place; every row it writes hangs on that row and is written at that row's place.

pub(crate) mod files;
mod live;
pub(crate) mod pointers;
pub(crate) mod threads;

use crate::reattach_rules::offers_listed;
use crate::{PACK, fills, keys, kinds, port, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{Source, TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{
    Batch, BlobHash, ByteRange, Draft, Expected, KindDecl, Row, RowKey, View,
};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, PortCall, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

const TREE_CACHE_CAP: usize = 64;
const MANIFEST_CACHE_CAP: usize = 128;

pub(super) const CACHE_IMMUTABLE: &str = "private, max-age=31536000, immutable";
pub(super) const CACHE_NO_CACHE: &str = "private, no-cache";

pub(super) fn content_etag(hash: &BlobHash, total: u64, range: ByteRange) -> String {
    let hex = hash.to_hex();
    if range.from == 0 && range.len == total {
        format!("\"{hex}\"")
    } else {
        format!("\"{hex}:{}-{}\"", range.from, range.from + range.len)
    }
}

pub(super) fn etag_matches(header: &str, etag: &str) -> bool {
    header.split(',').any(|raw| {
        let token = raw.trim();
        let token = token.strip_prefix("W/").unwrap_or(token);
        token == "*" || token == etag
    })
}

pub(super) fn parse_encoding(encoding: Option<&str>) -> Result<bool, Refusal> {
    match encoding {
        None | Some("raw") => Ok(false),
        Some("base64") => Ok(true),
        Some(_) => Err(refuse(words::INVALID_ENCODING, "expected raw or base64")),
    }
}

pub struct ArtifactsBody {
    declaration: Declaration,
    signals: std::sync::Mutex<live::Signals>,
    trees: RwLock<HashMap<BlobHash, Arc<pointers::PointerTreeRow>>>,
    manifests: RwLock<HashMap<BlobHash, Arc<crate::forms::RevisionManifest>>>,
}

impl ArtifactsBody {
    pub fn new() -> ArtifactsBody {
        ArtifactsBody {
            declaration: crate::declaration(),
            signals: Default::default(),
            trees: RwLock::new(HashMap::new()),
            manifests: RwLock::new(HashMap::new()),
        }
    }

    pub(super) fn cached_tree(&self, hash: &BlobHash) -> Option<Arc<pointers::PointerTreeRow>> {
        self.trees.read().ok()?.get(hash).cloned()
    }

    pub(super) fn cache_tree(
        &self,
        hash: BlobHash,
        tree: pointers::PointerTreeRow,
    ) -> Arc<pointers::PointerTreeRow> {
        let arc = Arc::new(tree);
        if let Ok(mut guard) = self.trees.write() {
            if guard.len() >= TREE_CACHE_CAP && !guard.contains_key(&hash) {
                guard.clear();
            }
            guard.insert(hash, Arc::clone(&arc));
        }
        arc
    }

    pub(super) fn cached_manifest(
        &self,
        hash: &BlobHash,
    ) -> Option<Arc<crate::forms::RevisionManifest>> {
        self.manifests.read().ok()?.get(hash).cloned()
    }

    pub(super) fn cache_manifest(
        &self,
        hash: BlobHash,
        manifest: crate::forms::RevisionManifest,
    ) -> Arc<crate::forms::RevisionManifest> {
        let arc = Arc::new(manifest);
        if let Ok(mut guard) = self.manifests.write() {
            if guard.len() >= MANIFEST_CACHE_CAP && !guard.contains_key(&hash) {
                guard.clear();
            }
            guard.insert(hash, Arc::clone(&arc));
        }
        arc
    }
}

impl Default for ArtifactsBody {
    fn default() -> Self {
        ArtifactsBody::new()
    }
}

/// The key of a file's row: an Entity of Memory's, by its id.
pub fn file_key(file: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, file)
}

/// The key of one version of a file.
pub use forms_artifacts::version_key;

/// A key of this pack's `table` under an artifact's own key: the artifact's key, then a part that begins with `/`.
pub(crate) fn under(table: Name, artifact: &RowKey, parts: &[&[u8]]) -> RowKey {
    RowKey::new(table, [artifact.key.as_slice(), parts.concat().as_slice()].concat())
}

pub(crate) fn refuse(word: Name, why: impl Into<String>) -> Refusal {
    Refusal::new(word, why.into())
}

pub(crate) fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("a form of this pack is plain data")
}

/// A form read in exactly its bytes: a byte after the form is refused as a form that does not read.
pub(crate) fn decode<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, Refusal> {
    match postcard::take_from_bytes::<T>(bytes) {
        Ok((value, [])) => Ok(value),
        _ => Err(refuse(words::UNREADABLE, format!("{what} does not read as its form"))),
    }
}

pub(crate) fn done<T: Serialize>(output: &T, batch: Batch) -> Answer {
    Answer { output: encode(output), batch, ..Answer::default() }
}

/// One act of this body: what every verb is handed.
pub(crate) struct Act<'a> {
    pub body: &'a ArtifactsBody,
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub core: &'a dyn CoreCalls,
}

impl Act<'_> {
    pub fn kind(&self, name: &Name) -> &KindDecl {
        self.body
            .declaration
            .kinds
            .iter()
            .find(|kind| &kind.name == name)
            .expect("a kind this pack declares")
    }

    /// All page derivatives are source-bound, including a delivery written in
    /// the very same commit as the frozen batch it points at.
    fn derivative<T: Serialize>(
        &self,
        key: RowKey,
        value: &T,
        sources: &[RowKey],
        batch: Batch,
        previous: Option<&Row>,
    ) -> Result<Batch, Refusal> {
        let kind = self.kind(&key.table);
        let draft = Draft::in_form(key.clone(), kind.name.clone(), self.cx.place, value)
            .map_err(|_| refuse(words::UNREADABLE, "cannot encode a page derivative"))?;
        let written = self.core.memory().put_table_row_in_batch(
            self.view,
            kind,
            &self.writer().0,
            draft,
            sources,
            &batch,
        )?;
        let expected = previous.map_or(Expected::Absent, |r| Expected::Version(r.version()));
        Ok(batch.and(written).expect(key, expected))
    }

    fn defaults(&self) -> Result<crate::forms::ReviewDefaults, Refusal> {
        use crate::forms::{ReviewDefaults, SettleMode};
        let invalid = || refuse(words::FORM_REFUSED, "invalid sharing or review Setting");
        let setting = |key: &Name| self.cx.settings.get(key).ok_or_else(invalid);
        let flag = |key: &Name| setting(key)?.as_bool().ok_or_else(invalid);
        let settle_mode = match setting(&keys::REVIEW_SETTLE_MODE)?.as_text() {
            Some("live") => SettleMode::Live,
            Some("draft") => SettleMode::Draft,
            _ => return Err(invalid()),
        };
        Ok(ReviewDefaults {
            follow_latest_private: flag(&keys::FOLLOW_LATEST_PRIVATE)?,
            follow_latest_circle: flag(&keys::FOLLOW_LATEST_CIRCLE)?,
            external_follow_live: flag(&keys::EXTERNAL_FOLLOW_LIVE)?,
            allow_typo_reconfirm: flag(&keys::REVIEW_ALLOW_TYPO_RECONFIRM)?,
            settle_mode,
        })
    }

    /// The artifact's row, as this act is shown it and inside the act's place. A row out of reach, a row of this
    /// pack's own tables and no row at all are one answer.
    pub fn artifact(&self, key: &RowKey) -> Result<Row, Refusal> {
        let shown = if key.table.is_under(&PACK) { None } else { self.view.get(key) };
        shown.filter(|row| row.place.is_inside(&self.cx.place)).ok_or_else(|| refuse(words::NO_SUCH_ARTIFACT, "no artifact at that key is shown to this act at its place"))
    }

    /// The row a copy of one version's content hangs on (a pointer's pinned bytes, an export, the words a detached
    /// thread keeps): for a plain file of this pack the version's own row, so that an erase of that one version
    /// takes the copy; for another kind the artifact's row (its versions are its filler's rows, not shown here).
    pub fn hangs_on(&self, artifact: &RowKey, row: &Row, version: u64) -> RowKey {
        file_of(artifact).filter(|_| is_file(row)).map_or_else(|| artifact.clone(), |file| version_key(file, version))
    }

    /// The pack named to fill the port for a kind of row, in the Setting `artifacts.kind.fillers`.
    pub fn filler_of(&self, kind: &Name) -> Result<Name, Refusal> {
        let named = match self.cx.settings.get(&keys::KIND_FILLERS) {
            Some(Value::Map(fillers)) => fillers.get(kind.as_str()).and_then(|pack| match pack {
                Value::Name(pack) => Some(pack.clone()),
                _ => None,
            }),
            _ => None,
        };
        named.ok_or_else(|| refuse(words::NO_FILLER, format!("no pack fills {} for the kind {kind}: name one in the Setting {}", port::KIND, keys::KIND_FILLERS)))
    }

    /// One operation of the port, asked of the filler of this artifact's kind. Every operation is a read: it
    /// answers while this body runs.
    pub fn ask<Q: Serialize, A: DeserializeOwned>(&self, artifact: &Row, operation: Name, request: &Q) -> Result<A, Refusal> {
        let call = PortCall::new(port::KIND, operation.clone()).filled_by(self.filler_of(&artifact.kind)?);
        let answer = self.core.call_port(&call, &encode(request), None).answered()?;
        postcard::from_bytes(&answer).map_err(|_| refuse(words::FILLER_UNREADABLE, format!("the filler's answer to {operation} does not read as the port's form")))
    }

    /// The proved writer of this act, and the label of what it writes.
    pub fn writer(&self) -> (WriteContext, Source) {
        let writer = self.core.memory().writer().unwrap_or(Writer { id: self.cx.actor.id, class: WriterClass::Human });
        let source = match writer.class {
            WriterClass::Human => Source::UserStated,
            WriterClass::Agent => Source::Generated,
            _ => Source::ToolOutput,
        };
        (WriteContext { writer, at: self.cx.at }, source)
    }

    /// The most bytes an Int key of this pack's allows; a key that is not set allows any number.
    pub fn most(&self, key: &Name) -> usize {
        match self.cx.settings.get(key) {
            None | Some(Value::Absent) => usize::MAX,
            Some(value) => {
                let most = value.as_int().and_then(|most| usize::try_from(most).ok());
                most.unwrap_or(0)
            }
        }
    }

    /// How many places a detached comment is offered; `artifacts.carry.offers` not set: every place.
    pub fn most_offers(&self) -> usize {
        match self.cx.settings.get(&keys::CARRY_OFFERS) {
            None | Some(Value::Absent) => usize::MAX,
            Some(value) => offers_listed(value.as_int()),
        }
    }
}

impl CompiledBody for ArtifactsBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self
            .declaration
            .verbs
            .iter()
            .find(|verb| &verb.name == name)
            .ok_or_else(|| {
                refuse(words::NO_SUCH_ENTRY, format!("the artifacts pack has no entry {name}"))
            })?;
        let frame = read_input(verb, &cx.place, input)?;
        let act = Act { body: self, cx, view, core };
        let args = frame.args.as_slice();
        if name == &verbs::REVISE {
            act.revise(decode(args, "the revision")?)
        } else if name == &verbs::REVISION {
            act.revision(decode(args, "the revision named")?)
        } else if name == &verbs::SHARE {
            act.share(decode(args, "the share")?, &frame.audience)
        } else if name == &verbs::PAGE_READ {
            act.page_read(decode(args, "the page asked")?)
        } else if name == &verbs::REVIEW_VIEW {
            act.review_view(decode(args, "the page to review")?)
        } else if name == &verbs::REVIEW_PICK {
            act.review_pick(decode(args, "the decision")?)
        } else if name == &verbs::REVIEW_BATCH_SETTLE {
            act.settle(decode(args, "the delta")?, &frame.audience)
        } else if name == &verbs::REVIEW_BATCH_DELIVER {
            act.deliver(decode(args, "the batch to push")?, &frame.audience)
        } else if name == &verbs::LIST {
            act.list(decode(args, "the list asked")?)
        } else if name == &verbs::VERSIONS {
            act.versions(decode(args, "the artifact asked")?)
        } else if name == &verbs::READ {
            act.read(decode(args, "the read asked")?)
        } else if name == &verbs::DATA_SET {
            act.data_set(decode(args, "the slot update")?)
        } else if name == &verbs::DATA_GET {
            act.data_get(decode(args, "the slot asked")?)
        } else if name == &verbs::DATA_LIST {
            act.data_list(decode(args, "the slots asked")?)
        } else if name == &verbs::BROADCAST {
            act.broadcast(decode(args, "the broadcast")?)
        } else if name == &verbs::PRESENCE {
            act.presence(decode(args, "the signals asked")?)
        } else if name == &verbs::UNITS {
            act.units(decode(args, "the version asked")?)
        } else if name == &verbs::UPLOAD {
            act.upload(decode(args, "the upload")?)
        } else if name == &verbs::UPLOAD_CHUNK {
            act.upload_chunk(decode(args, "the piece of an upload")?)
        } else if name == &verbs::COPY {
            act.copy(decode(args, "the version asked")?)
        } else if name == &verbs::EXPORT {
            act.export(decode(args, "the version asked")?)
        } else if name == &verbs::VERSION_ARCHIVE || name == &verbs::VERSION_RESTORE {
            act.set_archived(decode(args, "the file's version")?, name == &verbs::VERSION_ARCHIVE)
        } else if name == &fills::VERSIONS {
            act.fill_versions(decode(args, "the port's request")?)
        } else if name == &fills::UNITS {
            act.fill_units(decode(args, "the port's request")?)
        } else if name == &fills::CARRY {
            act.fill_carry(decode(args, "the port's request")?)
        } else if name == &fills::FILE {
            act.fill_file(decode(args, "the port's request")?)
        } else if name == &fills::PIN {
            act.fill_pin(decode(args, "the port's request")?)
        } else if name == &verbs::THREADS {
            act.threads(decode(args, "the artifact asked")?)
        } else if name == &verbs::THREAD_BRIEF {
            act.brief(decode(args, "the thread named")?)
        } else if name == &verbs::COMMENT {
            act.comment(decode(args, "the comment")?)
        } else if name == &verbs::COMMENT_REMOVE || name == &verbs::COMMENT_RESTORE {
            act.set_removed(decode(args, "the comment named")?, name == &verbs::COMMENT_REMOVE)
        } else if name == &verbs::THREAD_RESOLVE || name == &verbs::THREAD_REOPEN {
            act.set_status(decode(args, "the thread named")?, name == &verbs::THREAD_RESOLVE)
        } else if name == &verbs::THREAD_ASSIGN {
            act.assign(decode(args, "the assignment")?)
        } else if name == &verbs::THREAD_CARRY {
            act.carry(decode(args, "the carry")?)
        } else if name == &verbs::PUBLISH {
            act.publish(decode(args, "the publish")?, &frame.audience)
        } else if name == &verbs::REPOINT {
            act.repoint(decode(args, "the repoint")?, &frame.audience)
        } else if name == &verbs::UNPUBLISH {
            act.unpublish(decode(args, "the pointer named")?)
        } else if name == &verbs::SERVE {
            act.serve(decode(args, "the serve")?)
        } else if name == &verbs::TREE_READ {
            act.tree_read(decode(args, "the tree read asked")?)
        } else if name == &verbs::ADMITS {
            act.admits(decode(args, "the pointer named")?)
        } else {
            Err(refuse(words::NO_SUCH_ENTRY, format!("the artifacts pack has no entry {name}")))
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The file an artifact's key names, when the artifact is a row of Memory's entity table.
pub(crate) fn file_of(artifact: &RowKey) -> Option<Id> {
    (artifact.table == TABLE_ENTITY).then(|| Id::from_stored(&artifact.key)).flatten()
}

/// A plain file of this pack at `artifact`, for this pack's own entries of the port: any other kind of row is not
/// theirs to answer for.
pub(crate) fn is_file(row: &Row) -> bool {
    row.kind == kinds::FILE
}
