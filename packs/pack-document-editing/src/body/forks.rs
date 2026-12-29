//! The fork's life: `fork`, `rewrite`, `accept`, `undo_accept`, `reject`, `withdraw`, `reopen` (PORT of the old
//! `crates/oneiron/src/entity_doc/forks.rs`, lines 368 to 474 and 680 to 791). The rules are `fork_settlement`'s;
//! the fork's line and the merge are the core's (`fork_at`, `import_batch`); the fork's row holds its state.
//!
//! Who may settle is judged before this body runs: an accept with no power is held and Check-in asks; the asker's
//! own answer is refused by the core. The body also refuses verdicts from the opener's run tree.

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
use std::collections::{BTreeMap, BTreeSet, HashSet};
use crate::anchored_edit::whole_text_says_new;
use crate::{keys, kinds, receipts, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::document::{CharId, DocumentId, DocumentRead, Version};
use core_pack_api::layout::{DocumentCut, DocumentEdits};
use core_pack_api::rows::memory::{EntityId, ImportAction, ImportStep, WriterClass, document_op_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, KindDecl, RowKey};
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

/// A human may settle their own proposal, but not through a descendant run. Old
/// proposals without a class use the current proved class for a direct verdict.
pub(super) fn verdict_is_not_the_openers(act: &Act, fork: &ForkRow) -> Result<(), Refusal> {
    let key = proposal_key(fork.fork.entity, fork.proposal);
    let class = match act.view.get(&key) {
        Some(stored_row) => {
            let row: ProposalRow = stored(stored_row)?;
            if row.proposal != fork.proposal || row.opener != fork.opener {
                return Err(not_shown());
            }
            row.opener_class
        }
        // Only a core-staged shipped update has no proposal row.
        None => {
            let update = act.unsettled(fork.fork)?.ok_or_else(not_shown)?;
            if update.proposal != fork.proposal || update.opener != fork.opener {
                return Err(not_shown());
            }
            Some(WriterClass::Agent)
        }
    };
    let own = if fork.opener == act.cx.actor {
        class.unwrap_or_else(|| act.writer().writer.class) != WriterClass::Human
    } else {
        act.core.actor_in_lineage_of(fork.opener.id)
    };
    if own {
        return Err(Refusal::new(
            words::OWN_PROPOSAL,
            "the opener's automated work and its descendants cannot settle this proposal; \
             withdraw it or ask an independent reviewer",
        ));
    }
    Ok(())
}

/// The rows the words at `places` were written from: the sources of each operation that wrote one of them. A copy
/// of those words must name the same rows. A pack-made copy requires visible operation
/// rows and sources. Only Memory's `take_back` can also trace old-door text.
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

/// Visible open forks, excluding a shipped text's active fork: it is the
/// destination of a settlement, not one of its sources.
pub(super) fn pending_forks(
    act: &Act,
    entity: EntityId,
) -> Result<impl Iterator<Item = ForkRow>, Refusal> {
    let home = act.home(entity)?;
    Ok(act
        .forks_of(entity)?
        .into_iter()
        .filter(move |f| f.state == ForkState::Open && f.fork != home))
}

/// Compare the actual characters, not offsets: two forks can start at different
/// versions, and equal words elsewhere need not be the same span.
fn removed<'a>(base: &'a DocumentRead, now: &'a DocumentRead) -> impl Iterator<Item = CharId> + 'a {
    let kept: HashSet<_> = now.places.iter().copied().collect();
    base.places.iter().copied().filter(move |id| !kept.contains(id))
}

/// The forks admitted to one accept can share insertion anchors, but none may
/// remove a character another removes or needs for an insertion.
#[derive(Default)]
struct JointEdits {
    removed: HashSet<CharId>,
    anchors: HashSet<CharId>,
}

impl JointEdits {
    fn add(&mut self, base: &DocumentRead, fork: &DocumentRead) -> Result<(), Refusal> {
        // Each place occurs once. Crossing off survivors leaves exactly the removals.
        // At each boundary of an inserted run, its anchor is the surviving side.
        let mut removed: HashSet<_> = base.places.iter().copied().collect();
        let mut anchors = HashSet::new();
        let mut previous = None;
        for &id in &fork.places {
            let kept = removed.remove(&id);
            if let Some((left, left_kept)) = previous
                && left_kept != kept
            {
                anchors.insert(if kept { id } else { left });
            }
            previous = Some((id, kept));
        }
        if !self.removed.is_disjoint(&removed)
            || !self.removed.is_disjoint(&anchors)
            || !self.anchors.is_disjoint(&removed)
        {
            return Err(Refusal::new(
                words::BASE_MOVED,
                "one fork removes text another removes or inserts beside: review them separately",
            ));
        }
        self.removed.extend(removed);
        self.anchors.extend(anchors);
        Ok(())
    }
}

/// The cuts after the non-reject verdicts, in order. A shipped text with no
/// active fork selects the first such fork; later joins go into that line.
fn imports(
    act: &Act,
    kind: &KindDecl,
    head: &DocumentRead,
    into: DocumentId,
    joins: &[&ForkRow],
    exact: Option<&DocumentCut>,
    shipped: Option<&ShippedText>,
) -> Result<(Vec<DocumentCut>, Batch), Refusal> {
    let mut batch = Batch::new();
    let mut cuts = Vec::new();
    let mut steps = Vec::new();
    let mut joint = JointEdits::default();
    for row in joins {
        let from = row.fork;
        let update = shipped.and_then(|text| Some((text, text.update(from)?)));
        if update.is_some_and(|(text, update)| !preset::is_current(text, update)) {
            let why = "this change is no longer the one to settle: the pack ships another file by \
                       now, or another fork is in force. Read the text by its file";
            return Err(Refusal::new(words::BASE_MOVED, why));
        }
        let fork = act.text(from, exact.map(|at| &at.text))?;
        if joins.len() > 1 {
            let base = if row.base == head.version {
                head
            } else {
                &act.text(act.opened_from(from), Some(&row.base))?
            };
            joint.add(base, &fork)?;
        }
        if from == into {
            cuts.push(preset::as_it_stands(act, kind, from, exact)?);
            batch = act.memory.select_shipped(&act.writer(), from.entity, Some(from))?;
            continue;
        }
        let at = DocumentCut {
            text: fork.version,
            layout: exact.and_then(|at| at.layout.clone()),
        };
        steps.push(ImportStep {
            kind: kind.clone(),
            into,
            action: ImportAction::Join { from, at },
        });
    }
    if !steps.is_empty() {
        let (imported, wrote) = act.memory.import_batch(act.view, &act.writer(), steps)?;
        cuts.extend(imported.cuts);
        batch = batch.and(wrote);
    }
    Ok((cuts, batch))
}

/// One accept has one undo boundary. Only the last cut of the overlay is
/// published; each accepted fork names this same move, never an intermediate cut.
fn movement(
    act: &Act,
    before: DocumentCut,
    steps: &[AcceptStep<ForkRow, DocumentCut>],
    selected: Option<DocumentId>,
) -> Option<HeadMoveRow> {
    let last = steps.iter().rev().find(|step| step.moved.is_some())?;
    let (_, after) = last.moved.as_ref()?;
    let fork = selected.unwrap_or(last.fork.fork);
    let head_move = Id::of(
        PURPOSE_HEAD_MOVE,
        &[
            &fork.entity.id().to_stored(),
            &fork.fork?.id().to_stored(),
            &act.cx.act.to_stored(),
        ],
    );
    let how = if selected.is_some() || last.change == HeadChange::SwitchedToFork {
        HeadMoveHow::Switch
    } else {
        HeadMoveHow::Merge
    };
    let layout = before.layout.zip(after.layout.clone()).filter(|_| selected.is_none());
    Some(HeadMoveRow {
        head_move,
        before: before.text,
        after: after.text.clone(),
        how,
        fork,
        at: act.cx.at,
        undone: false,
        bundle: None,
        layout: layout.map(|(before, after)| LayoutMoved { before, after }),
    })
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
            let pending: Vec<_> = pending_forks(act, entity)?
                .filter(|f| f.proposal == proposal)
                .collect();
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
    // A single fork or the nonempty set of open forks of one proposal.
    verdict_is_not_the_openers(act, &pending[0])?;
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
    if pending.iter().any(|row| row.state != ForkState::Open) {
        return Err(refusal_of(SettleRefusal::AlreadySettled));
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
    let mut selecting = first;
    let to_settle: Vec<_> = pending.into_iter().map(|row| {
        let settlement = match each.get(&row.fork).copied().unwrap_or(Verdict::Accept(how)) {
            Verdict::Accept(AcceptHow::Switch) if !selecting => Settlement::Switch,
            Verdict::Accept(_) => {
                selecting = false;
                Settlement::Merge
            }
            Verdict::Reject => Settlement::Reject,
        };
        ForkToSettle {
            settlement,
            is_pending: row.state == ForkState::Open,
            base: HeadAt { document: head_line, version: cut(&row.base, &row.layout_base) },
            fork: row,
        }
    }).collect();
    let joins: Vec<_> = to_settle.iter()
        .filter(|item| item.settlement != Settlement::Reject)
        .map(|item| &item.fork)
        .collect();
    let selected = joins.first().filter(|_| first).map(|row| row.fork);
    let (cuts, mut batch) = imports(
        act, &kind, &head, selected.unwrap_or(head_line), &joins, exact.as_ref(), shipped.as_ref(),
    )?;
    // A switch must still meet its base *after* every earlier join. Nothing
    // from the overlay is committed if any verdict fails.
    let mut cuts = cuts.into_iter();
    let steps = plan_accept(&head_line, head_now.clone(), to_settle, |_, _| {
        cuts.next().ok_or_else(|| Refused(not_shown()))
    })
    .map_err(|Refused(refusal)| refusal)?;
    let movement = movement(act, head_now, &steps, selected);
    if let Some(row) = &movement {
        batch = batch.and(act.put_head_move(&place, entity, row)?);
    }
    let mut forks = Vec::with_capacity(steps.len());
    let mut head_after = None;
    for AcceptStep { fork: mut row, change, moved } in steps {
        row.reopened = None;
        row.state = match change {
            HeadChange::Kept => ForkState::Rejected,
            _ if selected == Some(row.fork) => ForkState::Open,
            HeadChange::ForkMergedIn => ForkState::Merged,
            HeadChange::SwitchedToFork => ForkState::Switched,
        };
        let head_move = if let Some((_, after)) = moved {
            head_after = Some(after);
            Some(movement.as_ref().ok_or_else(not_shown)?.head_move)
        } else {
            None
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

/// Keep the text-only undo bound and refuse hidden sources before asking Memory
/// to restore the cut. Check each visible writing operation once. Old-door edits
/// have no document_op_key; Memory alone can identify their rows and link the copy.
fn check_text_undo(
    act: &Act,
    entity: EntityId,
    before: &DocumentRead,
    head: &DocumentRead,
) -> Result<(), Refusal> {
    if changed_runs(&head.text, &before.text).is_none() {
        return Err(Refusal::new(
            words::UNDO_TOO_LARGE,
            "the accept changed more characters than one undo puts back: accept a fork that \
             restores the old text, or edit it back",
        ));
    }
    let mut checked = BTreeSet::new();
    let known: Vec<_> = removed(before, head)
        .filter(|id| checked.insert(id.op))
        .filter(|id| act.view.get(&document_op_key(entity, id.op)).is_some())
        .collect();
    sources_of_words(act, entity, &known)?;
    Ok(())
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
    // Memory can resolve the original operation rows of both text doors, including
    // the initial text. Never turn missing operation metadata into an unsourced edit.
    let (after, mut batch) = if moved.fork == head_line {
        // Selecting a shipped fork did not write the shipped file.
        let text = act.text(DocumentId::head(args.entity), None)?.version;
        let batch = act.memory.select_shipped(&act.writer(), args.entity, None)?;
        (DocumentCut { text, layout: None }, batch)
    } else {
        if moved.layout.is_none() {
            let before = act.text(head_line, Some(&moved.before))?;
            check_text_undo(act, args.entity, &before, &head)?;
        }
        let before = DocumentCut {
            text: moved.before.clone(),
            layout: moved.layout.as_ref().map(|layout| layout.before.clone()),
        };
        let accepted = DocumentCut {
            text: moved.after.clone(),
            layout: moved.layout.as_ref().map(|layout| layout.after.clone()),
        };
        act.memory.take_back(
            act.view, &kind, &act.writer(), head_line, &before, &accepted, act.source(),
        )?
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
        verdict_is_not_the_openers(act, &row)?;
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
