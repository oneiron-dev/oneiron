//! The hook `notes.sealed_head` (FIX 2401) run by the real Gate before real calls of the REAL pack
//! `document-editing` (`documents.edit`, `documents.write_whole`), named for these tests alone. "Not stopped by the
//! hook" is read from the answer: the call is done or refused with another word than the Gate's
//! `gate.skipped_by_hook`; what the real body and the text layer's door answer is not this pack's (G37-DOOR).
//! No byte is handed to the hook by these tests.

use crate::set_up::{an_id, create, home, note_key};
use core_gate::types::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::document::{DocumentId, OpId, TextCursor, Version as TextVersion};
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::store::RowKey;
use pack_document_editing::forms::{Anchor, AnchoredEdit, EditArgs, Placement, WriteWholeArgs};
use pack_document_editing::verbs::{EDIT, WRITE_WHOLE};
use pack_notes::forms::{NoteNamed, NoteState};
use pack_notes::{body, declaration, verbs, words};
use proofs_host::{Build, Vault};

/// A rooted vault with the notes pack and the real `document-editing`, both installed by the core's verb.
fn vault_with_documents() -> Vault {
    let real = pack_document_editing::declaration();
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(real.clone(), pack_document_editing::body()));
    vault.install(&declaration());
    vault.install(&real);
    vault
}

/// One edit of `document`, with every field after the leading id filled.
fn an_edit(document: DocumentId, source: RowKey) -> EditArgs {
    let anchor = Anchor { document, version: TextVersion::default(), from: TextCursor { after: None }, to: TextCursor { after: None }, quote: String::new(), quote_hash: [0; 32] };
    EditArgs { document, edits: vec![AnchoredEdit { placement: Placement::InsertAfterAnchor, anchor, text: "one more line".into() }], sources: vec![source] }
}

fn a_whole_text(entity: Id) -> WriteWholeArgs {
    WriteWholeArgs { entity: EntityId(entity), base: None, text: "all new".into(), proposal: Some(entity), reason: Some("a rewrite".into()), sources: Vec::new() }
}

/// The hook's refusal, if the hook stopped the call; `None` when the call went on past it.
fn stopped_by_the_hook(answer: CallAnswer) -> Option<Refusal> {
    match answer {
        CallAnswer::Refused { refusal, .. } if refusal.word.as_str() == "gate.skipped_by_hook" => Some(refusal),
        _ => None,
    }
}

fn head(entity: Id) -> DocumentId {
    DocumentId::head(EntityId(entity))
}

/// Sentence 2, the hook's half (what the door of the text layer answers after the hook is G37-DOOR).
#[test]
fn fix_2401_before_the_real_pack_document_editing_an_edit_of_a_sealed_notes_head_is_skipped_with_notes_sealed_and_an_edit_of_a_document_that_is_no_note_of_an_unsealed_note_and_of_a_fork_is_not_stopped_by_the_hook() {
    let mut vault = vault_with_documents();
    let (open, sealed, no_note) = (create(&mut vault, "handoff", "Open", "water the seedlings", home()), create(&mut vault, "handoff", "Shut", "the frost came early", home()), an_id("a document of another pack"));
    let _: NoteState = vault.owner(verbs::SEAL, &NoteNamed { note: sealed }, home());
    let fork = DocumentId { entity: EntityId(sealed), fork: Some(OpId::of(&[b"a fork"])) };
    for document in [head(no_note), head(open), fork] {
        let stopped = stopped_by_the_hook(vault.owner_answer(EDIT, &an_edit(document, note_key(open)), home()));
        assert!(stopped.is_none(), "an edit of {document:?} is not the hook's to stop: {stopped:?}");
    }
    for entity in [no_note, open] {
        let stopped = stopped_by_the_hook(vault.owner_answer(WRITE_WHOLE, &a_whole_text(entity), home()));
        assert!(stopped.is_none(), "{stopped:?}");
    }
    let stopped_edit = stopped_by_the_hook(vault.owner_answer(EDIT, &an_edit(head(sealed), note_key(open)), home())).expect("the hook stops an edit of the sealed head");
    let stopped_whole = stopped_by_the_hook(vault.owner_answer(WRITE_WHOLE, &a_whole_text(sealed), home())).expect("the hook stops a whole write of the sealed head");
    assert!(stopped_edit.why.starts_with(words::SEALED.as_str()) && stopped_whole.why.starts_with(words::SEALED.as_str()), "{stopped_edit} / {stopped_whole}");
    assert!(stopped_edit.why.contains("documents.fork"), "the refusal names the verb that opens a fork: {stopped_edit}");
    // A call whose leading id does not read could be an edit of a sealed head: it is not run, and says so.
    for verb in [EDIT, WRITE_WHOLE] {
        let no_id = stopped_by_the_hook(vault.owner_frame(verb.clone(), ActInput { args: vec![0xff; 3], ..ActInput::default() }, home())).expect("an unreadable id is stopped");
        assert!(no_id.why.starts_with(words::EDIT_UNREADABLE.as_str()), "{no_id}");
    }
}
