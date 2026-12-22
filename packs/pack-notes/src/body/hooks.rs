//! The hook `notes.sealed_head`, before `documents.edit` and `documents.write_whole` of `document-editing`: a seal
//! freezes the head and its version once; a later change lands on a fork (FIX 2401). A hook writes nothing and
//! opens no fork: it stops the edit of a sealed note's head and names the verbs that open one.
// CHOICE[NOTE-4] `notes.edit` is this pack's own and asks the same of the seal in its body.
// NAMES[document-editing]: the hook leans on ONE fact of each of the two input forms, their LEADING field
// (`EditArgs` begins with `document: DocumentId`, `WriteWholeArgs` with `entity: EntityId`), and holds no copy of
// either form: a field that pack adds after the first changes nothing here.

use super::note::hangs_on;
use crate::leans_on::{DOCUMENTS_EDIT, DOCUMENTS_WRITE_WHOLE};
use crate::note_lifecycle::{SealedHeadAnswer, sealed_head_answer};
use crate::{kinds, words};
use core_pack_api::document::DocumentId;
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::store::View;
use core_pack_api::{ActInput, HookOutcome, HookPoint};

/// Why an edit of a sealed note's head is not made, and what is.
pub const SEALED_HEAD: &str = "the note is sealed: its head does not move. Open a fork \
     (documents.fork or documents.rewrite) and edit that";

/// What a call would do to a document's head, as the hook reads it.
enum HeadMove {
    /// Another verb, or an edit of a fork: no head is in question.
    NoHead,
    /// The head of this entity is what the call writes on.
    Head(EntityId),
    /// A call of one of the two verbs whose frame, or whose leading id, does not read.
    Unreadable,
}

/// The Gate hands a hook the input the body runs with: the call's frame (`ActInput`), the verb's own arguments in
/// its `args`. Of the arguments the hook reads the leading id and nothing after it.
fn head_moved(point: &HookPoint) -> HeadMove {
    if point.verb != DOCUMENTS_EDIT && point.verb != DOCUMENTS_WRITE_WHOLE {
        return HeadMove::NoHead;
    }
    let Ok(frame) = postcard::from_bytes::<ActInput>(&point.args) else { return HeadMove::Unreadable };
    if point.verb == DOCUMENTS_EDIT {
        match postcard::take_from_bytes::<DocumentId>(&frame.args) {
            Ok((document, _)) if document.fork.is_some() => HeadMove::NoHead,
            Ok((document, _)) => HeadMove::Head(document.entity),
            Err(_) => HeadMove::Unreadable,
        }
    } else {
        postcard::take_from_bytes::<EntityId>(&frame.args).map_or(HeadMove::Unreadable, |(entity, _)| HeadMove::Head(entity))
    }
}

/// The hook's answer. A call on the head of an entity that carries no seal of this pack continues: a document that
/// is no note, and an unsealed note. A call on the head of a SEALED note is not run, with the word `notes.sealed`.
/// A call whose frame or leading id does not read is not run either, with `notes.edit_unreadable`: it could be an
/// edit of a sealed head. Every call of the two verbs counts as one that moves the head: the hook does not read
/// the edits, so an edit of a sealed head that holds no change is stopped too, and nothing is lost by it.
pub fn sealed_head(view: &dyn View, point: &HookPoint) -> HookOutcome {
    let EntityId(entity) = match head_moved(point) {
        HeadMove::NoHead => return HookOutcome::Continue,
        HeadMove::Unreadable => return HookOutcome::Skip { reason: format!("{}: the hook {} cannot read the document this call of {} names, so it cannot tell whether a sealed note's head would move: the call is not run", words::EDIT_UNREADABLE, crate::HOOK_SEALED_HEAD, point.verb) },
        HeadMove::Head(entity) => entity,
    };
    let sealed = view.get(&hangs_on(kinds::SEAL, entity, "/seal")).is_some();
    match sealed_head_answer(sealed) {
        SealedHeadAnswer::Continue => HookOutcome::Continue,
        SealedHeadAnswer::OnNewFork => HookOutcome::Skip {
            reason: format!("{}: {SEALED_HEAD}", words::SEALED),
        },
    }
}
