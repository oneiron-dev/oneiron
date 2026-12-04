//! The hook `notes.sealed_head`, before `documents.edit` and `documents.write_whole` of `document-editing`: a seal
//! freezes the head and its version once; a later change lands on a fork (FIX 2401). A hook writes nothing and
//! opens no fork: it stops the edit of a sealed note's head and names the verbs that open one.
// CHOICE[NOTE-4] a note is edited with `documents.edit`; this pack adds no `notes.edit`.
// NAMES[document-editing]: the two input forms, copied field for field from the SECOND issue of its names (both
// gained `sources` as their last field). The copies are compared byte for byte with that pack's own types in a test
// once it is in the tree; until then a call that does not read as a copy is stopped, never let through.

use super::note::hangs_on;
use crate::{kinds, words};
use crate::leans_on::{DOCUMENTS_EDIT, DOCUMENTS_WRITE_WHOLE};
use crate::note_lifecycle::{SealedHeadAnswer, sealed_head_answer};
use core_pack_api::document::{DocumentId, TextCursor, Version};
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{HookOutcome, HookPoint};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditArgs {
    pub document: DocumentId,
    pub edits: Vec<AnchoredEdit>,
    pub sources: Vec<RowKey>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnchoredEdit {
    pub placement: Placement,
    pub anchor: Anchor,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Placement {
    ReplaceQuotedSpan,
    InsertAfterAnchor,
    AppendToSection,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Anchor {
    pub document: DocumentId,
    pub version: Version,
    pub from: TextCursor,
    pub to: TextCursor,
    pub quote: String,
    pub quote_hash: [u8; 32],
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WriteWholeArgs {
    pub entity: EntityId,
    pub base: Option<Version>,
    pub text: String,
    pub reason: Option<String>,
    pub sources: Vec<RowKey>,
}

/// What a call would do to a document's head, as the hook reads it.
enum HeadMove {
    /// Another verb, or an edit of a fork: no head is in question.
    NoHead,
    /// The head of this entity, and whether the call moves it.
    Head(EntityId, bool),
    /// A call of one of the two verbs whose arguments do not read as the copied form, to their last byte.
    Unreadable,
}

/// The whole of `bytes` as one form: bytes left over are a field this copy does not know, so the call does not read.
fn read_whole<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    postcard::take_from_bytes(bytes).ok().and_then(|(form, rest)| rest.is_empty().then_some(form))
}

fn head_moved(point: &HookPoint) -> HeadMove {
    if point.verb == DOCUMENTS_EDIT {
        let Some(edit) = read_whole::<EditArgs>(&point.args) else { return HeadMove::Unreadable };
        if edit.document.fork.is_some() { HeadMove::NoHead } else { HeadMove::Head(edit.document.entity, !edit.edits.is_empty()) }
    } else if point.verb == DOCUMENTS_WRITE_WHOLE {
        read_whole::<WriteWholeArgs>(&point.args).map_or(HeadMove::Unreadable, |whole| HeadMove::Head(whole.entity, true))
    } else {
        HeadMove::NoHead
    }
}

/// The hook's answer: an edit of the head of a sealed note is not run, and a call of the two verbs that the hook
/// cannot read is not run either (it could be an edit of a sealed head: the hook fails shut, with the word
/// `notes.edit_unreadable`, so a drift of the copied forms is loud); every other call continues.
pub fn sealed_head(view: &dyn View, point: &HookPoint) -> HookOutcome {
    let (EntityId(entity), moves) = match head_moved(point) {
        HeadMove::NoHead => return HookOutcome::Continue,
        HeadMove::Unreadable => return HookOutcome::Skip { reason: format!("{}: the hook {} cannot read this call of {} as the form it holds, so it cannot tell whether a sealed note's head would move: the call is not run", words::EDIT_UNREADABLE, crate::HOOK_SEALED_HEAD, point.verb) },
        HeadMove::Head(entity, moves) => (entity, moves),
    };
    let sealed = view.get(&hangs_on(kinds::SEAL, entity, "/seal")).is_some();
    match sealed_head_answer(sealed, moves) {
        SealedHeadAnswer::Continue => HookOutcome::Continue,
        SealedHeadAnswer::OnNewFork => HookOutcome::Skip { reason: "the note is sealed: its head does not move. Open a fork (documents.fork or documents.rewrite) and edit that".into() },
    }
}
