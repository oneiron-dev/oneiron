//! The forms that name a document by the pack that ships it and the path that pack declares it under (row
//! shipped-text-behind-the-vault-fork): a text a pack ships is read, forked and edited as any document is.
//!
//! Nobody holds an id of such a text before the vault first forks it, so a caller names the file. A path is one of the
//! pack's declaration, never one of a host, and a caller says neither where the text is kept nor who may write it.
//!
//! A call by file is an alternative of the plain verb ([`EditOf`], [`ForkOf`], [`ReadArgs::File`]): a call that names a
//! document or an entity has the bytes it always had. As bytes, a call by file leads with an id that no entity has
//! ([`by_file`]) where the other leads with its document's.
//!
//! [`ReadArgs::File`]: super::ReadArgs::File

use super::layout::{EditCall, EditLayout, ForkCall, ForkLayout, layout_after};
use super::{AnchoredEdit, EditArgs, ForkArgs, ForkState};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::document::{DocumentId, Version};
use core_pack_api::layout::DocumentCut;
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::store::RowKey;
use serde::de::{Error, SeqAccess, Visitor};
use serde::ser::SerializeTuple;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A text a pack ships: the pack, and the path its declaration lists the file under.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShippedFile {
    pub pack: Name,
    pub path: String,
}

/// `documents.fork` of a text a pack ships. The first fork of it is in force from then on; where a fork is in force the
/// new one starts from that one, and waits beside it for an accept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkFile {
    pub file: ShippedFile,
    /// As `ForkArgs::proposal`.
    pub proposal: Option<Id>,
    pub reason: Option<String>,
}

/// One change of a shipped text: the words `quote`, which stand in it exactly once, become `text`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Replace {
    pub quote: String,
    pub text: String,
}

/// `documents.edit` of a text a pack ships: of the fork in force, or, where nobody forked it yet, of the file, which
/// opens the first fork with these changes on it. All land as one operation, or none does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditFile {
    pub file: ShippedFile,
    pub replace: Vec<Replace>,
    /// As `EditArgs::sources`.
    pub sources: Vec<RowKey>,
}

/// What `documents.edit` takes: changes of a document's line, or of a text a pack ships.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditOf {
    Document(EditCall),
    File(EditFile),
}

/// What `documents.fork` takes: an entity's document, or a text a pack ships.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForkOf {
    Document(ForkCall),
    File(ForkFile),
}

/// The fork that holds the words in force of a shipped text, and their exact version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchSeen {
    pub fork: DocumentId,
    pub at: DocumentCut,
}

/// A changed file an upgrade of the pack brought, kept as a fork beside the one in force until it is settled.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateSeen {
    /// The fork that brings the change: `documents.read` with `ForkAgainstHead` shows it against the one in force.
    pub fork: DocumentId,
    /// The exact version proposed: `documents.accept` with `ForkAt` settles that one.
    pub at: DocumentCut,
    /// The fork it was made for.
    pub target: DocumentId,
    /// The declaration that ships the new file (`<version> <hash>`), and the file's hash in hex.
    pub pin: String,
    pub file: String,
    pub state: ForkState,
    /// True while an accept does what it was made for: its file is the one the pack ships now, and `target` is in
    /// force and rests on the file it was made over.
    pub current: bool,
}

/// A text a pack ships, as it is in force in this vault.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileSeen {
    pub file: ShippedFile,
    /// The words in force: the fork's where the vault keeps one, else the shipped file's.
    pub text: String,
    /// `None`: the shipped file is in force.
    pub branch: Option<BranchSeen>,
    /// The declaration in force (`<version> <hash>`), and the hash in hex of the file it ships.
    pub pin: String,
    pub shipped: String,
    /// The hash in hex of the shipped file the fork in force rests on; not `shipped` where a newer file waits or was
    /// declined.
    pub rests_on: Option<String>,
    /// The entity that keeps the text's forks: every other verb takes them by their lines. `None`: nobody forked it.
    pub entity: Option<EntityId>,
    /// Only an Owner's own act changes which words are in force.
    pub owner_only: bool,
    pub updates: Vec<UpdateSeen>,
}

/// What a call by file has where the plain call names its entity: a well-formed id that no entity has, so whoever reads
/// only the leading id of the arguments finds one, and finds nothing under it.
pub(crate) fn by_file() -> EntityId {
    const BY_FILE: Purpose = Purpose::new("documents.by_file");
    EntityId(Id::of(BY_FILE, &[]))
}

/// The next element of a form read as bytes.
fn part<'de, A: SeqAccess<'de>, T: Deserialize<'de>>(parts: &mut A) -> Result<T, A::Error> {
    parts
        .next_element()?
        .ok_or_else(|| A::Error::custom("the form ends before its last field"))
}

/// Writes a call by file: the id that says so, and its form.
fn lead_and_form<S: Serializer>(
    to: S,
    lead: &impl Serialize,
    form: &impl Serialize,
) -> Result<S::Ok, S::Error> {
    let mut parts = to.serialize_tuple(2)?;
    parts.serialize_element(lead)?;
    parts.serialize_element(form)?;
    parts.end()
}

/// `documents.edit` by name.
#[derive(Deserialize)]
struct EditByName {
    #[serde(default)]
    document: Option<DocumentId>,
    #[serde(default)]
    file: Option<ShippedFile>,
    /// With `document`: the edits, by their anchors.
    #[serde(default)]
    edits: Option<Vec<AnchoredEdit>>,
    /// With `file`: the edits, by the words they replace.
    #[serde(default)]
    replace: Option<Vec<Replace>>,
    sources: Vec<RowKey>,
    #[serde(default)]
    layout: Option<EditLayout>,
}

impl EditByName {
    fn read<E: Error>(self) -> Result<EditOf, E> {
        let EditByName {
            document,
            file,
            edits,
            replace,
            sources,
            layout,
        } = self;
        match (document, file, edits, replace) {
            (Some(document), None, Some(edits), None) => {
                let plain = EditArgs {
                    document,
                    edits,
                    sources,
                };
                Ok(EditOf::Document(EditCall { plain, layout }))
            }
            (None, Some(file), None, Some(replace)) if layout.is_none() => {
                Ok(EditOf::File(EditFile {
                    file,
                    replace,
                    sources,
                }))
            }
            _ => Err(E::custom(
                "name either `document` with `edits` (and `layout`), or `file` with `replace`",
            )),
        }
    }
}

/// `documents.fork` by name.
#[derive(Deserialize)]
struct ForkByName {
    #[serde(default)]
    entity: Option<EntityId>,
    #[serde(default)]
    file: Option<ShippedFile>,
    #[serde(default)]
    at: Option<Version>,
    #[serde(default)]
    proposal: Option<Id>,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    layout: Option<ForkLayout>,
}

impl ForkByName {
    fn read<E: Error>(self) -> Result<ForkOf, E> {
        let ForkByName {
            entity,
            file,
            at,
            proposal,
            reason,
            layout,
        } = self;
        match (entity, file) {
            (Some(entity), None) => {
                let plain = ForkArgs {
                    entity,
                    at,
                    proposal,
                    reason,
                };
                Ok(ForkOf::Document(ForkCall { plain, layout }))
            }
            (None, Some(file)) if at.is_none() && layout.is_none() => Ok(ForkOf::File(ForkFile {
                file,
                proposal,
                reason,
            })),
            _ => Err(E::custom(
                "name either `entity` (with `at` and `layout`), or `file`, which is forked as it stands",
            )),
        }
    }
}

struct EditBytes;

impl<'de> Visitor<'de> for EditBytes {
    type Value = EditOf;

    fn expecting(&self, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        to.write_str("an edit of a document, or of a text a pack ships")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut parts: A) -> Result<EditOf, A::Error> {
        let document: DocumentId = part(&mut parts)?;
        if document == DocumentId::head(by_file()) {
            return Ok(EditOf::File(part(&mut parts)?));
        }
        let (edits, sources) = (part(&mut parts)?, part(&mut parts)?);
        let plain = EditArgs {
            document,
            edits,
            sources,
        };
        Ok(EditOf::Document(EditCall {
            plain,
            layout: layout_after(&mut parts)?,
        }))
    }
}

struct ForkBytes;

impl<'de> Visitor<'de> for ForkBytes {
    type Value = ForkOf;

    fn expecting(&self, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        to.write_str("a fork of an entity's document, or of a text a pack ships")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut parts: A) -> Result<ForkOf, A::Error> {
        let entity: EntityId = part(&mut parts)?;
        if entity == by_file() {
            return Ok(ForkOf::File(part(&mut parts)?));
        }
        let (at, proposal, reason) = (part(&mut parts)?, part(&mut parts)?, part(&mut parts)?);
        let plain = ForkArgs {
            entity,
            at,
            proposal,
            reason,
        };
        Ok(ForkOf::Document(ForkCall {
            plain,
            layout: layout_after(&mut parts)?,
        }))
    }
}

impl Serialize for EditOf {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        match self {
            EditOf::Document(call) => call.serialize(to),
            EditOf::File(call) if to.is_human_readable() => call.serialize(to),
            EditOf::File(call) => lead_and_form(to, &DocumentId::head(by_file()), call),
        }
    }
}

impl<'de> Deserialize<'de> for EditOf {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<EditOf, D::Error> {
        if from.is_human_readable() {
            return EditByName::deserialize(from)?.read();
        }
        // The three fields of the plain form, and its layout part with the byte before it.
        from.deserialize_tuple(5, EditBytes)
    }
}

impl Serialize for ForkOf {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        match self {
            ForkOf::Document(call) => call.serialize(to),
            ForkOf::File(call) if to.is_human_readable() => call.serialize(to),
            ForkOf::File(call) => lead_and_form(to, &by_file(), call),
        }
    }
}

impl<'de> Deserialize<'de> for ForkOf {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<ForkOf, D::Error> {
        if from.is_human_readable() {
            return ForkByName::deserialize(from)?.read();
        }
        // The four fields of the plain form, and its layout part with the byte before it.
        from.deserialize_tuple(6, ForkBytes)
    }
}
