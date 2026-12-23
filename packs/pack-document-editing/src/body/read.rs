//! `documents.read` and `documents.anchor` (PORT of the old `crates/oneiron/src/entity_doc/pins.rs`, lines 35 to
//! 62, 244 to 376 and 476 to 480). Every text is a read of the core's through this act's view: a reader who is
//! not shown the entity is given no text, no fork's row, no proposal's reason and no version tree.

use super::edit::{refusal_of, sealed};
use super::{Act, encode, layout, preset};
use crate::anchor_resolution::{AnchorResolution, check_quote_at_version, resolve_anchor};
use crate::anchored_edit::{AnchorRefusal, quote_hash, quote_of_span};
use crate::forms::{
    Anchor, AnchorArgs, AnchorSeen, DocumentSeen, HeadMoveRow, ProposalRow, ProposalSeen, ReadArgs,
    TextSeen,
};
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

fn text(act: &Act, document: DocumentId, at: Option<&Version>) -> Result<TextSeen, Refusal> {
    Ok(seen(document, act.text(document, at)?))
}

pub(super) fn read(act: &Act, args: ReadArgs) -> Result<Answer, Refusal> {
    match args {
        ReadArgs::Text { document, at } => {
            // The entity's row first: one answer for an entity that is not there and one that is not shown.
            act.entity(document.entity)?;
            act.line_is_read(document)?;
            answer(&DocumentSeen::Text(text(act, document, at.as_ref())?))
        }
        ReadArgs::ForkAgainstHead { fork } => {
            act.entity(fork.entity)?;
            let row = act.line_is_read(fork)?.ok_or_else(|| Refusal::new(words::NOT_A_FORK, "the document named is the head, not a fork"))?;
            // The fork in force of a shipped text is itself the line the others are read against: it is read against the
            // one it was opened from.
            let (home, from) = (act.home(fork.entity)?, act.opened_from(fork));
            let head = if home == fork { from } else { home };
            answer(&DocumentSeen::ForkAgainstHead { fork: text(act, fork, None)?, head: text(act, head, None)?, base: text(act, from, Some(&row.base))?, state: row.state })
        }
        ReadArgs::Tree { entity, archived } => {
            act.entity(entity)?;
            let head = act.text(act.home(entity)?, None)?.version;
            let forks = act.forks_of(entity)?.into_iter();
            let forks = forks.filter(|f| archived || !f.state.is_archived());
            let forks = forks.map(|f| f.seen()).collect();
            let proposals = act.rows_of::<ProposalRow>(&kinds::PROPOSAL, entity).into_iter().map(|p| ProposalSeen { proposal: p.proposal, opener: p.opener, reason: p.reason }).collect();
            let head_moves = act.rows_of::<HeadMoveRow>(&kinds::HEAD_MOVE, entity).into_iter().map(|m| m.seen()).collect();
            answer(&DocumentSeen::Tree { head, forks, proposals, head_moves })
        }
        ReadArgs::Layout { document, at, text_at } => {
            let document = document.document();
            let (_, kind) = act.entity(document.entity)?;
            let row = act.line_is_read(document)?;
            answer(&DocumentSeen::Layout(layout::seen(act, &kind, row, document, (at.as_ref(), text_at.as_ref()))?))
        }
        ReadArgs::File(file) => answer(&DocumentSeen::File(preset::seen(act, file)?)),
    }
}

pub(super) fn anchor(act: &Act, args: AnchorArgs) -> Result<Answer, Refusal> {
    match args {
        AnchorArgs::Make { document, at, start, end } => {
            act.entity(document.entity)?;
            act.line_is_read(document)?;
            let read = act.text(document, at.as_ref())?;
            let (start, end) = (start as usize, end as usize);
            let quote = quote_of_span(&read.text, start, end).map_err(refusal_of)?;
            let quote_hash = quote_hash(&quote);
            answer(&AnchorSeen::Made(Anchor { document, from: read.cursor(start), to: read.cursor(end), version: read.version, quote, quote_hash }))
        }
        AnchorArgs::Resolve { anchor, document, at } => {
            let quote = sealed(&anchor)?;
            act.entity(document.entity)?;
            act.line_is_read(document)?;
            // The old order: the anchor's document first. Then its quote must have stood at its OWN version (old
            // lines 244 to 262): a sealed quote that was never at the anchor's span is no anchor, refused as
            // detached and never resolved. The anchor's own line is read only as any line is: not an archived fork.
            if anchor.document.entity != document.entity {
                return Err(refusal_of(AnchorRefusal::AnotherDocument));
            }
            act.line_is_read(anchor.document)?;
            let own = act.text(anchor.document, Some(&anchor.version))?;
            let at_its_version = own.offset(&anchor.from).zip(own.offset(&anchor.to)).ok_or_else(|| refusal_of(AnchorRefusal::QuoteNotAtVersion))?;
            check_quote_at_version(&own.text, at_its_version, quote).map_err(refusal_of)?;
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
