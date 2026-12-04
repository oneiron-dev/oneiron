//! The fork's life: `fork`, `rewrite`, `accept`, `undo_accept`, `reject`, `withdraw`, `reopen` (PORT of the old
//! `crates/oneiron/src/entity_doc/forks.rs`, lines 368 to 474 and 680 to 791). The rules are `fork_settlement`'s;
//! the fork's line and the merge are the core's (`fork_at`, `import`); the fork's row holds its state.
//!
//! Who may settle is judged before this body runs: an accept with no power is held and Check-in asks; an answer
//! from the opener's own run tree is refused by the core. Nothing here reads a power.

use super::edit::{change_to, sources_fit};
use super::{Act, PURPOSE_HEAD_MOVE, PURPOSE_PROPOSAL, done, head_move_key, not_shown, over_bound, proposal_key, stored};
use crate::fork_settlement::{HeadAt, HeadChange, SettleRefusal, Settlement, plan_fork_settlement, settle_proposal};
use crate::forms::{
    AcceptArgs, AcceptHow, ForkArgs, ForkRef, ForkRow, ForkSettled, ForkState, Forked, HeadMoveHow, HeadMoveRow, ProposalRow, REASON_BYTES, RewriteArgs, Settled, TEXT_BYTES, UndoAcceptArgs,
    Verdict,
};
use crate::anchored_edit::whole_text_says_new;
use crate::{keys, kinds, receipts, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::document::{DocumentId, DocumentRead, Version};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, KindDecl, RowKey};

fn refusal_of(why: SettleRefusal) -> Refusal {
    match why {
        SettleRefusal::AlreadySettled => Refusal::new(words::FORK_NOT_OPEN, "the fork is not open: it was merged, switched, rejected or withdrawn"),
        SettleRefusal::BaseMoved => Refusal::new(words::BASE_MOVED, "the head moved since the fork's base: a switch would lose its edits; a merge still works"),
    }
}

/// Opens a fork of `document` at the version `base` was read at: the core's fork, the fork's row, and its proposal
/// (joined by id, or started). A declared rewrite also writes its whole text on the fork, in the same batch.
pub(super) fn open_fork(act: &Act, (place, kind): (&Place, &KindDecl), document: DocumentId, base: &DocumentRead, proposal: Option<Id>, reason: Option<String>, rewrite: Option<(&str, &[RowKey])>) -> Result<(Forked, Batch), Refusal> {
    if reason.as_ref().is_some_and(|r| r.len() > REASON_BYTES) {
        return Err(over_bound("the proposal's reason"));
    }
    let entity = document.entity;
    let writer = act.writer();
    let (fork, mut batch) = act.memory.fork_at(act.view, kind, &writer, document, &base.version)?;
    let proposal = match proposal {
        // A fork joins a proposal of its own opener's that is not closed (old lines 615 to 619): one this act is
        // shown, opened by this act's caller, with a fork of it still open. One answer for every other.
        Some(id) => {
            let closed = || Refusal::new(words::NO_SUCH_PROPOSAL, "no open proposal of this opener's with that id is shown to this act");
            let joined: ProposalRow = stored(act.view.get(&proposal_key(entity, id)).ok_or_else(closed)?).map_err(|_| closed())?;
            let open = act.rows_of::<ForkRow>(&kinds::FORK, entity).iter().any(|f| f.proposal == id && f.state == ForkState::Open);
            if joined.opener != act.cx.actor || !open {
                return Err(closed());
            }
            id
        }
        None => {
            let id = Id::of(PURPOSE_PROPOSAL, &[&entity.id().to_stored(), &act.cx.act.to_stored()]);
            batch = batch.and(act.put_proposal(place, entity, &ProposalRow { proposal: id, opener: act.cx.actor, reason })?);
            id
        }
    };
    // A rewrite equal to its base says nothing new: the fork opens and no text is written on it (FIX 1227).
    if let Some((text, sources)) = rewrite.filter(|(text, _)| whole_text_says_new(text, &base.text)) {
        // The fork's line starts as its base reads: the whole new text is one change against that read, written on
        // the fork at the version its opening operation makes, naming the rows its writer read (FIX 7790).
        let opened = Version::of(fork.fork);
        let (_, written) = act.memory.edit(act.view, kind, &writer, fork, &opened, vec![change_to(base, text)], act.source(), sources)?;
        batch = batch.and(written);
    }
    let row = ForkRow { fork, from: document, base: base.version.clone(), proposal, opener: act.cx.actor, rewrite: rewrite.is_some(), state: ForkState::Open, opened_at: act.cx.at };
    batch = batch.and(act.put_fork(place, &row)?);
    Ok((Forked { fork, base: row.base, proposal }, batch))
}

pub(super) fn fork(act: &Act, args: ForkArgs) -> Result<Answer, Refusal> {
    let (place, kind) = act.entity(args.document.entity)?;
    act.line_is_read(args.document)?;
    let base = act.text(args.document, args.at.as_ref())?;
    let (forked, batch) = open_fork(act, (&place, &kind), args.document, &base, args.proposal, args.reason, None)?;
    done(&forked, batch, Some(receipts::FORKED))
}

// CHOICE[DOCED-1]: a rewrite is not refused because a person is typing: it is a fork, and the head moves only by a
// switch.
pub(super) fn rewrite(act: &Act, args: RewriteArgs) -> Result<Answer, Refusal> {
    if args.text.len() > TEXT_BYTES {
        return Err(over_bound("the whole text"));
    }
    sources_fit(&args.sources)?;
    let head = DocumentId::head(args.entity);
    let (place, kind) = act.entity(args.entity)?;
    let base = act.text(head, args.at.as_ref())?;
    let (forked, batch) = open_fork(act, (&place, &kind), head, &base, args.proposal, args.reason, Some((&args.text, &args.sources)))?;
    done(&forked, batch, Some(receipts::REWRITE_FORKED))
}

/// Settles one open fork by a verdict: the head's move (the core's import), the head move's row and the fork's new
/// state, as one batch. `head` is the head as this act read it.
fn settle(act: &Act, (place, kind): (&Place, &KindDecl), head: &DocumentRead, mut row: ForkRow, verdict: Verdict) -> Result<(ForkSettled, Batch, Option<Version>), Refusal> {
    let head_line = DocumentId::head(row.fork.entity);
    let settlement = match verdict {
        Verdict::Accept(AcceptHow::Merge) => Settlement::Merge,
        Verdict::Accept(AcceptHow::Switch) => Settlement::Switch,
        Verdict::Reject => Settlement::Reject,
    };
    let change = plan_fork_settlement(settlement, row.state == ForkState::Open, HeadAt { document: &row.from, version: &row.base }, HeadAt { document: &head_line, version: &head.version }).map_err(refusal_of)?;
    let (how, state) = match change {
        // CHOICE[DOCED-4]: a reject archives the fork; the head stays and nothing is deleted.
        HeadChange::Kept => {
            row.state = ForkState::Rejected;
            return Ok((ForkSettled { fork: row.fork, state: row.state, head_move: None }, act.put_fork(place, &row)?, None));
        }
        HeadChange::ForkMergedIn => (HeadMoveHow::Merge, ForkState::Merged),
        HeadChange::SwitchedToFork => (HeadMoveHow::Switch, ForkState::Switched),
    };
    // A merge and a switch are the same move of the core's: the fork's version is brought into the head, and no
    // edit made on the head after the fork is lost. A switch was let through only on a head that is still the
    // fork's base, where bringing the fork in makes the head read as the fork does.
    let fork = act.text(row.fork, None)?;
    let (after, mut batch) = act.memory.import(act.view, kind, &act.writer(), head_line, row.fork, &fork.version)?;
    let head_move = Id::of(PURPOSE_HEAD_MOVE, &[&row.fork.entity.id().to_stored(), &row.fork.fork.map(|op| op.id().to_stored()).unwrap_or([0; 33]), &act.cx.act.to_stored()]);
    let moved = HeadMoveRow { head_move, before: head.version.clone(), after: after.clone(), how, fork: row.fork, at: act.cx.at, undone: false };
    batch = batch.and(act.put_head_move(place, row.fork.entity, &moved)?);
    row.state = state;
    batch = batch.and(act.put_fork(place, &row)?);
    Ok((ForkSettled { fork: row.fork, state, head_move: Some(head_move) }, batch, Some(after)))
}

/// The word an accept ends in: the last head move it made, or `rejected` when every verdict was a reject.
fn word_of(forks: &[ForkSettled]) -> Name {
    match forks.iter().rev().find(|f| f.head_move.is_some()).map(|f| f.state) {
        Some(ForkState::Switched) => receipts::SWITCHED,
        Some(_) => receipts::MERGED,
        None => receipts::REJECTED,
    }
}

pub(super) fn accept(act: &Act, args: AcceptArgs) -> Result<Answer, Refusal> {
    let (entity, pending, verdict_of): (_, Vec<ForkRow>, Box<dyn Fn(&ForkRow) -> Verdict>) = match args {
        AcceptArgs::Fork { fork, how } => (fork.entity, vec![act.fork_row(fork)?], Box::new(move |_| Verdict::Accept(how))),
        AcceptArgs::Proposal { entity, proposal, how, each } => {
            // The forks of one proposal settle together: every open fork of it that this act is shown.
            let pending: Vec<ForkRow> = act.rows_of::<ForkRow>(&kinds::FORK, entity).into_iter().filter(|f| f.proposal == proposal && f.state == ForkState::Open).collect();
            if pending.is_empty() {
                return Err(Refusal::new(words::NO_SUCH_PROPOSAL, "the proposal has no open fork shown to this act"));
            }
            // No count bounds a proposal (FIX 8822, FIX 9844): the whole set settles in this one batch.
            if each.iter().any(|(fork, _)| !pending.iter().any(|p| p.fork == *fork)) {
                return Err(Refusal::new(words::FORK_NOT_OPEN, "a verdict names a fork that is no open fork of this proposal"));
            }
            let each_fork = act.body.setting(act.cx, &keys::REVIEW_EACH_FORK).as_bool().unwrap_or(false);
            if each_fork && pending.iter().any(|p| !each.iter().any(|(fork, _)| *fork == p.fork)) {
                return Err(Refusal::new(words::VERDICT_FOR_EACH_FORK, format!("the Setting {} is on for this reviewer: name a verdict for each open fork of the proposal, or turn it off", keys::REVIEW_EACH_FORK)));
            }
            (entity, pending, Box::new(move |row: &ForkRow| each.iter().find(|(fork, _)| *fork == row.fork).map_or(Verdict::Accept(how), |(_, verdict)| *verdict)))
        }
    };
    let (place, kind) = act.entity(entity)?;
    let head = act.text(DocumentId::head(entity), None)?;
    let (mut batch, mut after, mut refused) = (Batch::new(), None, None);
    // One batch for the whole proposal, or none: the first fork that cannot settle refuses the act.
    let forks = settle_proposal(false, pending, |row| {
        let verdict = verdict_of(&row);
        match settle(act, (&place, &kind), &head, row, verdict) {
            Ok((settled, wrote, moved)) => {
                batch = std::mem::take(&mut batch).and(wrote);
                after = moved.or(after.take());
                Ok(settled)
            }
            Err(refusal) => {
                refused = Some(refusal);
                Err(SettleRefusal::AlreadySettled)
            }
        }
    });
    let forks = match (forks, refused) {
        (Ok(forks), _) => forks,
        (Err(_), Some(refusal)) => return Err(refusal),
        (Err(why), None) => return Err(refusal_of(why)),
    };
    let ends_in = word_of(&forks);
    done(&Settled { forks, head: after }, batch, Some(ends_in))
}

// CHOICE[DOCED-6]: an accept can be undone once, while the accepted version is the head.
pub(super) fn undo_accept(act: &Act, args: UndoAcceptArgs) -> Result<Answer, Refusal> {
    let gone = || Refusal::new(words::NO_SUCH_HEAD_MOVE, "no such head move is shown to this act, or it was undone already: the head goes back once");
    let mut moved: HeadMoveRow = stored(act.view.get(&head_move_key(args.entity, args.head_move)).ok_or_else(gone)?).map_err(|_| gone())?;
    if moved.undone || moved.how == HeadMoveHow::Undo {
        return Err(gone());
    }
    let head_line = DocumentId::head(args.entity);
    let (place, kind) = act.entity(args.entity)?;
    let head = act.text(head_line, None)?;
    if head.version != moved.after {
        return Err(Refusal::new(words::BASE_MOVED, "the head moved since the accept: taking the accept back would take later edits with it"));
    }
    // The head reads again as it read before the accept: one change of the core's, made on the accepted version.
    // No operation is taken away: the accepted text stays readable at its version.
    let before = act.text(head_line, Some(&moved.before))?;
    let (after, mut batch) = act.memory.edit(act.view, &kind, &act.writer(), head_line, &head.version, vec![change_to(&head, &before.text)], act.source(), &[])?;
    let head_move = Id::of(PURPOSE_HEAD_MOVE, &[&args.entity.id().to_stored(), &moved.head_move.to_stored(), &act.cx.act.to_stored()]);
    let undo = HeadMoveRow { head_move, before: moved.after.clone(), after: after.clone(), how: HeadMoveHow::Undo, fork: moved.fork, at: act.cx.at, undone: false };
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
    plan_fork_settlement::<DocumentId, Version>(Settlement::Reject, row.state == ForkState::Open, HeadAt { document: &row.from, version: &row.base }, HeadAt { document: &row.from, version: &row.base }).map_err(refusal_of)?;
    if how == Archive::Withdraw && row.opener != act.cx.actor {
        return Err(Refusal::new(words::NOT_THE_OPENER, "only the fork's opener withdraws it; a holder of documents.reject rejects it"));
    }
    let (state, word) = if how == Archive::Reject { (ForkState::Rejected, receipts::REJECTED) } else { (ForkState::Withdrawn, receipts::WITHDRAWN) };
    row.state = state;
    done(&Settled { forks: vec![ForkSettled { fork: row.fork, state, head_move: None }], head: None }, act.put_fork(&place, &row)?, Some(word))
}

// CHOICE[DOCED-7]: the undo of a reject and of a withdraw is a declared verb.
pub(super) fn reopen(act: &Act, args: ForkRef) -> Result<Answer, Refusal> {
    let mut row = act.fork_row(args.fork)?;
    let (place, _) = act.entity(args.fork.entity)?;
    if !row.state.is_archived() {
        return Err(Refusal::new(words::FORK_NOT_ARCHIVED, "only a rejected or a withdrawn fork is opened again"));
    }
    row.state = ForkState::Open;
    done(&Settled { forks: vec![ForkSettled { fork: row.fork, state: row.state, head_move: None }], head: None }, act.put_fork(&place, &row)?, Some(receipts::REOPENED))
}
