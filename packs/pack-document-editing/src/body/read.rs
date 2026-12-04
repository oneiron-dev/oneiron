//! `documents.read` and `documents.anchor` (PORT of the old `crates/oneiron/src/entity_doc/pins.rs`, lines 35 to
//! 62, 244 to 376 and 476 to 480). Every text is a read of the core's through this act's view: a reader who is
//! not shown the entity is given no text, no fork's row, no proposal's reason and no version tree.

use super::edit::refusal_of;
use super::{Act, encode};
use crate::anchor_resolution::{AnchorResolution, resolve_anchor};
use crate::anchored_edit::{quote_hash, quote_of_span};
use crate::forms::{Anchor, AnchorArgs, AnchorSeen, DocumentSeen, FORKS_IN_ONE_ACT, ForkRow, HeadMoveRow, ProposalRow, ProposalSeen, ReadArgs, TextSeen};
use crate::{kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;
use core_pack_api::document::{DocumentId, DocumentRead, Version};

fn seen(document: DocumentId, read: DocumentRead) -> TextSeen {
    TextSeen { document, version: read.version, text: read.text, skipped: read.skipped.len() as u32, waiting: read.waiting.len() as u32 }
}

fn answer(seen: &impl serde::Serialize) -> Result<Answer, Refusal> {
    Ok(Answer { output: encode(seen), ..Answer::default() })
}

/// A line that is read: the head, or a fork whose row this act is shown and that is not archived. The text of a
/// rejected or a withdrawn fork is kept by the core and is read again after `documents.reopen`.
fn readable(act: &Act, document: DocumentId) -> Result<Option<ForkRow>, Refusal> {
    if document.fork.is_none() {
        return Ok(None);
    }
    let row = act.fork_row(document)?;
    if row.state.is_archived() {
        return Err(Refusal::new(words::FORK_NOT_OPEN, "the fork is archived: documents.reopen opens it again and its text is read again"));
    }
    Ok(Some(row))
}

fn text(act: &Act, document: DocumentId, at: Option<&Version>) -> Result<TextSeen, Refusal> {
    Ok(seen(document, act.text(document, at)?))
}

pub(super) fn read(act: &Act, args: ReadArgs) -> Result<Answer, Refusal> {
    match args {
        ReadArgs::Text { document, at } => {
            // The entity's row first: one answer for an entity that is not there and one that is not shown.
            act.entity(document.entity)?;
            readable(act, document)?;
            answer(&DocumentSeen::Text(text(act, document, at.as_ref())?))
        }
        ReadArgs::ForkAgainstHead { fork } => {
            act.entity(fork.entity)?;
            let row = readable(act, fork)?.ok_or_else(|| Refusal::new(words::NOT_A_FORK, "the document named is the head, not a fork"))?;
            let head = DocumentId::head(fork.entity);
            answer(&DocumentSeen::ForkAgainstHead { fork: text(act, fork, None)?, head: text(act, head, None)?, base: text(act, row.from, Some(&row.base))?, state: row.state })
        }
        ReadArgs::Tree { entity, archived } => {
            act.entity(entity)?;
            let head = act.text(DocumentId::head(entity), None)?.version;
            let forks = act.rows_of::<ForkRow>(&kinds::FORK, entity, usize::MAX).into_iter().filter(|f| archived || !f.state.is_archived()).take(FORKS_IN_ONE_ACT).map(|f| f.seen()).collect();
            let proposals = act.rows_of::<ProposalRow>(&kinds::PROPOSAL, entity, FORKS_IN_ONE_ACT).into_iter().map(|p| ProposalSeen { proposal: p.proposal, opener: p.opener, reason: p.reason }).collect();
            let head_moves = act.rows_of::<HeadMoveRow>(&kinds::HEAD_MOVE, entity, FORKS_IN_ONE_ACT).into_iter().map(|m| m.seen()).collect();
            answer(&DocumentSeen::Tree { head, forks, proposals, head_moves })
        }
    }
}

pub(super) fn anchor(act: &Act, args: AnchorArgs) -> Result<Answer, Refusal> {
    match args {
        AnchorArgs::Make { document, at, start, end } => {
            act.entity(document.entity)?;
            readable(act, document)?;
            let read = act.text(document, at.as_ref())?;
            let (start, end) = (start as usize, end as usize);
            let quote = quote_of_span(&read.text, start, end).map_err(refusal_of)?;
            let quote_hash = quote_hash(&quote);
            answer(&AnchorSeen::Made(Anchor { document, from: read.cursor(start), to: read.cursor(end), version: read.version, quote, quote_hash }))
        }
        AnchorArgs::Resolve { anchor, document, at } => {
            act.entity(document.entity)?;
            readable(act, document)?;
            let read = act.text(document, at.as_ref())?;
            // Where the anchor's cursors point at this version is the core's answer; a cursor that is no character
            // of the version gives no span.
            let resolved = read.offset(&anchor.from).zip(read.offset(&anchor.to));
            let seen = match resolve_anchor((&anchor.document.entity, &document.entity), resolved, &read.text, &anchor.quote).map_err(refusal_of)? {
                AnchorResolution::Live { start, end, quote } => AnchorSeen::Live { version: read.version, start: start as u32, end: end as u32, quote },
                // Detached: the original quote is kept and answered.
                AnchorResolution::Detached => AnchorSeen::Detached { version: read.version, quote: anchor.quote },
            };
            answer(&seen)
        }
    }
}
