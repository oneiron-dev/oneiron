//! The mends of the door run's first reading (its HIGH lines 7 to 11), each proved through the base host and the
//! real Gate: a whole text that rewrites no text it did not change, an agent that writes text with a source that
//! fits it, a version that is read only on its own line, an undo that copies no unsourced words, and a proposal an
//! agent opened that the same agent does not settle.

use crate::{home, page, vault};
use core_gate::ReceiptEnd;
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::powers;
use core_pack_api::document::{DocumentId, Version};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_document_editing::forms::{
    AcceptArgs, AcceptHow, Anchor, AnchorArgs, AnchorSeen, AnchoredEdit, DocumentSeen, EditArgs,
    Edited, ForkArgs, Forked, Placement, ReadArgs, Settled, UndoAcceptArgs, WriteWholeArgs,
};
use pack_document_editing::{PACK, verbs};
use proofs_host::{LetIn, Vault, decode, done, refused};

const TEXT: &str = "the heron stood in the shallows at dawn";

fn by<T: serde::Serialize, O: serde::de::DeserializeOwned>(vault: &mut Vault, who: Option<&LetIn>, verb: Name, args: &T) -> O {
    match who {
        None => vault.owner(verb, args, home()),
        Some(person) => {
            let answer = vault.call_as(&person.key, verb.clone(), args, home());
            decode(&done(answer, &verb).0)
        }
    }
}

fn text_of(vault: &mut Vault, document: DocumentId, at: Option<Version>) -> (String, Version) {
    match by(vault, None, verbs::READ, &ReadArgs::Text { document, at }) {
        DocumentSeen::Text(seen) => (seen.text, seen.version),
        other => panic!("a text read answers a text: {other:?}"),
    }
}

fn anchor(vault: &mut Vault, who: Option<&LetIn>, document: DocumentId, start: u32, end: u32) -> Anchor {
    match by(vault, who, verbs::ANCHOR, &AnchorArgs::Make { document, at: None, start, end }) {
        AnchorSeen::Made(anchor) => anchor,
        other => panic!("an anchor is made: {other:?}"),
    }
}

fn replace(document: DocumentId, anchor: Anchor, text: &str, sources: Vec<RowKey>) -> EditArgs {
    EditArgs { document, edits: vec![AnchoredEdit { placement: Placement::ReplaceQuotedSpan, anchor, text: text.into() }], sources }
}

fn whole(head: DocumentId, base: Option<Version>, text: &str) -> WriteWholeArgs {
    WriteWholeArgs { entity: head.entity, base, text: text.into(), proposal: None, reason: None, sources: Vec::new() }
}

/// What ran in the ticks after an answer: of each receipt of `verb` that did not end held, its end and its word.
fn ran(vault: &mut Vault, verb: &Name) -> Vec<(ReceiptEnd, Option<String>)> {
    let (receipts, _) = vault.ticks_and_refusals(8);
    receipts.iter().filter(|r| &r.verb == verb && r.end != ReceiptEnd::Held).map(|r| (r.end, r.word.as_ref().map(|w| w.as_str().to_string()))).collect()
}

/// Guard for `sources_of_words` (`of.not_shown > 0`): an edit on the head cites a source row, a
/// fork replaces those words and is accepted, then the source is archived so the document and head
/// move stay shown while the source is not. `documents.undo_accept` reaches `of.not_shown > 0` and
/// refuses with `documents.restored_text_sources_not_shown` (never an earlier `documents.not_shown`
/// and never an unsourced copy), and erasing the source with the body off leaves the marker in no
/// table and no large bytes.
#[test]
fn undo_accept_refuses_when_a_restored_source_is_not_shown_and_erase_leaves_no_copy() {
    let mut vault = vault();
    let head = page(&mut vault, "heron", TEXT);
    let source = page(&mut vault, "source", "a note");
    let source_key = RowKey::by_id(TABLE_ENTITY, source.entity.id());
    let dawn = anchor(&mut vault, None, head, 35, 39);
    let _: Edited = by(
        &mut vault,
        None,
        verbs::EDIT,
        &replace(
            head,
            dawn,
            "UNSHOWN-SOURCE-MARKER",
            vec![source_key.clone()],
        ),
    );
    let forked: Forked = by(
        &mut vault,
        None,
        verbs::FORK,
        &ForkArgs {
            entity: head.entity,
            at: None,
            proposal: None,
            reason: None,
        },
    );
    let marker = anchor(&mut vault, None, forked.fork, 35, 56);
    assert_eq!(marker.quote, "UNSHOWN-SOURCE-MARKER");
    let _: Edited = by(
        &mut vault,
        None,
        verbs::EDIT,
        &replace(forked.fork, marker, "dusk", Vec::new()),
    );
    let merged: Settled = by(
        &mut vault,
        None,
        verbs::ACCEPT,
        &AcceptArgs::Fork {
            fork: forked.fork,
            how: AcceptHow::Merge,
        },
    );
    let head_move = merged.forks[0]
        .head_move
        .expect("a merge moves the head");
    let undo = UndoAcceptArgs {
        entity: head.entity,
        head_move,
    };
    // Archive the source row: the head, fork and head move stay shown to the caller, while
    // `sources_of` counts the archived source under `not_shown`.
    let archive_frame = ActInput {
        place: Some(home()),
        args: postcard::to_allocvec(&source_key).expect("plain data"),
        ..ActInput::default()
    };
    done(
        vault.owner_frame(powers::ARCHIVE, archive_frame, home()),
        &powers::ARCHIVE,
    );
    assert_eq!(
        text_of(&mut vault, head, None).0,
        "the heron stood in the shallows at dusk",
        "the head is still shown after the source is archived"
    );
    let answer = vault.owner_answer(verbs::UNDO_ACCEPT, &undo, home());
    assert_eq!(
        refused(answer).word.as_str(),
        "documents.restored_text_sources_not_shown",
        "the undo must refuse when a restored word's source is not shown"
    );
    assert_eq!(
        text_of(&mut vault, head, None).0,
        "the heron stood in the shallows at dusk",
        "the refused undo wrote nothing"
    );
    // End-to-end consequence: erasing the archived source with the body off leaves no copy of the
    // marker.
    done(
        vault.owner_answer(
            core_pack::verbs::SWITCH_OFF,
            &PACK,
            core_vault::log::log_place(),
        ),
        &core_pack::verbs::SWITCH_OFF,
    );
    vault.erase_confirmed(&source_key, home());
    (0..8)
        .find_map(|_| {
            vault
                .ticks(1)
                .into_iter()
                .find(|receipt| receipt.changed.contains(&source_key))
        })
        .expect("the erase is committed within eight ticks");
    assert_eq!(
        vault.tables_holding(b"UNSHOWN-SOURCE-MARKER"),
        Vec::<String>::new(),
        "no table holds the marker after erasing its source"
    );
    assert_eq!(
        vault.large_bytes_holding(b"UNSHOWN-SOURCE-MARKER"),
        Vec::<String>::new(),
        "no large bytes hold the marker after erasing its source"
    );
}
