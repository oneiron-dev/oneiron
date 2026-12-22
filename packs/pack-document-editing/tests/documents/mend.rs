//! The mends of the door run's first reading (its HIGH lines 7 to 11), each proved through the base host and the
//! real Gate: a whole text that rewrites no text it did not change, an agent that writes text with a source that
//! fits it, a version that is read only on its own line, an undo that copies no unsourced words, and a proposal an
//! agent opened that the same agent does not settle.

use crate::{home};
use core_gate::ReceiptEnd;
use core_pack_api::base::register::Name;
use core_pack_api::document::{DocumentId, Version};
use core_pack_api::rows::store::RowKey;
use pack_document_editing::forms::{
    Anchor, AnchorArgs, AnchorSeen, AnchoredEdit, DocumentSeen, EditArgs, Placement, ReadArgs,
    WriteWholeArgs,
};
use pack_document_editing::{verbs};
use proofs_host::{LetIn, Vault, decode, done};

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
