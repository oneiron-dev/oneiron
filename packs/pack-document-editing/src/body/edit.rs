//! `documents.edit` and `documents.write_whole` (PORT of the old `crates/oneiron/src/entity_doc/verbs.rs`): the
//! rules are `anchored_edit`'s; the cursors, the versions and the one operation are the core's.

use super::forks::open_fork;
use super::{layout, preset};
use super::{Act, OffsetsOfARead, done, over_bound};
use crate::anchored_edit::{AnchorRefusal, CharIndex, DiffRun, EarlierEditsOfTheCall, EditPlacement, SealedQuote, WholeTextRoute, landed_spans, plan_anchored_edit, quote_hash, route_whole_text, whole_text_says_new};
use crate::forms::{
    Anchor, AnchoredEdit, EDITS_IN_ONE_CALL, EditAnswer, EditArgs, EditCall, EditLayout, EditOf, Edited, EditedLayout, ForkState, Placement, RunWritten, SOURCES_IN_ONE_CALL, Span, TEXT_BYTES,
    WholeWritten, WriteWholeArgs,
};
use crate::{keys, receipts, verbs, words};
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;
use core_pack_api::document::{DocumentId, DocumentRead, TextChange, Version};
use core_pack_api::layout::{DocumentCut, DocumentEdits};
use core_pack_api::rows::store::{Batch, RowKey};
/// What differs between two texts, as the core tells it: one rule for a whole text here and for the text of a block.
pub(crate) use core_pack_api::rows::text_diff::{changed_runs, smallest_change};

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

/// The changes that turn the text of `read` into `text`, as the core takes them: one for each run that differs,
/// between two cursors of the read, and no change where a run is unchanged. A diff that is not finished gives the
/// one smallest change, and names the span of the read it writes again (`Some((start, end))`): its words are
/// copied, and the caller writes the change from their rows too.
pub(super) fn changes_to(read: &DocumentRead, text: &str) -> (Vec<TextChange>, Option<(usize, usize)>) {
    let chars: Vec<char> = text.chars().collect();
    match changed_runs(&read.text, text) {
        Some(runs) => (runs.into_iter().map(|run| TextChange { from: read.cursor(run.base.0), to: read.cursor(run.base.1), insert: chars[run.text.0..run.text.1].iter().collect() }).collect(), None),
        None => {
            let (start, end, insert) = smallest_change(&read.text, text);
            (vec![TextChange { from: read.cursor(start), to: read.cursor(end), insert }], Some((start, end)))
        }
    }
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

/// The ceilings of one call of edits: how many, the bytes of each new text, and how many sources.
pub(super) fn fits(mut texts: impl ExactSizeIterator<Item = usize>, sources: &[RowKey]) -> Result<(), Refusal> {
    if texts.len() > EDITS_IN_ONE_CALL {
        return Err(over_bound("the number of edits in one call"));
    }
    if texts.any(|bytes| bytes > TEXT_BYTES) {
        return Err(over_bound("the text of an edit"));
    }
    sources_fit(sources)
}

/// A fork that takes an edit is open; the head takes one always.
fn open_line(act: &Act, document: DocumentId) -> Result<(), Refusal> {
    if document.fork.is_some() && act.fork_row(document)?.state != ForkState::Open {
        return Err(Refusal::new(words::FORK_NOT_OPEN, "the fork is settled or archived: documents.reopen opens an archived fork again"));
    }
    Ok(())
}

/// The anchored edits of one call, planned on the line's text as it stands: the changes the core is asked for, and
/// what the answer says of each edit.
pub(super) struct Planned {
    pub changes: Vec<TextChange>,
    pub taken_out: Vec<String>,
    pub said_new: Vec<bool>,
    pub landed: Vec<Option<Span>>,
}

/// `known`: refuses a version an anchor names that is none of the line's.
pub(super) fn planned(args: &EditArgs, live: &DocumentRead, known: &dyn Fn(&Version) -> Result<(), Refusal>) -> Result<Planned, Refusal> {
    let mut known_versions = std::collections::BTreeSet::new();
    // The read is walked once for the call, for the cursors its edits name: each edit's span and quote are then
    // look-ups, not walks of the text.
    let cursors = args.edits.iter().flat_map(|e| [&e.anchor.from, &e.anchor.to]);
    let offsets = OffsetsOfARead::of(live, cursors.clone());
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
        // An anchor authorises an edit only from a version the target line knows (old `entity_doc/verbs.rs` lines
        // 438 to 474): each version the call's anchors name is read on that line, once (an operation no line holds,
        // or one of another line, is not shown). Whether it is above the line's history floor is the core's.
        if known_versions.insert(&anchor.version) {
            known(&anchor.version)?;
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
    Ok(Planned { changes, taken_out, said_new, landed })
}

pub(super) fn edit(act: &Act, args: EditOf) -> Result<Answer, Refusal> {
    let EditCall { plain: args, layout } = match args {
        EditOf::Document(call) => call,
        EditOf::File(args) => return preset::edit_file(act, args),
    };
    fits(args.edits.iter().map(|e| e.text.len()), &args.sources)?;
    let (_, kind) = act.entity(args.document.entity)?;
    open_line(act, args.document)?;
    if let Some(EditLayout::TakeBack { before, after }) = &layout {
        return layout::take_back(act, &kind, &args, before, after);
    }
    let live = act.text(args.document, None)?;
    let known = |at: &Version| act.text(args.document, Some(at)).map(|_| ());
    let Planned { changes, taken_out, said_new, landed } = planned(&args, &live, &known)?;
    let edited = |after| Edited {
        document: args.document,
        before: live.version.clone(),
        after,
        taken_out,
        said_new,
        landed,
    };
    if let Some(EditLayout::Changes { at, text_at, changes: asked }) = layout {
        // One save of both bodies: the changes of the text and of the layout are one move of the core's, or none is made.
        let at = (at.as_ref(), text_at.as_ref());
        let plan = layout::planned(act, &kind, args.document, at, &asked, args.sources)?;
        let cut = DocumentCut { text: live.version.clone(), layout: Some(plan.at.clone()) };
        let edits = DocumentEdits { text: changes, layout: plan.changes };
        if edits.is_empty() {
            let made = vec![None; asked.len()];
            let layout = Some(EditedLayout { before: plan.at.clone(), after: plan.at, made });
            return done(&EditAnswer { plain: edited(cut.text), layout }, Batch::new(), None);
        }
        let (written, batch) = act.memory.edit_cut(
            act.view,
            &kind,
            &act.writer(),
            args.document,
            &cut,
            edits,
            act.source(),
            &plan.sources,
        )?;
        let made = plan.places.into_iter().map(|at| at.and_then(|at| written.made[at])).collect();
        let after = written.after.layout.unwrap_or_default();
        let layout = Some(EditedLayout { before: plan.at, after, made });
        let answer = EditAnswer { plain: edited(written.after.text), layout };
        return done(&answer, batch, Some(receipts::EDITED));
    }
    // Nothing new was said: no operation, and the receipt ends in no word of this pack's.
    if changes.is_empty() {
        return done(&edited(live.version.clone()), Batch::new(), None);
    }
    // Several edits of one call are ONE operation of the core's, however many: all land or none (FIX 9848).
    // The operation names the rows its writer read for it (FIX 7790).
    let (after, batch) = act.memory.edit(
        act.view,
        &kind,
        &act.writer(),
        args.document,
        &live.version,
        changes,
        act.source(),
        &args.sources,
    )?;
    done(&edited(after), batch, Some(receipts::EDITED))
}

pub(super) fn write_whole(act: &Act, args: WriteWholeArgs) -> Result<Answer, Refusal> {
    if args.text.len() > TEXT_BYTES {
        return Err(over_bound("the whole text"));
    }
    sources_fit(&args.sources)?;
    let head = act.home(args.entity)?;
    let (place, kind) = act.entity(args.entity)?;
    let base = act.text(head, args.base.as_ref())?;
    let wait = act.body.setting(act.cx, &keys::DIFF_WAIT).as_int().unwrap_or(0).clamp(0, i64::from(u32::MAX)) as u32;
    let rewrite_fork = || -> Result<Answer, Refusal> {
        // The whole text joins the caller's proposal as a rewrite fork (old lines 271 to 276). The head is not
        // written: the answer names the verb that takes the fork back.
        let whole: Option<(&str, &[RowKey])> = Some((&args.text, &args.sources));
        let (of, reason) = ((head, &base, None), args.reason.clone());
        let (row, batch) =
            open_fork(act, (&place, &kind), of, args.proposal, reason, whole)?;
        done(&WholeWritten::RewriteFork { fork: row.forked(), taken_back_by: verbs::WITHDRAW }, batch, Some(receipts::REWRITE_FORKED))
    };
    // The old order (old line 243): a wait of 0 keeps the whole text as a rewrite fork at once, before the text is
    // compared with its base (a text equal to its base opens the fork and writes nothing on it, FIX 1227).
    if wait == 0 {
        return rewrite_fork();
    }
    if !whole_text_says_new(&args.text, &base.text) {
        return done(&WholeWritten::SaysNothingNew, Batch::new(), None);
    }
    // A whole text never rewrites text it did not change. One read from a version the head has left cannot be
    // merged by replacement: what another writer took out since would come back. It is kept as a rewrite fork,
    // whose accept is the core's merge (the brief's branch for a write that is not merged at once). And nobody writes the
    // head of a shipped text: the whole text is the first fork of it.
    let is_shipped = || {
        let shipped = head.fork.is_none() && act.shipped(args.entity)?.is_some();
        Ok::<_, Refusal>(shipped)
    };
    if act.text(head, None)?.version != base.version || is_shipped()? {
        return rewrite_fork();
    }
    // CHOICE[DOCED-8]: a body has no clock. Of the wait, 0 is read; any other value runs the diff, bounded by the
    // characters it may change (`DIFF_CHANGED_CHARACTERS`): past them it is not finished.
    let runs = changed_runs(&base.text, &args.text);
    // The writer's power over the head was judged before this body ran (the verb's own name): a caller with no
    // power over the head is refused or held at the Gate, so no route here proposes a fork for want of it.
    match route_whole_text(wait, |_| if runs.is_some() { DiffRun::Finished } else { DiffRun::RanOut }) {
        WholeTextRoute::MergeIntoHead => {
            let runs = runs.unwrap_or_default();
            // Each run that differs is its own change; every unchanged run between them keeps its characters, so an
            // edit made beside it, or an anchor in it, still finds it. All are ONE operation of the core's.
            let chars: Vec<char> = args.text.chars().collect();
            let changes = runs.iter().map(|run| TextChange { from: base.cursor(run.base.0), to: base.cursor(run.base.1), insert: chars[run.text.0..run.text.1].iter().collect() }).collect();
            let (first, last) = (runs.first().expect("a text that says something new differs in a run"), runs.last().expect("one run at least"));
            // `took`: the span of the base that holds every change; `landed`: where it stands in the text after. The
            // inverse is per run: the text after is the new text, so each run lands at its own place in it.
            let (took, landed) = (span((first.base.0, last.base.1))?, span((first.text.0, last.text.1))?);
            let written = runs.iter().map(|run| Ok(RunWritten { took: span(run.base)?, landed: span(run.text)? })).collect::<Result<Vec<_>, Refusal>>()?;
            let (after, batch) = act.memory.edit(act.view, &kind, &act.writer(), head, &base.version, changes, act.source(), &args.sources)?;
            done(&WholeWritten::MergedIntoHead { before: base.version, after, took, landed: Some(landed), runs: written }, batch, Some(receipts::EDITED))
        }
        WholeTextRoute::RewriteFork => rewrite_fork(),
    }
}
