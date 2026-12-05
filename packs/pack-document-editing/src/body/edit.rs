//! `documents.edit` and `documents.write_whole` (PORT of the old `crates/oneiron/src/entity_doc/verbs.rs`): the
//! rules are `anchored_edit`'s; the cursors, the versions and the one operation are the core's.

use super::forks::open_fork;
use super::{Act, OffsetsOfARead, done, over_bound};
use crate::anchored_edit::{AnchorRefusal, CharIndex, DiffRun, EarlierEditsOfTheCall, EditPlacement, SealedQuote, WholeTextRoute, landed_spans, plan_anchored_edit, quote_hash, route_whole_text, whole_text_says_new};
use crate::forms::{Anchor, AnchoredEdit, EDITS_IN_ONE_CALL, EditArgs, Edited, ForkState, Placement, SOURCES_IN_ONE_CALL, Span, TEXT_BYTES, WholeWritten, WriteWholeArgs};
use crate::{keys, receipts, verbs, words};
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;
use core_pack_api::document::{DocumentId, DocumentRead, TextChange};
use core_pack_api::rows::store::Batch;

/// The word an anchor's refusal ends in. A span that no longer reads its quote, cursors that crossed, and a quote
/// that was never at the anchor's version are all a detached anchor: the caller holds the original quote.
pub(super) fn refusal_of(why: AnchorRefusal) -> Refusal {
    match why {
        AnchorRefusal::SpanOutOfBounds => Refusal::new(words::SPAN_OUT_OF_BOUNDS, "the span starts after its end, or ends past the text"),
        AnchorRefusal::AnotherDocument => Refusal::new(words::ANOTHER_DOCUMENT, "the anchor names another entity's document"),
        AnchorRefusal::Drifted | AnchorRefusal::QuotedSpanChanged | AnchorRefusal::QuoteNotAtVersion => {
            Refusal::new(words::ANCHOR_DETACHED, "the anchor's span no longer reads its quote: read the document again; the original quote is in the anchor sent")
        }
    }
}

/// The smallest ONE change that turns `base` into `text`: the characters `start..end` of `base` (Unicode scalars)
/// are replaced by the answer's text. Two passes, each over the shorter text at most; the core makes the change.
pub(crate) fn smallest_change(base: &str, text: &str) -> (usize, usize, String) {
    let (base, text): (Vec<char>, Vec<char>) = (base.chars().collect(), text.chars().collect());
    let prefix = base.iter().zip(&text).take_while(|(a, b)| a == b).count();
    let suffix = base[prefix..].iter().rev().zip(text[prefix..].iter().rev()).take_while(|(a, b)| a == b).count();
    (prefix, base.len() - suffix, text[prefix..text.len() - suffix].iter().collect())
}

/// The change of a whole text, as the core takes it: between two cursors of the read it was found against.
pub(super) fn change_to(read: &DocumentRead, text: &str) -> TextChange {
    let (start, end, insert) = smallest_change(&read.text, text);
    TextChange { from: read.cursor(start), to: read.cursor(end), insert }
}

/// A span of a text at a version, as a form names it. A text past the form's count of characters is refused.
fn span((start, end): (usize, usize)) -> Result<Span, Refusal> {
    let fits = |at: usize| u32::try_from(at).map_err(|_| over_bound("the text after the edit"));
    Ok(Span { start: fits(start)?, end: fits(end)? })
}

/// An anchor is sealed by its quote: one whose hash does not prove its quote is no anchor of this pack's making
/// (old `pins.rs` line 33, FIX 853), whatever it would be used for.
pub(super) fn sealed(anchor: &Anchor) -> Result<SealedQuote<'_>, Refusal> {
    if anchor.quote.len() > TEXT_BYTES {
        return Err(over_bound("the quote of an anchor"));
    }
    if quote_hash(&anchor.quote) != anchor.quote_hash {
        return Err(Refusal::new(words::INPUT_UNREADABLE, "the anchor's hash does not prove its quote: make the anchor with documents.anchor"));
    }
    Ok(SealedQuote { text: &anchor.quote, hash: &anchor.quote_hash })
}

/// The ceiling on the rows one call names as its sources.
pub(super) fn sources_fit(sources: &[core_pack_api::rows::store::RowKey]) -> Result<(), Refusal> {
    if sources.len() > SOURCES_IN_ONE_CALL { Err(over_bound("the number of sources in one call")) } else { Ok(()) }
}

/// A fork that takes an edit is open; the head takes one always.
fn open_line(act: &Act, document: DocumentId) -> Result<(), Refusal> {
    if document.fork.is_some() && act.fork_row(document)?.state != ForkState::Open {
        return Err(Refusal::new(words::FORK_NOT_OPEN, "the fork is settled or archived: documents.reopen opens an archived fork again"));
    }
    Ok(())
}

pub(super) fn edit(act: &Act, args: EditArgs) -> Result<Answer, Refusal> {
    if args.edits.len() > EDITS_IN_ONE_CALL {
        return Err(over_bound("the number of edits in one call"));
    }
    if args.edits.iter().any(|e| e.text.len() > TEXT_BYTES) {
        return Err(over_bound("the text of an edit"));
    }
    sources_fit(&args.sources)?;
    let (_, kind) = act.entity(args.document.entity)?;
    open_line(act, args.document)?;
    let live = act.text(args.document, None)?;
    // The read is walked once for the call, for the cursors its edits name: each edit's span and quote are then
    // look-ups, not walks of the text.
    let cursors = args.edits.iter().flat_map(|e| [&e.anchor.from, &e.anchor.to]);
    let offsets = OffsetsOfARead::of(&live, cursors.clone());
    let chars = CharIndex::at(&live.text, cursors.filter_map(|cursor| offsets.of_cursor(cursor)));
    let (mut changes, mut taken_out, mut plans) = (Vec::new(), Vec::new(), Vec::new());
    // The old verb applied the edits of a call one after another: a later edit whose anchor an earlier one had
    // changed rolled the whole set back. All are planned on one read here, so that is asked of the earlier ones.
    let mut earlier = EarlierEditsOfTheCall::default();
    for AnchoredEdit { placement, anchor, text } in &args.edits {
        let quote = sealed(anchor)?;
        // The old order: the anchor's document first, then its span, then (for a replace) its quote.
        if anchor.document.entity != args.document.entity {
            return Err(refusal_of(AnchorRefusal::AnotherDocument));
        }
        // A cursor that is no character of the live text gives no span: the anchor is detached.
        let detached = || refusal_of(AnchorRefusal::QuotedSpanChanged);
        let span = (offsets.of_cursor(&anchor.from).ok_or_else(detached)?, offsets.of_cursor(&anchor.to).ok_or_else(detached)?);
        if earlier.changed_the_anchor(span, *placement == Placement::ReplaceQuotedSpan) {
            return Err(detached());
        }
        let placement = match placement {
            Placement::ReplaceQuotedSpan => EditPlacement::ReplaceQuotedSpan,
            Placement::InsertAfterAnchor => EditPlacement::InsertAfterAnchor,
            Placement::AppendToSection => EditPlacement::AppendToSection,
        };
        let plan = plan_anchored_edit(placement, (&anchor.document.entity, &args.document.entity), span, quote, &chars, text).map_err(refusal_of)?;
        let replaces = placement == EditPlacement::ReplaceQuotedSpan;
        taken_out.push(if replaces { anchor.quote.clone() } else { String::new() });
        // A replace by the very text it replaced says nothing new: no change is made for it.
        if plan.landed_at.is_some() {
            earlier.note(&plan);
            changes.push(TextChange { from: live.cursor(plan.delete.0), to: live.cursor(plan.delete.1), insert: text.clone() });
        }
        plans.push((plan, text.chars().count()));
    }
    let said_new = plans.iter().map(|(plan, _)| plan.landed_at.is_some()).collect();
    // Where each text stands at the version after: the edits are made on the line as it stands, so that version
    // is this read and the one operation, and the inverse edit can be made from the answer alone.
    let landed = landed_spans(&plans).into_iter().map(|at| at.map(span).transpose()).collect::<Result<Vec<_>, _>>()?;
    let (after, batch) = match changes.is_empty() {
        // Nothing new was said: no operation, and the receipt ends in no word of this pack's.
        true => return done(&Edited { document: args.document, before: live.version.clone(), after: live.version, taken_out, said_new, landed }, Batch::new(), None),
        // Several edits of one call are ONE operation of the core's, however many: all land or none (FIX 9848).
        // The operation names the rows its writer read for it (FIX 7790).
        false => act.memory.edit(act.view, &kind, &act.writer(), args.document, &live.version, changes, act.source(), &args.sources)?,
    };
    done(&Edited { document: args.document, before: live.version, after, taken_out, said_new, landed }, batch, Some(receipts::EDITED))
}

pub(super) fn write_whole(act: &Act, args: WriteWholeArgs) -> Result<Answer, Refusal> {
    if args.text.len() > TEXT_BYTES {
        return Err(over_bound("the whole text"));
    }
    sources_fit(&args.sources)?;
    let head = DocumentId::head(args.entity);
    let (place, kind) = act.entity(args.entity)?;
    let base = act.text(head, args.base.as_ref())?;
    if !whole_text_says_new(&args.text, &base.text) {
        return done(&WholeWritten::SaysNothingNew, Batch::new(), None);
    }
    let wait = act.body.setting(act.cx, &keys::DIFF_WAIT).as_int().unwrap_or(0).clamp(0, i64::from(u32::MAX)) as u32;
    // CHOICE[DOCED-8]: a body has no clock. The one change found here is two passes over the text and always
    // finishes, so of the wait only 0 is read: the whole text is kept as a rewrite fork at once.
    // The writer's power over the head was judged before this body ran (the verb's own name). The choice of a fork
    // for a caller with no power over the head is the core's document policy, not built: such a caller is refused
    // or held at the Gate.
    match route_whole_text(wait, |_| DiffRun::Finished, true) {
        WholeTextRoute::MergeIntoHead => {
            // The change is made on the version the writer read: an edit made on the head since stands beside it.
            let (start, end, insert) = smallest_change(&base.text, &args.text);
            let put_in = insert.chars().count();
            // Where the text stands at the version after is known here only when it was written on the head as it
            // stood: beside later edits its place is the core's to say (need DOCED-LANDED).
            let on_the_head_as_it_stood = args.base.is_none() || act.text(head, None)?.version == base.version;
            let landed = if on_the_head_as_it_stood { Some(span((start, start + put_in))?) } else { None };
            let change = TextChange { from: base.cursor(start), to: base.cursor(end), insert };
            let (after, batch) = act.memory.edit(act.view, &kind, &act.writer(), head, &base.version, vec![change], act.source(), &args.sources)?;
            done(&WholeWritten::MergedIntoHead { before: base.version, after, took: span((start, end))?, landed }, batch, Some(receipts::EDITED))
        }
        WholeTextRoute::ProposedFork | WholeTextRoute::RewriteFork => {
            // The whole text that is not turned into a small change in time joins the caller's proposal (old
            // lines 271 to 276). The head is not written: the answer names the verb that takes the fork back.
            let (fork, batch) = open_fork(act, (&place, &kind), args.entity, &base, args.proposal, args.reason, Some((&args.text, &args.sources)))?;
            done(&WholeWritten::RewriteFork { fork, taken_back_by: verbs::WITHDRAW }, batch, Some(receipts::REWRITE_FORKED))
        }
    }
}
