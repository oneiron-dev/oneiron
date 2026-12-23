//! The forms of a document's LAYOUT (row document-fork-keeps-the-tree): what a caller names of it, what it changes, what
//! it is answered.
//!
//! A layout belongs to the same line as the text, so the verbs are the same: a call that says nothing of a layout has
//! the bytes it always had, and so has its answer. A call that does names its layout part BESIDE the plain form
//! ([`EditCall`], [`ForkCall`]), or an alternative of its own ([`AcceptArgs::ForkAt`], [`ReadArgs::Layout`]), and only
//! that call's answer has a layout part ([`EditAnswer`], [`ForkAnswer`], [`SettleAnswer`]).
//!
//! No form here is a copy of a core type: a container is `core_pack_api::layout::ContainerId`, a cell's value its
//! `CellValue`, and a pin of both bodies its `DocumentCut`.
//!
//! [`AcceptArgs::ForkAt`]: super::AcceptArgs::ForkAt
//! [`ReadArgs::Layout`]: super::ReadArgs::Layout

use super::{AnchoredEdit, EditArgs, Edited, ForkArgs, ForkSettled, Forked, Settled, Span};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::document::{DocumentId, Version};
use core_pack_api::layout::{CellValue, ContainerId, DocumentCut};
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::store::RowKey;
use serde::de::{Error, SeqAccess, Visitor};
use serde::ser::SerializeTuple;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
use std::marker::PhantomData;

/// A container of a document, as the changes of one call name it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Block {
    /// The layout's root.
    Root,
    /// One a read gave.
    Of(ContainerId),
    /// The one that the change of this number (from 0) of the SAME call makes: the child it inserts, or the map it
    /// sets a cell to.
    New(u32),
}

/// One change of a layout. A list and a tree take the first five, a map `Set` and `Write`, a marked text `Mark`; one
/// the kind's layout does not hold refuses the call with the core's word.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayoutEdit {
    /// Puts a new block under `under`, just after its child `after` (`None`: first).
    Insert { under: Block, after: Option<Block> },
    /// Moves a block under `under`, just after its child `after` (`None`: first).
    Move {
        block: Block,
        under: Block,
        after: Option<Block>,
    },
    /// Takes a block out with everything in it, for good.
    Remove { block: Block },
    /// Sets the cell `name` of a block (`value: None`: clears it). A cell's value is replaced whole.
    Set {
        block: Block,
        name: String,
        value: Option<CellValue>,
    },
    /// The whole new text of a block, against its text at the version the call names: only the characters that differ
    /// are written, so an edit another writer makes beside them stands. Of one block's writes in a call the last holds.
    Write { block: Block, text: String },
    /// Marks the characters `start..end` of the document's own text at the call's `text_at` (`value: None`: takes the
    /// mark off).
    Mark {
        start: u32,
        end: u32,
        mark: Name,
        value: Option<String>,
    },
}

/// The layout part of `documents.edit`: it lands with the call's edits of the text, as one change, or none does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EditLayout {
    /// `changes`, in order, made at the layout version `at` (`None`: as the line stands). `text_at`: the version of the
    /// text the characters of a `Mark` are counted in (`None`: as it stands).
    Changes {
        at: Option<Version>,
        text_at: Option<Version>,
        changes: Vec<LayoutEdit>,
    },
    /// Takes back what changed the line between two cuts: new operations made on `after`, so an edit made since
    /// stands. A block that was taken out comes back under a new id. The call names no other edit.
    TakeBack {
        before: DocumentCut,
        after: DocumentCut,
    },
}

/// What a `documents.edit` with a layout part answers beside [`Edited`].
///
/// THE INVERSE EDIT, from this answer alone: a `documents.edit` of the same document with
/// [`EditLayout::TakeBack`], its `before` the two versions `before` of the answer and its `after` the two `after`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditedLayout {
    /// The layout's version the changes were made at.
    pub before: Version,
    /// The layout's version after them.
    pub after: Version,
    /// For each change, in order: the container it made ([`Block::New`] names it within the call, [`Block::Of`] from
    /// now on); `None` for a change that made none.
    pub made: Vec<Option<ContainerId>>,
}

/// The layout part of `documents.fork`: the exact layout version of the head the fork starts at (`None`: as it stands,
/// which a call without this part also takes).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkLayout {
    pub at: Option<Version>,
}

/// What a `documents.fork` with a layout part answers beside [`Forked`]: the layout version the fork started at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkedLayout {
    pub base: Version,
}

/// What an accept of an exact cut answers beside [`Settled`]: the head's layout version after it (`None`: the entity
/// has no layout, or no head moved).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettledLayout {
    pub head: Option<Version>,
}

/// A run of characters of a marked text that bear the same marks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkSeen {
    pub over: Span,
    pub marks: BTreeMap<Name, String>,
}

/// One block as it reads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockSeen {
    pub block: ContainerId,
    pub cells: BTreeMap<String, CellValue>,
    /// Its children, in order.
    pub children: Vec<ContainerId>,
    /// Its text; empty where nobody wrote one.
    pub text: String,
}

/// A document's layout at a version, as the core's read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayoutSeen {
    pub document: DocumentId,
    /// The version of both bodies read: a pin to read the same at again.
    pub at: DocumentCut,
    /// Of a fork: the head's version of both bodies it started at.
    pub base: Option<DocumentCut>,
    pub root: ContainerId,
    /// Every block that stands: the root first, then each one after the block it hangs under.
    pub blocks: Vec<BlockSeen>,
    /// The marks of a marked text, run by run over the document's own text at `at`; empty for every other layout.
    pub marks: Vec<MarkSeen>,
    /// True where the pack that owns the entity keeps exactly the cut `at` frozen; never of a later text or layout.
    pub frozen: bool,
    /// How many operations of the version the read left out (a change of a block that was gone).
    pub skipped: u32,
    /// How many operations of the line wait for a cause that is not here yet.
    pub waiting: u32,
}

/// The layout's versions around a head move, kept in the move's row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayoutMoved {
    pub before: Version,
    pub after: Version,
}

/// The byte after a plain form that says its layout part follows.
const LAYOUT_FOLLOWS: u8 = 1;

/// Reads the bytes of a plain form, alone or with its layout part after it.
struct PlainThenLayout<P, L>(PhantomData<(P, L)>);

impl<'de, P: Deserialize<'de>, L: Deserialize<'de>> Visitor<'de> for PlainThenLayout<P, L> {
    type Value = (P, Option<L>);

    fn expecting(&self, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        to.write_str("a plain form, alone or with its layout part")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut parts: A) -> Result<Self::Value, A::Error> {
        let plain = parts.next_element()?;
        let plain = plain.ok_or_else(|| A::Error::custom("the plain form is not there"))?;
        Ok((plain, layout_after(&mut parts)?))
    }
}

/// The layout part after a plain form's own bytes, where one follows.
pub(super) fn layout_after<'de, A: SeqAccess<'de>, L: Deserialize<'de>>(
    parts: &mut A,
) -> Result<Option<L>, A::Error> {
    // The bytes end here where the call says nothing of a layout.
    match parts.next_element::<u8>().ok().flatten() {
        None => Ok(None),
        Some(LAYOUT_FOLLOWS) => {
            let layout = parts.next_element()?;
            let layout = layout.ok_or_else(|| A::Error::custom("its layout is not there"))?;
            Ok(Some(layout))
        }
        Some(_) => Err(A::Error::custom("a byte past the plain form")),
    }
}

/// A plain form with an optional layout part beside it. As bytes: the plain form's own, to the byte, and after them,
/// only where there is a layout part, [`LAYOUT_FOLLOWS`] and the part. By name (JSON): the plain form's fields, and
/// `layout` where there is one.
macro_rules! with_a_layout_part {
    (
        $(#[$about:meta])*
        $form:ident: $plain:ident { $($field:ident: $of:ty),+ $(,)? }, $layout:ident
    ) => {
        $(#[$about])*
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub struct $form {
            pub plain: $plain,
            pub layout: Option<$layout>,
        }

        impl From<$plain> for $form {
            fn from(plain: $plain) -> $form {
                $form { plain, layout: None }
            }
        }

        const _: () = {
            #[derive(Serialize, Deserialize)]
            struct ByName {
                $($field: $of,)+
                #[serde(default, skip_serializing_if = "Option::is_none")]
                layout: Option<$layout>,
            }

            impl Serialize for $form {
                fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
                    let $form { plain, layout } = self;
                    if to.is_human_readable() {
                        let ($plain { $($field),+ }, layout) = (plain.clone(), layout.clone());
                        return ByName { $($field,)+ layout }.serialize(to);
                    }
                    let mut parts = to.serialize_tuple(if layout.is_some() { 3 } else { 1 })?;
                    parts.serialize_element(plain)?;
                    if let Some(layout) = layout {
                        parts.serialize_element(&LAYOUT_FOLLOWS)?;
                        parts.serialize_element(layout)?;
                    }
                    parts.end()
                }
            }

            impl<'de> Deserialize<'de> for $form {
                fn deserialize<D: Deserializer<'de>>(from: D) -> Result<$form, D::Error> {
                    if from.is_human_readable() {
                        let ByName { $($field,)+ layout } = ByName::deserialize(from)?;
                        return Ok($form { plain: $plain { $($field),+ }, layout });
                    }
                    let parts = PlainThenLayout::<$plain, $layout>(PhantomData);
                    let (plain, layout) = from.deserialize_tuple(3, parts)?;
                    Ok($form { plain, layout })
                }
            }
        };
    };
}

with_a_layout_part! {
    /// `documents.edit`: [`EditArgs`], alone or with changes of the layout beside them.
    EditCall: EditArgs { document: DocumentId, edits: Vec<AnchoredEdit>, sources: Vec<RowKey> }, EditLayout
}

with_a_layout_part! {
    /// What `documents.edit` answers: [`Edited`], and the layout's part where the call had one.
    EditAnswer: Edited {
        document: DocumentId,
        before: Version,
        after: Version,
        taken_out: Vec<String>,
        said_new: Vec<bool>,
        landed: Vec<Option<Span>>,
    }, EditedLayout
}

with_a_layout_part! {
    /// `documents.fork`: [`ForkArgs`], alone or with the layout's version beside them.
    ForkCall: ForkArgs {
        entity: EntityId,
        at: Option<Version>,
        proposal: Option<Id>,
        reason: Option<String>,
    }, ForkLayout
}

with_a_layout_part! {
    /// What a fork's opening answers: [`Forked`], and the layout's part where the call had one.
    ForkAnswer: Forked { fork: DocumentId, base: Version, proposal: Id }, ForkedLayout
}

with_a_layout_part! {
    /// What a settling verb answers: [`Settled`], and the layout's part of an accept of an exact cut.
    SettleAnswer: Settled { forks: Vec<ForkSettled>, head: Option<Version> }, SettledLayout
}
