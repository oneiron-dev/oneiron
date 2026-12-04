//! A turn of a landed document, named by its bytes. An import lands a history as ONE text document, one block
//! between blank lines for each turn; a block's id is the fingerprint of its bytes. So a reference to a turn can
//! only ever read back the bytes it named: a document that changed at that block no longer holds the segment.

use core_pack_api::base::fingerprint::{Id, Purpose};

const SEGMENT: Purpose = Purpose::new("persona.turn.segment");

/// The blocks of a document's text between blank lines, in the document's order.
pub fn blocks(text: &str) -> impl Iterator<Item = &str> {
    text.split("\n\n").filter(|block| !block.trim().is_empty())
}

/// The id of one block: the fingerprint of its bytes.
pub fn segment_id(block: &str) -> Id {
    Id::of(SEGMENT, &[block.as_bytes()])
}

/// The block of `text` that `segment` names.
pub fn block_of<'a>(text: &'a str, segment: &Id) -> Option<&'a str> {
    blocks(text).find(|block| &segment_id(block) == segment)
}

/// THE QUOTE DOOR: where `words` sit in `block`, byte for byte, as (start, length). `None` when they are no part of
/// it: one changed byte, a changed space or another case is another text.
pub fn span_of(block: &str, words: &str) -> Option<(u32, u32)> {
    let at = block.find(words).filter(|_| !words.is_empty())?;
    Some((u32::try_from(at).ok()?, u32::try_from(words.len()).ok()?))
}

/// The bytes of `block` at a stored span.
pub fn at_span(block: &str, start: u32, len: u32) -> Option<&str> {
    block.get(start as usize..(start as usize).checked_add(len as usize)?)
}
