//! The published and the preview pointer, and the check at each serve.
//!
//! A publish is a pointer and not a copy: the pointer's row names one immutable version and uses that version's
//! bytes (the file the kind's filler made of it, pinned when the pointer was written). An unpublish removes the
//! pointer and no bytes. Every serve is judged again: the pointer is read only inside the act's place, then the
//! tier says who of the callers there is let through now.

use super::files::stretch;
use super::{Act, done, refuse, under};
use crate::declaration::{TIER_NAMED, TIER_PLACE_MEMBERS, TIER_PRIVATE};
use crate::forms::*;
use crate::serve_check::{PointerName, ReaderProof, ServeTier, check_artifact_path, export_path_answers, export_presentation_well_formed, tier_admits};
use crate::{keys, kinds, port, receipts, tables, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::{Batch, BlobHash, Draft, Expected, Row, RowKey};
use core_pack_api::{Answer, Audience};
use serde::{Deserialize, Serialize};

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
}

fn name_of(pointer: Pointer) -> PointerName {
    match pointer {
        Pointer::Published => PointerName::Published,
        Pointer::Preview => PointerName::Preview,
    }
}

/// The key of a pointer's row: the artifact's key, then `/p/` and the pointer's name. A call of `artifacts.repoint`
/// that may be held names it in `ActInput::binds`: the pointer's tier and readers go on to the new version.
pub fn pointer_key(artifact: &RowKey, pointer: Pointer) -> RowKey {
    under(tables::POINTER, artifact, &[b"/p/", name_of(pointer).as_str().as_bytes()])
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

impl Act<'_> {
    /// The pointer's row as this act is shown it, inside the act's place: a pointer out of reach is a pointer that
    /// is not there. The tier is judged by the serve.
    fn pointer(&self, artifact: &RowKey, pointer: Pointer) -> Option<(PointerRow, Row)> {
        let row = self.view.get(&pointer_key(artifact, pointer)).filter(|row| row.kind == kinds::POINTER && row.place.is_inside(&self.cx.place))?;
        Some((row.read_in_form().ok()?, row))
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

    /// The row of a pointer to `version`: the kind's filler says what is pinned and makes the file; the bytes
    /// pinned are the bytes staged for the pointer's row, or nothing is written.
    fn pin(&self, artifact: &RowKey, row: &Row, version: u64, pointer: Pointer, tier: Tier, publisher: Id, named: Vec<Id>) -> Result<Batch, Refusal> {
        let asked = VersionAsked { artifact: artifact.clone(), version };
        let Pinned::File { hash, bytes } = self.ask(row, port::PIN, &asked)? else {
            return Err(refuse(words::FORM_REFUSED, "the version pins a tree of files, and a pointer to a tree is not built"));
        };
        let file: FileMade = self.ask(row, port::FILE, &asked)?;
        let staged = self.core.stage_blob(&file.bytes)?;
        if staged != hash || file.bytes.len() as u64 != bytes {
            return Err(refuse(words::FILLER_UNREADABLE, "the file the filler made is not the one it pins"));
        }
        let bound = |key| usize::try_from(self.int(key)).unwrap_or(0);
        if !export_presentation_well_formed(&file.name, &file.media_type, bound(&keys::EXPORT_NAME_MAX_BYTES), bound(&keys::EXPORT_MEDIA_TYPE_MAX_BYTES)) {
            return Err(refuse(words::FORM_REFUSED, format!("a pinned file's name and media type are not empty and within {} and {}", keys::EXPORT_NAME_MAX_BYTES, keys::EXPORT_MEDIA_TYPE_MAX_BYTES)));
        }
        let key = pointer_key(artifact, pointer);
        let body = PointerRow { version, hash, bytes, name: file.name, media_type: file.media_type, tier, publisher, named };
        let draft = Draft::in_form(key.clone(), kinds::POINTER, row.place, &body).map_err(|_| refuse(words::UNREADABLE, "a row of this pack does not take its form"))?;
        // Written from the version it pins (a plain file's) or from the artifact (another kind's): it is read by
        // that row's readers, and an erase of the version or of the artifact takes the pointer and its pinned bytes.
        // (A source that is a row of this pack's own table is taken by the move that reads a batch; every source stands.)
        let written = self.core.memory().put_table_row_in_batch(self.view, self.kind(&kinds::POINTER), &self.writer().0, draft, &[self.hangs_on(artifact, row, version)], &Batch::new())?;
        Ok(written.use_blob(key, hash))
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
        Ok(done(&Pointed { artifact: named.artifact, pointer: named.pointer, version: None, before: Some(pointer.version) }, batch).ending_in(receipts::UNPUBLISHED))
    }

    /// `artifacts.serve`: a stretch of what the pointer pins, for a reader its tier lets through NOW. The answer
    /// carries the hash, the export's name and the media type, and nothing of where the version came from. A
    /// pointer that is not there and a pointer this reader is not let through are one answer.
    pub(super) fn serve(&self, asked: Serve) -> Result<Answer, Refusal> {
        if asked.link.is_some() {
            return Err(refuse(words::TIER_NOT_BUILT, "a link's holder is an audience the core does not give yet"));
        }
        let (pointer, _) = self.pointer(&asked.artifact, asked.pointer).ok_or_else(not_published)?;
        // What the Gate proved of this reader, read against the pointer: the one who published, a person the
        // publish named, or (the pointer being inside the act's place) someone who acts where the pointer stands.
        // The reader is the proved actor. Who the call says it is for is the caller's word: it proves no owner.
        let reader = self.cx.actor.id;
        let proof = ReaderProof { owner_proved: reader == pointer.publisher || (pointer.tier == Tier::Named && pointer.named.contains(&reader)), place_member: true, link_token: None };
        let tier = if pointer.tier == Tier::PlaceMembers { ServeTier::PlaceMembers } else { ServeTier::Private };
        if !tier_admits(&tier, &proof) {
            return Err(not_published());
        }
        if !asked.path.is_empty() && (check_artifact_path(&asked.path).is_err() || !export_path_answers(&asked.path, &pointer.name)) {
            return Err(not_published());
        }
        let key = pointer_key(&asked.artifact, asked.pointer);
        // The pointer is here and its bytes are not (yet): one word of this pack's. Any other refusal is the core's own.
        let not_here = |refusal: Refusal| if refusal.word.as_str() == "gate.no_such_large_bytes" { refuse(words::BYTES_NOT_HERE, "the pinned bytes are not on this machine") } else { refusal };
        let bytes = self.core.read_blob(self.view, &key, &pointer.hash, stretch(pointer.bytes, asked.from, asked.len)?).map_err(not_here)?;
        Ok(done(&BytesRead { version: pointer.version, hash: pointer.hash, total: pointer.bytes, name: pointer.name, media_type: pointer.media_type, bytes }, Batch::new()))
    }
}
