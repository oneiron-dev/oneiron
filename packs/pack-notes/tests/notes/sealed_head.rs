//! The hook `notes.sealed_head` (FIX 2401) run by the real Gate before real calls of `documents.edit` and
//! `documents.write_whole`: the calls go through the base host to a pack named `documents`, and the test reads
//! whether each REACHED that pack's body. No byte is handed to the hook by this test.

use crate::documents_stand_in::{EDIT, Reached, WRITE_WHOLE, a_whole_text, an_edit};
use crate::set_up::{an_id, create, home, note_key};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::document::{DocumentId, OpId};
use core_pack_api::rows::memory::EntityId;
use core_pack_api::ActInput;
use pack_notes::forms::{NoteNamed, NoteState};
use pack_notes::{body, declaration, verbs, words};
use proofs_host::{Build, Vault, refused};

/// A rooted vault with the notes pack and the stand-in for `document-editing`, both installed by the core's verb.
fn vault_with_documents() -> (Vault, Reached) {
    let reached = Reached::default();
    let documents = crate::documents_stand_in::declaration();
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(documents.clone(), crate::documents_stand_in::body(reached.clone())));
    vault.install(&declaration());
    vault.install(&documents);
    (vault, reached)
}

/// The calls that reached the body of `documents` since the last look.
fn reached_since(reached: &Reached) -> Vec<Name> {
    std::mem::take(&mut *reached.lock().expect("no test panics with the lock held"))
}

fn skipped_with(refusal: &Refusal, word: &Name) -> bool {
    refusal.word.as_str() == "gate.skipped_by_hook" && refusal.why.starts_with(word.as_str())
}

/// Sentence 2, the hook's half (what the door of the text layer answers after the hook is G37-DOOR).
#[test]
fn fix_2401_through_the_gate_an_edit_of_a_document_that_is_no_note_and_of_an_unsealed_note_reach_documents_and_an_edit_of_a_sealed_notes_head_is_skipped_with_notes_sealed_and_an_edit_of_its_fork_reaches_it() {
    let (mut vault, reached) = vault_with_documents();
    let (open, sealed, no_note) = (create(&mut vault, "handoff", "Open", "water the seedlings", home()), create(&mut vault, "handoff", "Shut", "the frost came early", home()), an_id("a document of another pack"));
    let _: NoteState = vault.owner(verbs::SEAL, &NoteNamed { note: sealed }, home());
    let head = |entity| DocumentId::head(EntityId(entity));
    // A document that is no note, and an unsealed note: both verbs reach the body, with every later field filled.
    for entity in [no_note, open] {
        proofs_host::done(vault.owner_answer(EDIT, &an_edit(head(entity), note_key(open)), home()), &EDIT);
        proofs_host::done(vault.owner_answer(WRITE_WHOLE, &a_whole_text(entity), home()), &WRITE_WHOLE);
        assert_eq!(reached_since(&reached), vec![EDIT, WRITE_WHOLE], "the hook continues for an entity with no seal");
    }
    // The sealed note's head: neither verb reaches the body, and the refusal names the pack's word and the fork verbs.
    let stopped_edit = refused(vault.owner_answer(EDIT, &an_edit(head(sealed), note_key(open)), home()));
    let stopped_whole = refused(vault.owner_answer(WRITE_WHOLE, &a_whole_text(sealed), home()));
    assert!(skipped_with(&stopped_edit, &words::SEALED) && skipped_with(&stopped_whole, &words::SEALED), "{stopped_edit} / {stopped_whole}");
    assert!(stopped_edit.why.contains("documents.fork"), "the refusal names the verb that opens a fork: {stopped_edit}");
    assert_eq!(reached_since(&reached), Vec::<Name>::new(), "the sealed head's edit does not reach the body");
    // A fork of the sealed note is edited.
    let fork = DocumentId { entity: EntityId(sealed), fork: Some(OpId::of(&[b"a fork"])) };
    proofs_host::done(vault.owner_answer(EDIT, &an_edit(fork, note_key(open)), home()), &EDIT);
    assert_eq!(reached_since(&reached), vec![EDIT]);
    // A call whose leading id does not read could be an edit of a sealed head: it is not run, and says so.
    for verb in [EDIT, WRITE_WHOLE] {
        let no_id = refused(vault.owner_frame(verb.clone(), ActInput { args: vec![0xff; 3], ..ActInput::default() }, home()));
        assert!(skipped_with(&no_id, &words::EDIT_UNREADABLE), "{no_id}");
    }
    assert_eq!(reached_since(&reached), Vec::<Name>::new());
}

/// The same cases before the REAL pack `document-editing`, named for this test alone. The forms this folder's
/// stand-in carries are that pack's own, byte for byte (each is encoded, read as the real type and encoded again).
/// "Not stopped by the hook" is read from the answer: the call is done or refused with another word than the
/// Gate's `gate.skipped_by_hook`; what the real body and the text layer's door answer is not this pack's (G37-DOOR).
#[test]
fn fix_2401_before_the_real_pack_document_editing_an_edit_of_a_sealed_notes_head_is_skipped_with_notes_sealed_and_an_edit_of_a_document_that_is_no_note_of_an_unsealed_note_and_of_a_fork_is_not_stopped_by_the_hook() {
    use core_gate::types::CallAnswer;
    use pack_document_editing::forms::{EditArgs, WriteWholeArgs};
    use pack_document_editing::verbs::{EDIT as REAL_EDIT, WRITE_WHOLE as REAL_WRITE_WHOLE};
    let real = pack_document_editing::declaration();
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(real.clone(), pack_document_editing::body()));
    vault.install(&declaration());
    vault.install(&real);
    let (open, sealed, no_note) = (create(&mut vault, "handoff", "Open", "water the seedlings", home()), create(&mut vault, "handoff", "Shut", "the frost came early", home()), an_id("a document of another pack"));
    let _: NoteState = vault.owner(verbs::SEAL, &NoteNamed { note: sealed }, home());
    fn as_the_real_form<S: serde::Serialize, R: serde::Serialize + serde::de::DeserializeOwned>(stand_in: &S) -> R {
        let bytes = postcard::to_allocvec(stand_in).expect("plain data");
        let real: R = postcard::from_bytes(&bytes).expect("the stand-in's form reads as the real pack's");
        assert_eq!(postcard::to_allocvec(&real).expect("plain data"), bytes, "and encodes to the same bytes");
        real
    }
    let edit = |document: DocumentId| -> EditArgs { as_the_real_form(&an_edit(document, note_key(open))) };
    let whole = |entity| -> WriteWholeArgs { as_the_real_form(&a_whole_text(entity)) };
    let stopped_by_the_hook = |answer: CallAnswer| match answer {
        CallAnswer::Refused { refusal, .. } if refusal.word.as_str() == "gate.skipped_by_hook" => Some(refusal),
        _ => None,
    };
    let head = |entity| DocumentId::head(EntityId(entity));
    let fork = DocumentId { entity: EntityId(sealed), fork: Some(OpId::of(&[b"a fork"])) };
    for document in [head(no_note), head(open), fork] {
        let stopped = stopped_by_the_hook(vault.owner_answer(REAL_EDIT, &edit(document), home()));
        assert!(stopped.is_none(), "an edit of {document:?} is not the hook's to stop: {stopped:?}");
    }
    for entity in [no_note, open] {
        let stopped = stopped_by_the_hook(vault.owner_answer(REAL_WRITE_WHOLE, &whole(entity), home()));
        assert!(stopped.is_none(), "{stopped:?}");
    }
    let stopped_edit = stopped_by_the_hook(vault.owner_answer(REAL_EDIT, &edit(head(sealed)), home())).expect("the hook stops an edit of the sealed head");
    let stopped_whole = stopped_by_the_hook(vault.owner_answer(REAL_WRITE_WHOLE, &whole(sealed), home())).expect("the hook stops a whole write of the sealed head");
    assert!(stopped_edit.why.starts_with(words::SEALED.as_str()) && stopped_whole.why.starts_with(words::SEALED.as_str()), "{stopped_edit} / {stopped_whole}");
}
