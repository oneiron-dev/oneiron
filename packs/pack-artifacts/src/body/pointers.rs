//! The published and the preview pointer, and the check at each serve.
//!
//! A publish is a pointer and not a copy: the pointer's row names one immutable version and uses that version's
//! bytes (the file the kind's filler made of it, pinned when the pointer was written). An unpublish removes the
//! pointer and no bytes. Every serve is judged again: the pointer is read only inside the act's place, then the
//! tier says who of the callers there is let through now.

use super::files::stretch;
use super::{
    Act, CACHE_IMMUTABLE, CACHE_NO_CACHE, content_etag, done, etag_matches, parse_encoding, refuse,
    under,
};
use crate::declaration::{TIER_NAMED, TIER_PLACE_MEMBERS, TIER_PRIVATE};
use crate::forms::*;
use crate::serve_check::{
    PINNED_PATH_MAX_BYTES, PointerName, ReaderProof, ServeSelector, ServeTier, TREE_ENTRIES_MAX,
    TaintState, check_artifact_path, export_path_answers, export_presentation_well_formed,
    pointer_admitted, publish_taint_stamp, serve_passes_taint, tier_admits,
};
use crate::{keys, kinds, port, receipts, tables, words};
use base64::{Engine, engine::general_purpose::STANDARD};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::{Batch, BlobHash, Draft, Expected, Row, RowKey};
use core_pack_api::{Answer, Audience, BlobTaint};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::Arc;

/// The body of an `artifacts.pointer` row, at `<artifact key>/p/<pointer's name>`. The row uses the pinned bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointerRow {
    pub version: u64,
    pub hash: BlobHash,
    pub bytes: u64,
    pub name: String,
    pub media_type: String,
    pub tier: Tier,
    /// The proved actor of the publish: the one reader of the private tier.
    pub publisher: Id,
    /// The people of the tier `Named`.
    pub named: Vec<Id>,
    /// Stamped when published while stale-tainted under `artifacts.publish.allow_stale_taint`.
    #[serde(default)]
    pub taint_stamped: bool,
}

impl PointerRow {
    /// Whether the pointer pins a tree: a pointer to a file always carries the file's name (a publish refuses an
    /// empty one), a pointer to a tree never does. Told by the pointer's own row, never by a row beside it.
    pub fn pins_tree(&self) -> bool {
        self.name.is_empty()
    }
}

/// The body of an `artifacts.pointer_tree` row, at the pointer's key then `/t`: the entries a pointer to a tree
/// pins, each by its path. The row uses every entry's bytes. The pointer's own row then names the tree by the hash
/// of these entries' form and their summed length, with no name and no media type, and uses no bytes itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointerTreeRow {
    pub entries: Vec<TreeEntry>,
}

fn name_of(pointer: Pointer) -> PointerName {
    match pointer {
        Pointer::Published => PointerName::Published,
        Pointer::Preview => PointerName::Preview,
    }
}

fn pointer_of(name: PointerName) -> Pointer {
    match name {
        PointerName::Published => Pointer::Published,
        PointerName::Preview => Pointer::Preview,
    }
}

/// The key of a pointer's row: the artifact's key, then `/p/` and the pointer's name. A call of `artifacts.repoint`
/// that may be held names it in `ActInput::binds`: the pointer's tier and readers go on to the new version.
pub fn pointer_key(artifact: &RowKey, pointer: Pointer) -> RowKey {
    under(tables::POINTER, artifact, &[b"/p/", name_of(pointer).as_str().as_bytes()])
}

/// The key of the tree a pointer pins: the pointer's key, then `/t`.
fn tree_key(artifact: &RowKey, pointer: Pointer) -> RowKey {
    under(tables::POINTER, artifact, &[b"/p/", name_of(pointer).as_str().as_bytes(), b"/t"])
}

/// The people a frame's audience names.
fn people_of(audience: &[Audience]) -> Vec<Id> {
    audience.iter().filter_map(|one| match one {
        Audience::Person(person) => Some(*person),
        Audience::Contact(_) => None,
    }).collect()
}

fn not_published() -> Refusal {
    refuse(words::NOT_PUBLISHED, "no such pointer is published to this reader")
}

fn no_tree_entry() -> Refusal {
    refuse(words::NO_TREE_ENTRY, "no entry at that path of a tree this caller may read")
}

fn secret_tainted() -> Refusal {
    refuse(words::SECRET_TAINTED, "the artifact holds secret-tainted bytes")
}

fn taint_state(taint: BlobTaint) -> TaintState {
    match taint {
        BlobTaint::Clean => TaintState::Clean,
        BlobTaint::TaintedLive => TaintState::TaintedLive,
        BlobTaint::TaintedStale => TaintState::TaintedStale,
    }
}

/// The pinned bytes are here in the row's list and not (yet) on this machine: one word of this pack's. Any other
/// refusal is the core's own.
fn not_here(refusal: Refusal) -> Refusal {
    if refusal.word.as_str() == "gate.no_such_large_bytes" { refuse(words::BYTES_NOT_HERE, "the pinned bytes are not on this machine") } else { refusal }
}

impl Act<'_> {
    /// The pointer's row as this act is shown it, inside the act's place: a pointer out of reach is a pointer that
    /// is not there. The tier is judged by the serve.
    fn pointer(&self, artifact: &RowKey, pointer: Pointer) -> Option<(PointerRow, Row)> {
        let row = self.view.get(&pointer_key(artifact, pointer)).filter(|row| row.kind == kinds::POINTER && row.place.is_inside(&self.cx.place))?;
        Some((row.read_in_form().ok()?, row))
    }

    /// Whether the pointer's tier, as it is stored, lets the PROVED ACTOR of this call through now: the one who
    /// published, a person the publish named, or (the pointer being inside the act's place) someone who acts where
    /// the pointer stands. Who the call says it is for is the caller's word: it proves no owner. A link's holder and
    /// anyone are no stored tier (a publish refuses them `artifacts.tier_not_built`).
    fn lets_through(&self, pointer: &PointerRow) -> bool {
        let reader = self.cx.actor.id;
        let proof = ReaderProof { owner_proved: reader == pointer.publisher || (pointer.tier == Tier::Named && pointer.named.contains(&reader)), place_member: true, link_token: None };
        let tier = if pointer.tier == Tier::PlaceMembers { ServeTier::PlaceMembers } else { ServeTier::Private };
        tier_admits(&tier, &proof)
    }

    /// The tree `pinned` pins, as this act is shown it inside its place: only the row at `<pointer>/t` whose body,
    /// the form as stored, hashes to the pointer's `hash`, and whose entries stand sorted by path, each once (as the
    /// pin wrote them). Any other row there (an older tree, or one a delete left on another machine and the exchange
    /// brought back) is no tree; a pointer to a file has none. One hash and one decode of the row, no more.
    fn tree(&self, artifact: &RowKey, pointer: Pointer, pinned: &PointerRow) -> Option<Arc<PointerTreeRow>> {
        let row = self.view.get(&tree_key(artifact, pointer)).filter(|row| pinned.pins_tree() && row.kind == kinds::POINTER_TREE && row.place.is_inside(&self.cx.place))?;
        let hash = BlobHash::of(&row.body);
        if hash != pinned.hash {
            return None;
        }
        if let Some(cached) = self.body.cached_tree(&hash) {
            return Some(cached);
        }
        let tree: PointerTreeRow = row.read_in_form().ok()?;
        if !tree
            .entries
            .windows(2)
            .all(|pair| pair[0].path < pair[1].path)
        {
            return None;
        }
        Some(self.body.cache_tree(hash, tree))
    }

    /// The tier of a new pointer: the one asked for, or the Setting `artifacts.publish.tier`.
    fn tier(&self, asked: Option<Tier>) -> Result<Tier, Refusal> {
        let tier = asked.or_else(|| match self.cx.settings.get(&keys::PUBLISH_TIER) {
            Some(Value::Text(tier)) if tier == TIER_PRIVATE => Some(Tier::Private),
            Some(Value::Text(tier)) if tier == TIER_NAMED => Some(Tier::Named),
            Some(Value::Text(tier)) if tier == TIER_PLACE_MEMBERS => Some(Tier::PlaceMembers),
            _ => None,
        });
        match tier {
            Some(Tier::Link | Tier::Public) => Err(refuse(words::TIER_NOT_BUILT, "a link's holder and anyone are audiences the core does not give yet")),
            Some(tier) => Ok(tier),
            None => Err(refuse(words::FORM_REFUSED, format!("the Setting {} names no tier: private, named or place_members", keys::PUBLISH_TIER))),
        }
    }

    /// Whether `artifacts.publish.allow_stale_taint` is explicitly enabled in the current Settings.
    fn stale_publish_allowed(&self) -> bool {
        matches!(self.cx.settings.get(&keys::PUBLISH_ALLOW_STALE_TAINT), Some(Value::Bool(true)))
    }

    /// Re-checks whole-blob secret taint on `(row, hash)` before returning any bytes.
    fn check_serve_taint(
        &self,
        row: &RowKey,
        hash: &BlobHash,
        pointer_stamped: bool,
    ) -> Result<(), Refusal> {
        let taint = self.core.blob_taint(self.view, row, hash).map_err(not_here)?;
        if !serve_passes_taint(taint_state(taint), pointer_stamped, self.stale_publish_allowed()) {
            return Err(secret_tainted());
        }
        Ok(())
    }

    /// The row of a pointer to `version`: the kind's filler says what is pinned and makes the file; the bytes
    /// pinned are the bytes staged for the pointer's row, or nothing is written.
    fn pin(&self, artifact: &RowKey, row: &Row, version: u64, pointer: Pointer, tier: Tier, publisher: Id, named: Vec<Id>) -> Result<Batch, Refusal> {
        if pointer == Pointer::Published
            && let Some(file) = super::file_of(artifact).filter(|_| super::is_file(row))
            && let Ok(page) = self.manifest(file, version)
            && !page.clean
        {
            return Err(refuse(words::NOT_CLEAN, "Published requires a clean page revision"));
        }
        let asked = VersionAsked { artifact: artifact.clone(), version };
        let (hash, bytes) = match self.ask(row, port::PIN, &asked)? {
            Pinned::File { hash, bytes } => (hash, bytes),
            Pinned::Tree { entries } => {
                let row_body = PointerRow {
                    version,
                    hash: BlobHash::of(&[]),
                    bytes: 0,
                    name: String::new(),
                    media_type: String::new(),
                    tier,
                    publisher,
                    named,
                    taint_stamped: false,
                };
                return self.pin_tree(artifact, row, &asked, entries, pointer, row_body);
            }
        };
        let file: FileMade = self.ask(row, port::FILE, &asked)?;
        let mismatch = || {
            refuse(
                words::FILLER_UNREADABLE,
                "the file the filler made is not the one it pins",
            )
        };
        if BlobHash::of(&file.bytes) != hash || file.bytes.len() as u64 != bytes {
            return Err(mismatch());
        }
        let taint = self.core.bytes_taint(&file.bytes)?;
        let taint_stamped = publish_taint_stamp(taint_state(taint), self.stale_publish_allowed())
            .map_err(|_| secret_tainted())?;
        let staged = self.core.stage_blob(&file.bytes)?;
        if staged != hash {
            return Err(mismatch());
        }
        let bound = |key| self.most(key);
        if !export_presentation_well_formed(&file.name, &file.media_type, bound(&keys::EXPORT_NAME_MAX_BYTES), bound(&keys::EXPORT_MEDIA_TYPE_MAX_BYTES)) {
            return Err(refuse(words::FORM_REFUSED, format!("a pinned file's name and media type are not empty and within {} and {}", keys::EXPORT_NAME_MAX_BYTES, keys::EXPORT_MEDIA_TYPE_MAX_BYTES)));
        }
        let key = pointer_key(artifact, pointer);
        let body = PointerRow {
            version,
            hash,
            bytes,
            name: file.name,
            media_type: file.media_type,
            tier,
            publisher,
            named,
            taint_stamped,
        };
        let draft = Draft::in_form(key.clone(), kinds::POINTER, row.place, &body).map_err(|_| refuse(words::UNREADABLE, "a row of this pack does not take its form"))?;
        // Written from the version it pins (a plain file's) or from the artifact (another kind's): it is read by
        // that row's readers, and an erase of the version or of the artifact takes the pointer and its pinned bytes.
        // (A source that is a row of this pack's own table is taken by the move that reads a batch; every source stands.)
        let written = self.core.memory().put_table_row_in_batch(self.view, self.kind(&kinds::POINTER), &self.writer().0, draft, &[self.hangs_on(artifact, row, version)], &Batch::new())?;
        // A pointer that pinned a tree before pins a file now: its tree goes with the move.
        let tree = tree_key(artifact, pointer);
        let written = match self.view.get(&tree) {
            Some(standing) => written.expect(tree.clone(), Expected::Version(standing.version())).delete(tree),
            None => written,
        };
        Ok(written.use_blob(key, hash))
    }

    /// The rows of a pointer to a tree: each path is judged as the old route judged a path (relative, normalized,
    /// within its bound) and named once; each entry's bytes are asked of the filler and staged, and are exactly
    /// the bytes the tree names, or nothing is written. The tree's row uses them all and stores the entries sorted
    /// by path (a read finds one by a binary search); the pointer's row names the tree by the hash of the tree row's
    /// body as stored and by the entries' summed length.
    fn pin_tree(&self, artifact: &RowKey, row: &Row, asked: &VersionAsked, mut entries: Vec<TreeEntry>, pointer: Pointer, mut body: PointerRow) -> Result<Batch, Refusal> {
        if entries.is_empty() {
            return Err(refuse(words::FILLER_UNREADABLE, "the version pins a tree with no entry"));
        }
        if entries.len() > TREE_ENTRIES_MAX {
            return Err(refuse(words::OVER_CEILING, format!("one pinned tree names at most {TREE_ENTRIES_MAX} entries (the ceiling TREE_ENTRIES_MAX)")));
        }
        let stale_allowed = self.stale_publish_allowed();
        let mut paths = BTreeSet::new();
        for entry in &entries {
            if check_artifact_path(&entry.path).is_err() || entry.path.len() > PINNED_PATH_MAX_BYTES || !paths.insert(entry.path.as_str()) {
                return Err(refuse(words::FILLER_UNREADABLE, format!("the tree the filler pins names a path that is not relative and normalized within {PINNED_PATH_MAX_BYTES} bytes, or one path twice")));
            }
            let made: EntryMade = self.ask(row, port::ENTRY, &EntryAsked { artifact: artifact.clone(), version: asked.version, path: entry.path.clone() })?;
            let entry_mismatch = || {
                refuse(
                    words::FILLER_UNREADABLE,
                    "an entry the filler made is not the one its tree pins",
                )
            };
            if BlobHash::of(&made.bytes) != entry.hash || made.bytes.len() as u64 != entry.bytes {
                return Err(entry_mismatch());
            }
            let taint = taint_state(self.core.bytes_taint(&made.bytes)?);
            let stamped =
                publish_taint_stamp(taint, stale_allowed).map_err(|_| secret_tainted())?;
            body.taint_stamped |= stamped;
            if self.core.stage_blob(&made.bytes)? != entry.hash {
                return Err(entry_mismatch());
            }
            body.bytes = body.bytes.saturating_add(entry.bytes);
        }
        // The filler's order is asked in and then dropped: no rule of the old route reads it (NOTES.md, "The pinned tree").
        entries.sort_unstable_by(|one, other| one.path.cmp(&other.path));
        let unreadable = |_| refuse(words::UNREADABLE, "a row of this pack does not take its form");
        let (key, tree) = (pointer_key(artifact, pointer), tree_key(artifact, pointer));
        let draft = Draft::in_form(tree.clone(), kinds::POINTER_TREE, row.place, &PointerTreeRow { entries: entries.clone() }).map_err(unreadable)?;
        body.hash = BlobHash::of(&draft.body);
        let hangs_on = [self.hangs_on(artifact, row, asked.version)];
        let memory = self.core.memory();
        let written = memory.put_table_row_in_batch(self.view, self.kind(&kinds::POINTER), &self.writer().0, Draft::in_form(key, kinds::POINTER, row.place, &body).map_err(unreadable)?, &hangs_on, &Batch::new())?;
        let beside = memory.put_table_row_in_batch(self.view, self.kind(&kinds::POINTER_TREE), &self.writer().0, draft, &hangs_on, &written)?;
        let expected = self.view.get(&tree).map_or(Expected::Absent, |standing| Expected::Version(standing.version()));
        Ok(entries.into_iter().fold(written.and(beside).expect(tree.clone(), expected), |batch, entry| batch.use_blob(tree.clone(), entry.hash)))
    }

    /// `artifacts.publish`: the pointer names the version, for the tier's readers. The Gate judged the send and
    /// the people named in the frame before this body ran.
    pub(super) fn publish(&self, asked: Publish, audience: &[Audience]) -> Result<Answer, Refusal> {
        let artifact = self.artifact(&asked.artifact)?;
        let tier = self.tier(asked.tier)?;
        let named = people_of(audience);
        if (tier == Tier::Named) == named.is_empty() {
            return Err(refuse(words::FORM_REFUSED, "the tier named reads its people from the frame's audience, and no other tier names any"));
        }
        let stands = self.pointer(&asked.artifact, asked.pointer);
        let key = pointer_key(&asked.artifact, asked.pointer);
        let expected = stands.as_ref().map_or(Expected::Absent, |(_, row)| Expected::Version(row.version()));
        let batch = self.pin(&asked.artifact, &artifact, asked.version, asked.pointer, tier, self.cx.actor.id, named)?.expect(key, expected);
        let pointed = Pointed { artifact: asked.artifact, pointer: asked.pointer, version: Some(asked.version), before: stands.map(|(pointer, _)| pointer.version) };
        Ok(done(&pointed, batch).ending_in(receipts::PUBLISHED))
    }

    /// `artifacts.repoint`: a pointer that stands moves to another version, with its tier and readers, only while
    /// it still names the version the caller expects. One writer moves it.
    pub(super) fn repoint(&self, asked: Repoint, audience: &[Audience]) -> Result<Answer, Refusal> {
        let artifact = self.artifact(&asked.artifact)?;
        let (pointer, row) = self.pointer(&asked.artifact, asked.pointer).ok_or_else(not_published)?;
        // The new version is shown to the people the pointer names: the frame names exactly them, so the Gate
        // judged the move for the readers it reaches.
        let (mut named, mut standing) = (people_of(audience), pointer.named.clone());
        named.sort_unstable();
        standing.sort_unstable();
        if named != standing {
            return Err(refuse(words::FORM_REFUSED, "a repoint names in its frame's audience exactly the people the pointer is served to"));
        }
        if pointer.version != asked.expected {
            return Err(refuse(words::POINTER_MOVED, "the pointer does not name the version expected"));
        }
        let key = pointer_key(&asked.artifact, asked.pointer);
        let batch = self.pin(&asked.artifact, &artifact, asked.version, asked.pointer, pointer.tier, pointer.publisher, pointer.named)?.expect(key, Expected::Version(row.version()));
        let pointed = Pointed { artifact: asked.artifact, pointer: asked.pointer, version: Some(asked.version), before: Some(asked.expected) };
        Ok(done(&pointed, batch).ending_in(receipts::REPOINTED))
    }

    /// `artifacts.unpublish`: the pointer goes; the version and its bytes stay.
    pub(super) fn unpublish(&self, named: PointerNamed) -> Result<Answer, Refusal> {
        self.artifact(&named.artifact)?;
        let (pointer, row) = self.pointer(&named.artifact, named.pointer).ok_or_else(not_published)?;
        let key = pointer_key(&named.artifact, named.pointer);
        let batch = Batch::new().expect(key.clone(), Expected::Version(row.version())).delete(key);
        // A pointer to a tree takes its tree with it.
        let tree = tree_key(&named.artifact, named.pointer);
        let batch = match self.view.get(&tree) {
            Some(standing) => batch.expect(tree.clone(), Expected::Version(standing.version())).delete(tree),
            None => batch,
        };
        Ok(done(&Pointed { artifact: named.artifact, pointer: named.pointer, version: None, before: Some(pointer.version) }, batch).ending_in(receipts::UNPUBLISHED))
    }

    fn serve_version_blob(
        &self,
        blob_row: &RowKey,
        version: u64,
        hash: BlobHash,
        total: u64,
        name: String,
        media_type: String,
        from: u64,
        len: Option<u64>,
        encoding: Option<&str>,
        if_none_match: Option<&str>,
        cache_control: &str,
        map_missing_blob: bool,
    ) -> Result<Answer, Refusal> {
        let base64 = parse_encoding(encoding)?;
        let range = stretch(total, from, len)?;
        let etag = content_etag(&hash, total, range);
        if if_none_match.is_some_and(|header| etag_matches(header, &etag)) {
            let read = BytesRead {
                version,
                hash,
                total,
                name,
                media_type,
                bytes: Vec::new(),
                bytes_b64: None,
                not_modified: Some(true),
                etag: Some(etag),
                cache_control: Some(cache_control.into()),
                media_ref: None,
            };
            return Ok(done(&read, Batch::new()));
        }
        let raw = self.core.read_blob(self.view, blob_row, &hash, range);
        let bytes = if map_missing_blob {
            raw.map_err(not_here)?
        } else {
            raw?
        };
        let (bytes, bytes_b64) = if base64 {
            (Vec::new(), Some(STANDARD.encode(&bytes)))
        } else {
            (bytes, None)
        };
        let read = BytesRead {
            version,
            hash,
            total,
            name,
            media_type,
            bytes,
            bytes_b64,
            not_modified: None,
            etag: Some(etag),
            cache_control: Some(cache_control.into()),
            media_ref: None,
        };
        Ok(done(&read, Batch::new()))
    }

    /// `artifacts.serve`: a stretch of what the pointer pins, for a reader its tier lets through NOW. The answer
    /// carries the hash, the export's name and the media type, and nothing of where the version came from. A
    /// pointer that is not there and a pointer this reader is not let through are one answer.
    pub(super) fn serve(&self, asked: Serve) -> Result<Answer, Refusal> {
        if asked.link.is_some() {
            return Err(refuse(words::TIER_NOT_BUILT, "a link's holder is an audience the core does not give yet"));
        }
        let (pointer, _) = self.pointer(&asked.artifact, asked.pointer).ok_or_else(not_published)?;
        if !self.lets_through(&pointer) {
            return Err(not_published());
        }
        // Told only to a reader the tier lets through: a tree is read entry by entry. The pointer's own row says
        // whether it pins a tree; a tree row that stands beside a pointer to a file is not read.
        if pointer.pins_tree() {
            return Err(refuse(words::FORM_REFUSED, format!("the pointer pins a tree: each entry is read by its path with {}", crate::verbs::TREE_READ)));
        }
        if !asked.path.is_empty() && (check_artifact_path(&asked.path).is_err() || !export_path_answers(&asked.path, &pointer.name)) {
            return Err(not_published());
        }
        if asked.pointer == Pointer::Preview
            && let Some(file) = super::file_of(&asked.artifact)
            && self.manifest(file, pointer.version).is_ok()
        {
            let latest_clean = self.page_latest_clean_version(file)?;
            let blob_row = super::version_key(file, latest_clean.number);
            self.check_serve_taint(&blob_row, &latest_clean.hash, pointer.taint_stamped)?;
            return self.serve_version_blob(
                &blob_row,
                latest_clean.number,
                latest_clean.hash,
                latest_clean.bytes,
                latest_clean.name,
                latest_clean.media_type,
                asked.from,
                asked.len,
                asked.encoding.as_deref(),
                asked.if_none_match.as_deref(),
                CACHE_NO_CACHE,
                false,
            );
        }
        let key = pointer_key(&asked.artifact, asked.pointer);
        self.check_serve_taint(&key, &pointer.hash, pointer.taint_stamped)?;
        self.serve_version_blob(
            &key,
            pointer.version,
            pointer.hash,
            pointer.bytes,
            pointer.name,
            pointer.media_type,
            asked.from,
            asked.len,
            asked.encoding.as_deref(),
            asked.if_none_match.as_deref(),
            CACHE_NO_CACHE,
            true,
        )
    }
}

impl Act<'_> {
    /// `artifacts.tree.read`: a stretch of one entry of a pinned tree, from the bytes pinned when its pointer was
    /// written, for a reader the pointer's tier lets through NOW. A named pointer is looked at alone; a version by
    /// its number is served, as the old route served a pinned version, under the first of the published pointer and
    /// the preview that pins exactly that version and lets the reader through: a version no pointer pins is read by
    /// no one. A path not in the tree, a tree or a pointer this caller may not read, and an artifact that is not
    /// there are one answer.
    pub(super) fn tree_read(&self, asked: TreeReadAsked) -> Result<Answer, Refusal> {
        // The path is judged first, as the old route judged it before it read any pointer: it tells nothing of a tree.
        check_artifact_path(&asked.path).map_err(|why| refuse(words::FORM_REFUSED, format!("the path is not relative and normalized within its bound ({why:?})")))?;
        let selector = match asked.at {
            TreeAt::Pointer(pointer) => ServeSelector::Pointer(name_of(pointer)),
            TreeAt::Version(version) => ServeSelector::Pinned(version),
        };
        // Each pointer answers its own admission (the one who published it differs per pointer) and keeps the tree it
        // checked: the tree is hashed and decoded once, and only for a pointer that pins the version asked and lets
        // this proved actor through.
        let judged = |name: PointerName| {
            let (row, _) = self.pointer(&asked.artifact, pointer_of(name))?;
            let other_version = matches!(asked.at, TreeAt::Version(version) if version != row.version);
            let tree = if other_version || !self.lets_through(&row) {
                None
            } else {
                Some((
                    self.tree(&asked.artifact, pointer_of(name), &row)?,
                    row.taint_stamped,
                ))
            };
            Some((row.version, tree))
        };
        let (name, version, (tree, taint_stamped)) =
            pointer_admitted(&selector, judged).ok_or_else(no_tree_entry)?;
        let found = tree.entries.binary_search_by(|entry| entry.path.as_str().cmp(asked.path.as_str())).map_err(|_| no_tree_entry())?;
        let entry = &tree.entries[found];
        let tree_row = tree_key(&asked.artifact, pointer_of(name));
        self.check_serve_taint(&tree_row, &entry.hash, taint_stamped)?;
        let base64 = parse_encoding(asked.encoding.as_deref())?;
        let range = stretch(entry.bytes, asked.from, asked.len)?;
        let etag = content_etag(&entry.hash, entry.bytes, range);
        let cache_control = match asked.at {
            TreeAt::Version(_) => CACHE_IMMUTABLE,
            TreeAt::Pointer(_) => CACHE_NO_CACHE,
        };
        if asked
            .if_none_match
            .as_deref()
            .is_some_and(|header| etag_matches(header, &etag))
        {
            return Ok(done(
                &EntryRead {
                    version,
                    path: entry.path.clone(),
                    hash: entry.hash,
                    total: entry.bytes,
                    bytes: Vec::new(),
                    bytes_b64: None,
                    not_modified: Some(true),
                    etag: Some(etag),
                    cache_control: Some(cache_control.into()),
                },
                Batch::new(),
            ));
        }
        let bytes = self
            .core
            .read_blob(self.view, &tree_row, &entry.hash, range)
            .map_err(not_here)?;
        let (bytes, bytes_b64) = if base64 {
            (Vec::new(), Some(STANDARD.encode(&bytes)))
        } else {
            (bytes, None)
        };
        Ok(done(
            &EntryRead {
                version,
                path: entry.path.clone(),
                hash: entry.hash,
                total: entry.bytes,
                bytes,
                bytes_b64,
                not_modified: None,
                etag: Some(etag),
                cache_control: Some(cache_control.into()),
            },
            Batch::new(),
        ))
    }

    /// `artifacts.admits`: whether the pointer's tier lets the proved actor of this call through now. A pointer
    /// that is not there and a pointer that does not let this actor through are both `false`: the answer is what
    /// `artifacts.serve` would tell the same caller, and no more.
    pub(super) fn admits(&self, named: PointerNamed) -> Result<Answer, Refusal> {
        let admitted = self.pointer(&named.artifact, named.pointer).is_some_and(|(pointer, _)| self.lets_through(&pointer));
        Ok(done(&Admission { admitted }, Batch::new()))
    }
}

impl Act<'_> {
    /// SHARE is a separately granted send. A reader cannot request a new
    /// policy while serving a link, even if they know a newer version number.
    pub(super) fn share(&self, asked: Share, audience: &[Audience]) -> Result<Answer, Refusal> {
        let head = self.page_head(asked.file)?;
        let named = people_of(audience);
        if (asked.scope == ShareScope::Circle) == named.is_empty() {
            return Err(refuse(
                words::FORM_REFUSED,
                "only a circle names its members",
            ));
        }
        let defaults = self.defaults()?;
        let policy = asked.policy.unwrap_or_else(|| {
            crate::serve_check::seeded_policy(asked.scope, &defaults, head.version)
        });
        let (source, word) = match policy {
            PointerPolicy::Pin(version) => {
                self.version_named(asked.file, Some(version))?;
                let pinned = self.manifest(asked.file, version)?;
                if asked.scope == ShareScope::External && !pinned.clean {
                    return Err(refuse(words::NOT_CLEAN, "an external pin must be clean"));
                }
                (super::version_key(asked.file, version), receipts::PINNED)
            }
            PointerPolicy::Preview | PointerPolicy::Published | PointerPolicy::LiveDraft => {
                (super::file_key(asked.file), receipts::SHARED)
            }
        };
        let share = Id::of(crate::purposes::SHARE, &[&self.cx.act.to_stored()]);
        let shared = Shared {
            file: asked.file,
            share,
            policy,
            named,
            scope: asked.scope,
            publisher: self.cx.actor.id,
        };
        let batch = self.derivative(
            RowKey::by_id(kinds::SHARE, share),
            &shared,
            &[source],
            Batch::new(),
            None,
        )?;
        Ok(done(&shared, batch).ending_in(word))
    }

    pub(super) fn page_read(&self, asked: PageRead) -> Result<Answer, Refusal> {
        let artifact = super::file_key(asked.file);
        let policy = if let Some(id) = asked.share {
            let shared = self
                .view
                .get(&RowKey::by_id(kinds::SHARE, id))
                .filter(|row| row.place.is_inside(&self.cx.place))
                .and_then(|row| row.read_in_form::<Shared>().ok())
                .filter(|s| s.file == asked.file && s.share == id)
                .ok_or_else(not_published)?;
            let reader = self.cx.actor.id;
            if reader != shared.publisher
                && shared.scope != ShareScope::External
                && !shared.named.contains(&reader)
            {
                return Err(not_published());
            }
            shared.policy
        } else {
            PointerPolicy::LiveDraft
        };
        let (version, cache_control) = match policy {
            PointerPolicy::Preview => (self.page_latest_clean_version(asked.file)?, CACHE_NO_CACHE),
            PointerPolicy::LiveDraft => (self.page_head_version(asked.file)?, CACHE_NO_CACHE),
            PointerPolicy::Published => {
                let (pointer, _) = self
                    .pointer(&artifact, Pointer::Published)
                    .filter(|(p, _)| self.lets_through(p))
                    .ok_or_else(not_published)?;
                if !self.manifest(asked.file, pointer.version)?.clean {
                    return Err(not_published());
                }
                self.asked_file(&artifact)?;
                let (version, _) = self.version_named(asked.file, Some(pointer.version))?;
                (version, CACHE_NO_CACHE)
            }
            PointerPolicy::Pin(version) => {
                self.asked_file(&artifact)?;
                let (version, _) = self.version_named(asked.file, Some(version))?;
                (version, CACHE_IMMUTABLE)
            }
        };
        let blob_row = super::version_key(asked.file, version.number);
        self.serve_version_blob(
            &blob_row,
            version.number,
            version.hash,
            version.bytes,
            version.name,
            version.media_type,
            asked.from.unwrap_or(0),
            asked.len,
            asked.encoding.as_deref(),
            asked.if_none_match.as_deref(),
            cache_control,
            false,
        )
    }
}
