//! A turn of a landed document, named by its bytes. An import lands a history as ONE text document, one block
//! between blank lines for each turn; a block's id is the fingerprint of its bytes. So a reference to a turn can
//! only ever read back the bytes it named: a document that changed at that block no longer holds the segment.

use crate::forms::TurnRef;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::store::RowKey;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::Rc;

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

/// One landed document as it was read ONCE: the version of its row, its text, and where each block sits, by its
/// segment id. Two blocks with the same bytes are one segment: the first stands for both.
pub struct Landed {
    pub version: Id,
    text: String,
    at: BTreeMap<Id, Range<usize>>,
}

impl Landed {
    pub fn new(version: Id, text: String) -> Landed {
        let mut at = BTreeMap::new();
        for block in blocks(&text) {
            let start = block.as_ptr() as usize - text.as_ptr() as usize;
            at.entry(segment_id(block)).or_insert(start..start + block.len());
        }
        Landed { version, text, at }
    }

    /// The block `segment` names.
    pub fn block(&self, segment: &Id) -> Option<&str> {
        self.text.get(self.at.get(segment)?.clone())
    }

    /// Every block with its segment id, in the document's order.
    pub fn blocks(&self) -> impl Iterator<Item = (Id, &str)> {
        blocks(&self.text).map(|block| (segment_id(block), block))
    }
}

/// Reads one document through the act's view: the version of its row and its whole text.
type Load<'a> = dyn Fn(&RowKey) -> Option<(Id, String)> + 'a;

/// The documents ONE call names. Each is read once, through `load`, however many references name it, and its blocks
/// are found by their id: a list over a long session costs one read of its document, not one for each reference.
pub struct Shelf<'a> {
    load: Box<Load<'a>>,
    held: RefCell<BTreeMap<RowKey, Option<Rc<Landed>>>>,
}

impl<'a> Shelf<'a> {
    pub fn new(load: impl Fn(&RowKey) -> Option<(Id, String)> + 'a) -> Shelf<'a> {
        Shelf { load: Box::new(load), held: RefCell::default() }
    }

    /// The document at `key`, as `load` gave it the first time it was asked for in this call.
    pub fn document(&self, key: &RowKey) -> Option<Rc<Landed>> {
        if let Some(held) = self.held.borrow().get(key) {
            return held.clone();
        }
        let read = (self.load)(key).map(|(version, text)| Rc::new(Landed::new(version, text)));
        self.held.borrow_mut().insert(key.clone(), read.clone());
        read
    }

    /// The bytes of a turn a stored row names, read now. The segment is the fingerprint of the bytes, so whatever
    /// version the document has now, the answer is the bytes that were named or nothing.
    pub fn turn(&self, turn: &TurnRef) -> Option<String> {
        self.document(&turn.document)?.block(&turn.segment).map(str::to_owned)
    }

    /// The bytes of a turn a WRITE names: the document as shown, at the version named.
    pub fn turn_at_its_version(&self, turn: &TurnRef) -> Option<String> {
        self.document(&turn.document).filter(|landed| landed.version == turn.version)?.block(&turn.segment).map(str::to_owned)
    }
}
