//! The fork's life: `fork`, `rewrite`, `accept`, `undo_accept`, `reject`, `withdraw`, `reopen` (PORT of the old
//! `crates/oneiron/src/entity_doc/forks.rs`, lines 368 to 474 and 680 to 791). The rules are `fork_settlement`'s;
//! the fork's line and the merge are the core's (`fork_at`, `import`); the fork's row holds its state.
//!
//! Who may settle is judged before this body runs: an accept with no power is held and Check-in asks; the asker's
//! own answer is refused by the core. Nothing here reads a power. The body refuses a verdict on a proposal an agent
//! or a machine opened from that same actor (`verdict_is_not_the_openers`).

use super::edit::{changed_runs, changes_to, sources_fit};
use super::{
    Act, PURPOSE_HEAD_MOVE, PURPOSE_PROPOSAL, done, head_move_key, not_shown, over_bound, preset,
    proposal_key, stored,
};
use crate::fork_settlement::{AcceptStep, ForkToSettle, HeadAt, HeadChange, SettleRefusal, Settlement, plan_accept, plan_fork_settlement};
use crate::forms::{
    AcceptArgs, AcceptHow, ForkAnswer, ForkArgs, ForkCall, ForkOf, ForkRef, ForkRow, ForkSettled, ForkState, ForkedLayout, HeadMoveHow, HeadMoveRow, LayoutMoved, ProposalRow, REASON_BYTES,
    Reopened, RewriteArgs, SettleAnswer, Settled, SettledLayout, TEXT_BYTES, UndoAcceptArgs, Verdict,
};
use std::collections::BTreeMap;
use crate::anchored_edit::whole_text_says_new;
use crate::{keys, kinds, receipts, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::document::{DocumentId, DocumentRead, TextChange, Version};
use core_pack_api::layout::{DocumentCut, DocumentEdits};
use core_pack_api::rows::memory::{EntityId, WriterClass, document_op_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, KindDecl, RowKey};
use core_pack_api::rows::text_diff::ChangedRun;
use core_pack_api::shipped::ShippedText;

fn refusal_of(why: SettleRefusal) -> Refusal {
    match why {
        SettleRefusal::AlreadySettled => Refusal::new(words::FORK_NOT_OPEN, "the fork is not open: it was merged, switched, rejected or withdrawn"),
        SettleRefusal::BaseMoved => Refusal::new(words::BASE_MOVED, "the head moved since the fork's base, its text or its layout (an earlier fork of the same accept moves it too): a switch would lose its edits; a merge still works"),
    }
}

/// A refusal of the plan's is the act's, in the pack's words.
struct Refused(Refusal);

impl From<SettleRefusal> for Refused {
    fn from(why: SettleRefusal) -> Refused {
        Refused(refusal_of(why))
    }
}

impl From<Refusal> for Refused {
    fn from(refusal: Refusal) -> Refused {
        Refused(refusal)
    }
}

/// The version of the line's layout as it stands: `None` where the entity's kind has none (and no row is read), or the
/// line is a fork opened before layouts were forked.
fn layout_of(act: &Act, kind: &KindDecl, document: DocumentId) -> Result<Option<Version>, Refusal> {
    act.memory.layout_now(act.view, kind, document)
}

/// Opens a fork of `head`, the line an entity's document is changed on ([`Act::home`]), at the version `base` was read
/// at: the core's fork, the fork's row, and its proposal (joined by id, or started). A declared rewrite also writes its
/// whole text on the fork, in the same batch. Where the document has a layout, the fork starts with it, at `layout`
/// (`None`: as it stands), and the row keeps that exact version beside the text's.
pub(super) fn open_fork(act: &Act, (place, kind): (&Place, &KindDecl), (head, base, layout): (DocumentId, &DocumentRead, Option<Version>), proposal: Option<Id>, reason: Option<String>, rewrite: Option<(&str, &[RowKey])>) -> Result<(ForkRow, Batch), Refusal> {
    if reason.as_ref().is_some_and(|r| r.len() > REASON_BYTES) {
        return Err(over_bound("the proposal's reason"));
    }
    let stands = (head, base, layout.as_ref());
    let first = preset::open_first(act, kind, stands, (proposal, reason.clone()), rewrite)?;
    if let Some(opened) = first {
        return Ok(opened);
    }
    let writer = act.writer();
    let entity = head.entity;
    let layout = match layout {
        None => layout_of(act, kind, head)?,
        named => named,
    };
    // A fork of a document with a layout is one move of the core's for both bodies; of the text alone, the one it was.
    let laid_out = |layout: Version, changes, written_from: &[RowKey]| {
        let at = DocumentCut { text: base.version.clone(), layout: Some(layout) };
        let edits = DocumentEdits { text: changes, layout: Vec::new() };
        let (fork, written, batch) = act.memory.fork_at_cut(
            act.view,
            kind,
            &writer,
            head,
            &at,
            edits,
            act.source(),
            written_from,
        )?;
        Ok::<_, Refusal>((fork, written.before.layout, batch))
    };
    let (fork, layout_base, mut batch) = match rewrite.filter(|(text, _)| whole_text_says_new(text, &base.text)) {
        // A rewrite opens its fork WITH its whole new text, in one move of the core's: one change against the
        // base's read, naming the rows its writer read (FIX 7790). A rewrite equal to its base says nothing new:
        // the fork opens and no text is written on it (FIX 1227).
        // Past the diff's bound the whole text replaces the base's changed span in one change: the base's words in
        // that span are written again, so the change is also written from THEIR rows.
        Some((text, sources)) => {
            let (changes, copied) = changes_to(base, text);
            let mut written_from = sources.to_vec();
            if let Some((start, end)) = copied {
                written_from.extend(sources_of_words(act, entity, &base.places[start..end])?);
                written_from.sort();
                written_from.dedup();
            }
            match layout {
                Some(layout) => laid_out(layout, changes, &written_from)?,
                None => {
                    let (fork, _, batch) = act.memory.fork_at_and_edit(
                        act.view,
                        kind,
                        &writer,
                        head,
                        &base.version,
                        changes,
                        act.source(),
                        &written_from,
                    )?;
                    (fork, None, batch)
                }
            }
        }
        None => match layout {
            Some(layout) => laid_out(layout, Vec::new(), &[])?,
            None => {
                let at = &base.version;
                let (fork, batch) = act.memory.fork_at(act.view, kind, &writer, head, at)?;
                (fork, None, batch)
            }
        },
    };
    let put = |row: &ProposalRow| act.put_proposal(place, entity, row);
    let (proposal, started) = proposal_of(act, entity, proposal, reason, put)?;
    batch = batch.and(started);
    let row = ForkRow {
        fork,
        base: base.version.clone(),
        proposal,
        opener: act.cx.actor,
        rewrite: rewrite.is_some(),
        state: ForkState::Open,
        opened_at: act.cx.at,
        reopened: None,
        layout_base,
    };
    batch = batch.and(act.put_fork(place, &row)?);
    Ok((row, batch))
}

/// The proposal a new fork of `entity`'s document is of: one named by its id, or one started here, whose row `put` writes.
pub(super) fn proposal_of(act: &Act, entity: EntityId, named: Option<Id>, reason: Option<String>, put: impl FnOnce(&ProposalRow) -> Result<Batch, Refusal>) -> Result<(Id, Batch), Refusal> {
    match named {
        // A fork joins a proposal of its own opener's that is not closed (old lines 615 to 619): one this act is
        // shown, opened by this act's caller, with a fork of it still open. One answer for every other.
        Some(id) => {
            let closed = || Refusal::new(words::NO_SUCH_PROPOSAL, "no open proposal of this opener's with that id is shown to this act");
            let joined: ProposalRow = stored(act.view.get(&proposal_key(entity, id)).ok_or_else(closed)?).map_err(|_| closed())?;
            let open = act.rows_of::<ForkRow>(&kinds::FORK, entity).iter().any(|f| f.proposal == id && f.state == ForkState::Open);
            if joined.opener != act.cx.actor || !open {
                return Err(closed());
            }
            Ok((id, Batch::new()))
        }
        None => {
            let id = Id::of(PURPOSE_PROPOSAL, &[&entity.id().to_stored(), &act.cx.act.to_stored()]);
            // The opener's proved writer class is kept: a verdict on a proposal an agent or a machine opened is not that
            // same writer's (`verdict_is_not_the_openers`).
            let opener_class = Some(act.writer().writer.class);
            Ok((id, put(&ProposalRow { proposal: id, opener: act.cx.actor, reason, opener_class })?))
        }
    }
}

pub(super) fn fork(act: &Act, args: ForkOf) -> Result<Answer, Refusal> {
    let ForkCall { plain: args, layout } = match args {
        ForkOf::Document(call) => call,
        ForkOf::File(args) => return preset::fork_file(act, args),
    };
    let ForkArgs { entity, at, proposal, reason } = args;
    let (place, kind) = act.entity(entity)?;
    let head = act.home(entity)?;
    let base = act.text(head, at.as_ref())?;
    // Only a call that names the layout is answered its version: every other answer is as it always was.
    let asked = layout.is_some();
    let at = layout.and_then(|layout| layout.at);
    let (row, batch) =
        open_fork(act, (&place, &kind), (head, &base, at), proposal, reason, None)?;
    let plain = row.forked();
    let layout = row.layout_base.filter(|_| asked).map(|base| ForkedLayout { base });
    done(&ForkAnswer { plain, layout }, batch, Some(receipts::FORKED))
}

// CHOICE[DOCED-1]: a rewrite is not refused because a person is typing: it is a fork, and the head moves only by a
// switch.
pub(super) fn rewrite(act: &Act, args: RewriteArgs) -> Result<Answer, Refusal> {
    if args.text.len() > TEXT_BYTES {
        return Err(over_bound("the whole text"));
    }
    sources_fit(&args.sources)?;
    let head = act.home(args.entity)?;
    let (place, kind) = act.entity(args.entity)?;
    let base = act.text(head, args.at.as_ref())?;
    let whole: Option<(&str, &[RowKey])> = Some((&args.text, &args.sources));
    let of = (head, &base, None);
    let (row, batch) =
        open_fork(act, (&place, &kind), of, args.proposal, args.reason, whole)?;
    done(&row.forked(), batch, Some(receipts::REWRITE_FORKED))
}

/// The word an accept ends in: the last head move it made, or `rejected` when every verdict was a reject.
fn word_of(forks: &[ForkSettled]) -> Name {
    match forks.iter().rev().find(|f| f.head_move.is_some()).map(|f| f.state) {
        Some(ForkState::Switched) => receipts::SWITCHED,
        Some(_) => receipts::MERGED,
        None => receipts::REJECTED,
    }
}

/// Nobody settles his own machine-made proposal (old `entity_doc/forks.rs` line 457): a verdict, accept or reject,
/// on a proposal opened by a writer who is no human is refused when it comes from that same actor; a person's own
/// fork stays his to settle. A proposal row of the landed form (0.1.0) names no class: the opener's class is
/// unknown, and a verdict from that same actor is judged by the class Memory proves for the actor now (an actor's
/// class is its own: an agent invited as one stays one), so the Owner settles his own old proposal and an agent
/// does not. "Another member of the opener's run tree" needs the Gate's lineage (need DOCED-OPENER-LINEAGE).
pub(super) fn verdict_is_not_the_openers(act: &Act, entity: EntityId, proposal: Id) -> Result<(), Refusal> {
    let opened: Option<ProposalRow> = act.view.get(&proposal_key(entity, proposal)).and_then(|row| stored(row).ok());
    match opened {
        Some(row) if row.opener == act.cx.actor && row.opener_class.unwrap_or(act.writer().writer.class) != WriterClass::Human => {
            Err(Refusal::new(words::OWN_PROPOSAL, "a proposal opened by an agent or a machine is settled by another than its opener: the opener withdraws it with documents.withdraw"))
        }
        _ => Ok(()),
    }
}

/// The rows the words at `places` were written from: the sources of each operation that wrote one of them. A copy
/// of those words is written from the same rows, so an erase of one reaches the copy too (no unsourced copy of
/// historic text). Refused where an operation is not answered under the key of an operation of the text door (an
/// entity's first text and every other edit of the old door are not: the body is handed no way to name them, need
/// DOCED-OP-SOURCES), and where a source is not shown: the copy could not name it. `None` of `sources_of` is never
/// read alone as "no sources": only for an operation row the act is given, where it is the trait's "names no source".
pub(super) fn sources_of_words(act: &Act, entity: EntityId, places: &[core_pack_api::document::CharId]) -> Result<Vec<RowKey>, Refusal> {
    let not_named = || Refusal::new(words::RESTORED_TEXT_SOURCES_NOT_SHOWN, "the words this act would write again were written by an operation, or from rows, it is not shown: their copy would not go with an erase of them; write them again with documents.edit, naming the rows they come from");
    let ops: std::collections::BTreeSet<_> = places.iter().map(|place| place.op).collect();
    let mut sources: Vec<RowKey> = Vec::new();
    for op in ops {
        let key = document_op_key(entity, op);
        match act.memory.sources_of(act.view, &key) {
            Some(of) if of.not_shown > 0 => return Err(not_named()),
            Some(of) => sources.extend(of.shown),
            None if act.view.get(&key).is_some() => {}
            None => return Err(not_named()),
        }
    }
    sources.sort();
    sources.dedup();
    Ok(sources)
}

/// The visible forks that settle together. A shipped text's active fork is open but
/// is the destination of a settlement, not one of its sources.
pub(super) fn open_forks_of_proposal(
    act: &Act,
    entity: EntityId,
    proposal: Id,
) -> Result<Vec<ForkRow>, Refusal> {
    let home = act.home(entity)?;
    Ok(act
        .forks_of(entity)?
        .into_iter()
        .filter(|f| f.proposal == proposal && f.state == ForkState::Open && f.fork != home)
        .collect())
}

pub(super) fn accept(act: &Act, args: AcceptArgs) -> Result<Answer, Refusal> {
    // The exact version of a fork this accept names, if it names one: else each fork as it stands.
    let mut exact: Option<DocumentCut> = None;
    let (entity, pending, how, each): (_, Vec<ForkRow>, _, BTreeMap<_, _>) = match args {
        AcceptArgs::Fork { fork, how } => (fork.entity, vec![act.fork_row(fork)?], how, BTreeMap::new()),
        AcceptArgs::ForkAt { fork, how, at } => {
            exact = Some(at);
            (fork.entity, vec![act.fork_row(fork)?], how, BTreeMap::new())
        }
        AcceptArgs::Proposal { entity, proposal, how, each } => {
            let pending = open_forks_of_proposal(act, entity, proposal)?;
            if pending.is_empty() {
                return Err(Refusal::new(words::NO_SUCH_PROPOSAL, "the proposal has no open fork shown to this act"));
            }
            // No count bounds a proposal (FIX 8822, FIX 9844): the verdicts are found by their fork in a map (the
            // first one named for a fork holds, as before).
            let mut verdicts = BTreeMap::new();
            for (fork, verdict) in each {
                verdicts.entry(fork).or_insert(verdict);
            }
            let (each, open): (_, std::collections::BTreeSet<_>) = (verdicts, pending.iter().map(|p| p.fork).collect());
            if each.keys().any(|fork| !open.contains(fork)) {
                return Err(Refusal::new(words::FORK_NOT_OPEN, "a verdict names a fork that is no open fork of this proposal"));
            }
            let each_fork = act.body.setting(act.cx, &keys::REVIEW_EACH_FORK).as_bool().unwrap_or(false);
            if each_fork && each.len() != open.len() {
                return Err(Refusal::new(words::VERDICT_FOR_EACH_FORK, format!("the Setting {} is on for this reviewer: name a verdict for each open fork of the proposal, or turn it off", keys::REVIEW_EACH_FORK)));
            }
            (entity, pending, how, each)
        }
    };
    for proposal in pending.iter().map(|row| row.proposal).collect::<std::collections::BTreeSet<_>>() {
        verdict_is_not_the_openers(act, entity, proposal)?;
    }
    let (place, kind) = act.entity(entity)?;
    let shipped = act.shipped(entity)?;
    // The line the forks are brought into: the head, or of a shipped text, whose head nobody writes, the fork in force.
    let head_line = shipped.as_ref().map_or(DocumentId::head(entity), |text| text.line(entity));
    // A shipped text with no fork in force has no such line: the fork accepted is in force from now on, as it stands.
    let first = shipped.as_ref().is_some_and(|text| text.active.is_none());
    if pending.iter().any(|row| row.fork == head_line) {
        let why = "the fork is the one in force: there is nothing to bring it into";
        return Err(Refusal::new(words::FORK_NOT_OPEN, why));
    }
    let head = act.text(head_line, None)?;
    // The head is what its text and its layout are, and so is a fork's base: a switch asks that BOTH stand as they did.
    // A fork with no layout of its own (opened before layouts were forked) stands for the empty one there.
    let head_layout = layout_of(act, &kind, head_line)?;
    let laid_out = head_layout.is_some();
    let cut = |text: &Version, layout: &Option<Version>| DocumentCut {
        text: text.clone(),
        layout: laid_out.then(|| layout.clone().unwrap_or_default()),
    };
    let head_now = cut(&head.version, &head_layout);
    let to_settle = pending.into_iter().map(|row| {
        let settlement = match each.get(&row.fork).copied().unwrap_or(Verdict::Accept(how)) {
            Verdict::Accept(AcceptHow::Switch) if !first => Settlement::Switch,
            Verdict::Accept(_) => Settlement::Merge,
            Verdict::Reject => Settlement::Reject,
        };
        ForkToSettle { settlement, is_pending: row.state == ForkState::Open, base: HeadAt { document: head_line, version: cut(&row.base, &row.layout_base) }, fork: row }
    });
    // One batch for the whole accept, or none: the first fork that cannot settle refuses the act. The plan walks
    // the forks in order on the head as the accept moves it.
    let mut imports = Batch::new();
    let mut brought_in = 0;
    let steps = plan_accept(&head_line, head_now, to_settle, |row: &ForkRow, _head_then: &DocumentCut| {
        // A merge and a switch are the same move of the core's: the fork's version is brought into the head, and
        // no edit made on the head after the fork is lost. A switch was let through only on a head that is still
        // the fork's base, where bringing the fork in makes the head read as the fork does.
        //
        // The core's import reads the head from this act's view: a second import of one batch would not see the
        // first (two heads, no answered version the head after the batch, the entity's index entry written from
        // the last alone). Until the core gives that (need DOCED-IMPORT-BATCH), one accept brings ONE fork in.
        if brought_in > 0 {
            return Err(Refused(Refusal::new(words::ONE_FORK_IN_AN_ACCEPT, "this accept would bring more than one fork into the head, and the core cannot yet make a second import of one batch see the first (need DOCED-IMPORT-BATCH): accept the forks one by one with AcceptArgs::Fork, or name a reject for all but one")));
        }
        brought_in += 1;
        let update = shipped.as_ref().and_then(|text| Some((text, text.update(row.fork)?)));
        if update.is_some_and(|(text, update)| !preset::is_current(text, update)) {
            let why = "this change is no longer the one to settle: the pack ships another file by \
                       now, or another fork is in force. Read the text by its file";
            return Err(Refused(Refusal::new(words::BASE_MOVED, why)));
        }
        if first {
            let stands = preset::as_it_stands(act, &kind, row.fork, exact.as_ref())?;
            imports = act.memory.select_shipped(&act.writer(), entity, Some(row.fork))?;
            return Ok(stands);
        }
        let fork = act.text(row.fork, exact.as_ref().map(|at| &at.text))?;
        let layout = exact.as_ref().and_then(|at| at.layout.clone());
        // Both bodies come in as one move of the core's; a layout named for an entity that has none is refused there.
        let (writer, from) = (act.writer(), row.fork);
        let (after, wrote) = if laid_out || layout.is_some() {
            let at = DocumentCut { text: fork.version, layout };
            act.memory.import_layout(act.view, &kind, &writer, head_line, from, &at)?
        } else {
            let at = &fork.version;
            let (text, wrote) = act.memory.import(act.view, &kind, &writer, head_line, from, at)?;
            (DocumentCut { text, layout: None }, wrote)
        };
        imports = std::mem::take(&mut imports).and(wrote);
        Ok(after)
    })
    .map_err(|Refused(refusal)| refusal)?;
    let (mut batch, mut forks, mut head_after) = (imports, Vec::new(), None);
    for AcceptStep { fork: mut row, change, moved } in steps {
        // A settlement ends what a reopen left open to be taken back.
        row.reopened = None;
        row.state = match change {
            // CHOICE[DOCED-4]: a reject archives the fork; the head stays and nothing is deleted.
            HeadChange::Kept => ForkState::Rejected,
            // The line that is in force takes edits and forks: it is no end.
            _ if first => ForkState::Open,
            HeadChange::ForkMergedIn => ForkState::Merged,
            HeadChange::SwitchedToFork => ForkState::Switched,
        };
        let head_move = match moved {
            None => None,
            // Each head move names the head's true version before and after ITS step.
            Some((before, after)) => {
                let head_move = Id::of(PURPOSE_HEAD_MOVE, &[&entity.id().to_stored(), &row.fork.fork.map(|op| op.id().to_stored()).unwrap_or([0; 33]), &act.cx.act.to_stored()]);
                let switched = first || change == HeadChange::SwitchedToFork;
                let how = if switched { HeadMoveHow::Switch } else { HeadMoveHow::Merge };
                // A choice of a line writes neither body of it.
                let layout = before.layout.zip(after.layout.clone()).filter(|_| !first);
                let layout = layout.map(|(before, after)| LayoutMoved { before, after });
                let moved = HeadMoveRow {
                    head_move,
                    before: before.text,
                    after: after.text.clone(),
                    how,
                    fork: row.fork,
                    at: act.cx.at,
                    undone: false,
                    bundle: None,
                    layout,
                };
                batch = batch.and(act.put_head_move(&place, entity, &moved)?);
                head_after = Some(after);
                Some(head_move)
            }
        };
        batch = batch.and(act.put_fork(&place, &row)?);
        forks.push(ForkSettled { fork: row.fork, state: row.state, head_move });
    }
    let ends_in = if first && head_after.is_some() { receipts::SWITCHED } else { word_of(&forks) };
    let (head, head_layout) = match head_after {
        Some(DocumentCut { text, layout }) => (Some(text), layout),
        None => (None, None),
    };
    let layout = exact.is_some().then_some(SettledLayout { head: head_layout });
    done(&SettleAnswer { plain: Settled { forks, head }, layout }, batch, Some(ends_in))
}

// CHOICE[DOCED-6]: an accept can be undone once, while the accepted version is the head.
pub(super) fn undo_accept(act: &Act, args: UndoAcceptArgs) -> Result<Answer, Refusal> {
    let gone = || Refusal::new(words::NO_SUCH_HEAD_MOVE, "no such head move is shown to this act, or it was undone already: the head goes back once");
    let mut moved: HeadMoveRow = stored(act.view.get(&head_move_key(args.entity, args.head_move)).ok_or_else(gone)?).map_err(|_| gone())?;
    if moved.undone || moved.how == HeadMoveHow::Undo {
        return Err(gone());
    }
    if let Some(request_id) = moved.bundle {
        return super::bundle::undo(act, args, request_id);
    }
    let head_line = act.home(args.entity)?;
    let (place, kind) = act.entity(args.entity)?;
    let head = act.text(head_line, None)?;
    let layout_moved = match &moved.layout {
        Some(layout) => layout_of(act, &kind, head_line)?.as_ref() != Some(&layout.after),
        None => false,
    };
    if head.version != moved.after || layout_moved {
        return Err(Refusal::new(words::BASE_MOVED, "the head moved since the accept: taking the accept back would take later edits with it"));
    }
    // The head reads again as it read before the accept: one operation of the core's, made on the accepted version,
    // that changes only the runs the accept changed. No operation is taken away: the accepted text stays readable
    // at its version. The words it puts back are a copy of older words: it is written from the rows THEY were
    // written from, so an erase of such a row reaches the copy too (no unsourced copy of historic text).
    let (after, mut batch) = match &moved.layout {
        // An accept that put this very fork of a shipped text in force wrote no word: the shipped file is in force again.
        _ if moved.fork == head_line => {
            let text = act.text(DocumentId::head(args.entity), None)?.version;
            let batch = act.memory.select_shipped(&act.writer(), args.entity, None)?;
            (DocumentCut { text, layout: None }, batch)
        }
        // An accept that moved the layout too is taken back as the one change it was: the core makes both bodies read as
        // before, a block that was gone put in again under a new id, each restored word and block from the rows that
        // first wrote it.
        Some(LayoutMoved { before: layout_before, after: layout_after }) => {
            let of = |text: &Version, layout: &Version| DocumentCut {
                text: text.clone(),
                layout: Some(layout.clone()),
            };
            let (was, is) = (of(&moved.before, layout_before), of(&moved.after, layout_after));
            act.memory.take_back(act.view, &kind, &act.writer(), head_line, &was, &is, act.source())?
        }
        None => {
            let before = act.text(head_line, Some(&moved.before))?;
            let too_large = || {
                Refusal::new(
                    words::UNDO_TOO_LARGE,
                    "the accept changed more characters than one undo puts back: accept a fork that restores the old text, or edit it back",
                )
            };
            let runs = changed_runs(&head.text, &before.text).ok_or_else(too_large)?;
            let of_run = |run: &ChangedRun| &before.places[run.text.0..run.text.1];
            let restored: Vec<_> = runs.iter().flat_map(of_run).copied().collect();
            let sources = sources_of_words(act, args.entity, &restored)?;
            let chars: Vec<char> = before.text.chars().collect();
            let put_back = |run: &ChangedRun| TextChange {
                from: head.cursor(run.base.0),
                to: head.cursor(run.base.1),
                insert: chars[run.text.0..run.text.1].iter().collect(),
            };
            let changes = runs.iter().map(put_back).collect();
            let (text, batch) = act.memory.edit(
                act.view,
                &kind,
                &act.writer(),
                head_line,
                &head.version,
                changes,
                act.source(),
                &sources,
            )?;
            (DocumentCut { text, layout: None }, batch)
        }
    };
    let head_move = Id::of(PURPOSE_HEAD_MOVE, &[&args.entity.id().to_stored(), &moved.head_move.to_stored(), &act.cx.act.to_stored()]);
    let accepted = moved.layout.as_ref().map(|layout| layout.after.clone());
    let layout = accepted.zip(after.layout).map(|(before, after)| LayoutMoved { before, after });
    let after = after.text;
    let undo = HeadMoveRow {
        head_move,
        before: moved.after.clone(),
        after: after.clone(),
        how: HeadMoveHow::Undo,
        fork: moved.fork,
        at: act.cx.at,
        undone: false,
        bundle: None,
        layout,
    };
    batch = batch.and(act.put_head_move(&place, args.entity, &undo)?);
    moved.undone = true;
    batch = batch.and(act.put_head_move(&place, args.entity, &moved)?);
    let state = act.fork_row(moved.fork).map(|row| row.state).map_err(|_| not_shown())?;
    done(&Settled { forks: vec![ForkSettled { fork: moved.fork, state, head_move: Some(head_move) }], head: Some(after) }, batch, Some(receipts::UNDONE))
}

/// The two ways a fork is archived without a head move.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Archive {
    /// A holder of `documents.reject` says no.
    Reject,
    /// The opener takes its own fork back.
    Withdraw,
}

/// `documents.reject` and `documents.withdraw`: the fork leaves the open forks, its text stays in the core, and
/// the head is as it was.
pub(super) fn archive(act: &Act, args: ForkRef, how: Archive) -> Result<Answer, Refusal> {
    let mut row = act.fork_row(args.fork)?;
    let (place, _) = act.entity(args.fork.entity)?;
    if how == Archive::Reject {
        verdict_is_not_the_openers(act, args.fork.entity, row.proposal)?;
    }
    let base = HeadAt { document: &row.fork, version: &row.base };
    plan_fork_settlement(Settlement::Reject, row.state == ForkState::Open, base, base).map_err(refusal_of)?;
    // A withdraw takes back what its caller did: the opener its fork, and the one who reopened an archived fork
    // that reopen, which restores the state the fork had (CHOICE[DOCED-11]; an opener who reopened its own fork
    // takes the reopen back).
    let reopen_taken_back = row.reopened.filter(|reopened| how == Archive::Withdraw && reopened.by == act.cx.actor);
    if how == Archive::Withdraw && row.opener != act.cx.actor && reopen_taken_back.is_none() {
        return Err(Refusal::new(words::NOT_THE_OPENER, "only the fork's opener withdraws it, and the one who reopened it takes that reopen back; a holder of documents.reject rejects it"));
    }
    let state = match (how, reopen_taken_back) {
        (_, Some(reopened)) => reopened.from,
        (Archive::Reject, None) => ForkState::Rejected,
        (Archive::Withdraw, None) => ForkState::Withdrawn,
    };
    let word = if state == ForkState::Rejected { receipts::REJECTED } else { receipts::WITHDRAWN };
    row.state = state;
    row.reopened = None;
    let mut batch = act.put_fork(&place, &row)?;
    if act.home(args.fork.entity)? == args.fork {
        // The fork in force of a shipped text goes, and the shipped file is in force again.
        batch = batch.and(act.memory.select_shipped(&act.writer(), args.fork.entity, None)?);
    }
    done(&Settled { forks: vec![ForkSettled { fork: row.fork, state, head_move: None }], head: None }, batch, Some(word))
}

// CHOICE[DOCED-7]: the undo of a reject and of a withdraw is a declared verb. The row keeps who reopened the fork
// and the state it had, so `documents.withdraw` by that caller puts exactly that state back.
pub(super) fn reopen(act: &Act, args: ForkRef) -> Result<Answer, Refusal> {
    let mut row = act.fork_row(args.fork)?;
    let (place, _) = act.entity(args.fork.entity)?;
    if !row.state.is_archived() {
        return Err(Refusal::new(words::FORK_NOT_ARCHIVED, "only a rejected or a withdrawn fork is opened again"));
    }
    row.reopened = Some(Reopened { by: act.cx.actor, from: row.state });
    row.state = ForkState::Open;
    let mut batch = act.put_fork(&place, &row)?;
    // A fork of a shipped text opened while none is in force is in force from then on, and so is one opened again: that
    // takes back the withdraw of the fork in force.
    let text = act.shipped(args.fork.entity)?.filter(|text| text.active.is_none());
    let may_choose = |text: &ShippedText| !text.owner_only || act.is_an_owners();
    if text.is_some_and(|text| text.update(args.fork).is_none() && may_choose(&text)) {
        let (writer, entity) = (act.writer(), args.fork.entity);
        batch = batch.and(act.memory.select_shipped(&writer, entity, Some(args.fork))?);
    }
    done(&Settled { forks: vec![ForkSettled { fork: row.fork, state: row.state, head_move: None }], head: None }, batch, Some(receipts::REOPENED))
}
