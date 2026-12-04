//! The hook `notes.sealed_head`, before `documents.edit` and `documents.write_whole` of `document-editing`: a seal
//! freezes the head and its version once; a later change lands on a fork (FIX 2401). A hook writes nothing and
//! opens no fork: it stops the edit of a sealed note's head and names the verbs that open one.
// CHOICE[NOTE-4] a note is edited with `documents.edit`; this pack adds no `notes.edit`.
// NAMES[document-editing]: the two input forms, copied field for field from the second issue of its names.

use super::note::hangs_on;
use crate::kinds;
use crate::leans_on::{DOCUMENTS_EDIT, DOCUMENTS_WRITE_WHOLE};
use crate::note_lifecycle::{SealedHeadAnswer, sealed_head_answer};
use core_pack_api::document::{DocumentId, TextCursor, Version};
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{HookOutcome, HookPoint};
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

/// The entity whose HEAD the call would move, and whether it moves it; `None` for an edit of a fork, for another
/// verb and for arguments that do not read (the verb's own body refuses those).
fn head_moved(point: &HookPoint) -> Option<(EntityId, bool)> {
    if point.verb == DOCUMENTS_EDIT {
        let edit: EditArgs = postcard::from_bytes(&point.args).ok()?;
        edit.document.fork.is_none().then_some((edit.document.entity, !edit.edits.is_empty()))
    } else if point.verb == DOCUMENTS_WRITE_WHOLE {
        let whole: WriteWholeArgs = postcard::from_bytes(&point.args).ok()?;
        Some((whole.entity, true))
    } else {
        None
    }
}

/// The hook's answer: an edit of the head of a sealed note is not run; every other call continues.
pub fn sealed_head(view: &dyn View, point: &HookPoint) -> HookOutcome {
    let Some((EntityId(entity), moves)) = head_moved(point) else { return HookOutcome::Continue };
    let sealed = view.get(&hangs_on(kinds::SEAL, entity, "/seal")).is_some();
    match sealed_head_answer(sealed, moves) {
        SealedHeadAnswer::Continue => HookOutcome::Continue,
        SealedHeadAnswer::OnNewFork => HookOutcome::Skip { reason: "the note is sealed: its head does not move. Open a fork (documents.fork or documents.rewrite) and edit that".into() },
    }
}
