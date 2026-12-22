//! The hook `notes.sealed_head`, run by the real Gate before the real calls of the pack `document-editing`.

use crate::laboratory::*;
use core_gate::types::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::document::{DocumentId, OpId, TextCursor, Version};
use core_pack_api::rows::memory::EntityId;
use pack_document_editing::forms::{Anchor, AnchoredEdit, EditArgs, Placement, WriteWholeArgs};
use pack_document_editing::verbs::{EDIT, WRITE_WHOLE};
use pack_notes::{verbs, words};
use proofs_host::Build;

/// Why the hook stopped the call; `None` when the call went on past it, whatever became of it then.
fn stopped(answer: CallAnswer) -> Option<String> {
    match answer {
        CallAnswer::Refused { refusal, .. } => {
            (refusal.word.as_str() == "gate.skipped_by_hook").then_some(refusal.why)
        }
        _ => None,
    }
}

#[test]
fn fix_2401_before_the_real_pack_document_editing_an_edit_of_a_sealed_notes_head_is_skipped_with_notes_sealed_and_an_edit_of_a_document_that_is_no_note_of_an_unsealed_note_and_of_a_fork_is_not_stopped_by_the_hook()
 {
    let documents = pack_document_editing::declaration();
    let build = Build::default().with_pack(documents, pack_document_editing::body());
    let mut n = Notes::beside(build);
    let open = n.write(None, &note("handoff", "Open", "water the seedlings"));
    let sealed = n.write(None, &note("handoff", "Shut", "the frost came early"));
    n.status(None, verbs::SEAL, sealed);
    let mut edit = |document| {
        let end = TextCursor { after: None };
        let anchor = Anchor {
            document,
            version: Version::default(),
            from: end,
            to: end,
            quote: String::new(),
            quote_hash: [0; 32],
        };
        let (placement, text) = (Placement::InsertAfterAnchor, "one more line".into());
        let edits = vec![AnchoredEdit {
            placement,
            anchor,
            text,
        }];
        let sources = vec![key(open)];
        let edit = EditArgs {
            document,
            edits,
            sources,
        };
        stopped(n.v.owner_answer(EDIT, &edit, home()))
    };
    let head = |note: Id| DocumentId::head(EntityId(note));
    let fork = Some(OpId::of(&[b"a fork"]));
    for free in [
        head(id("no note")),
        head(open),
        DocumentId {
            fork,
            ..head(sealed)
        },
    ] {
        assert_eq!(edit(free), None);
    }
    let why = edit(head(sealed)).unwrap();
    assert!(
        why.starts_with(words::SEALED.as_str()) && why.contains("documents.fork"),
        "{why}"
    );
    let mut whole = |note: Id| {
        let whole = WriteWholeArgs {
            entity: EntityId(note),
            base: None,
            text: "all new".into(),
            proposal: Some(note),
            reason: Some("a rewrite".into()),
            sources: Vec::new(),
        };
        stopped(n.v.owner_answer(WRITE_WHOLE, &whole, home()))
    };
    assert_eq!(whole(open), None);
    assert!(whole(sealed).unwrap().starts_with(words::SEALED.as_str()));
    // A call whose leading id does not read could be an edit of a sealed head.
    for verb in [EDIT, WRITE_WHOLE] {
        let args = vec![0xff; 3];
        let torn = ActInput {
            args,
            ..ActInput::default()
        };
        let why = stopped(n.v.owner_frame(verb, torn, home())).unwrap();
        assert!(why.starts_with(words::EDIT_UNREADABLE.as_str()), "{why}");
    }
}
