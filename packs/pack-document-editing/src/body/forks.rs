//! The fork's life: `fork`, `rewrite`, `accept`, `undo_accept`, `reject`, `withdraw`, `reopen` (PORT of the old
//! `crates/oneiron/src/entity_doc/forks.rs`, lines 368 to 474 and 680 to 791). The rules are `fork_settlement`'s;
//! the fork's line and the merge are the core's (`fork_at`, `import`); the fork's row holds its state.
//!
//! Who may settle is judged before this body runs: an accept with no power is held and Check-in asks; the asker's
//! own answer is refused by the core. Nothing here reads a power. The body refuses a verdict on a proposal an agent
//! or a machine opened from that same actor (`verdict_is_not_the_openers`).

use super::edit::{changed_runs, changes_to, sources_fit};
use super::{Act, PURPOSE_HEAD_MOVE, PURPOSE_PROPOSAL, done, head_move_key, not_shown, over_bound, proposal_key, stored};
use crate::fork_settlement::{AcceptStep, ForkToSettle, HeadAt, HeadChange, SettleRefusal, Settlement, plan_accept, plan_fork_settlement};
use crate::forms::{
    AcceptArgs, AcceptHow, ForkArgs, ForkRef, ForkRow, ForkSettled, ForkState, Forked, HeadMoveHow, HeadMoveRow, ProposalRow, REASON_BYTES, Reopened, RewriteArgs, Settled, TEXT_BYTES,
    UndoAcceptArgs, Verdict,
};
use std::collections::BTreeMap;
use crate::anchored_edit::whole_text_says_new;
use crate::{keys, kinds, receipts, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::document::{DocumentId, DocumentRead, Version};
use core_pack_api::rows::memory::{EntityId, WriterClass, document_op_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, KindDecl, RowKey};

fn refusal_of(why: SettleRefusal) -> Refusal {
    match why {
        SettleRefusal::AlreadySettled => Refusal::new(words::FORK_NOT_OPEN, "the fork is not open: it was merged, switched, rejected or withdrawn"),
        SettleRefusal::BaseMoved => Refusal::new(words::BASE_MOVED, "the head moved since the fork's base (an earlier fork of the same accept moves it too): a switch would lose its edits; a merge still works"),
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

/// Opens a fork of `entity`'s head at the version `base` was read at: the core's fork, the fork's row, and its
/// proposal (joined by id, or started). A declared rewrite also writes its whole text on the fork, in the same
/// batch.
pub(super) fn open_fork(act: &Act, (place, kind): (&Place, &KindDecl), entity: EntityId, base: &DocumentRead, proposal: Option<Id>, reason: Option<String>, rewrite: Option<(&str, &[RowKey])>) -> Result<(Forked, Batch), Refusal> {
    if reason.as_ref().is_some_and(|r| r.len() > REASON_BYTES) {
        return Err(over_bound("the proposal's reason"));
    }
    let writer = act.writer();
    let head = DocumentId::head(entity);
    let (fork, mut batch) = match rewrite.filter(|(text, _)| whole_text_says_new(text, &base.text)) {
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
            let (fork, _, batch) = act.memory.fork_at_and_edit(act.view, kind, &writer, head, &base.version, changes, act.source(), &written_from)?;
            (fork, batch)
        }
        None => act.memory.fork_at(act.view, kind, &writer, head, &base.version)?,
    };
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
            // The opener's proved writer class is kept: a verdict on a proposal an agent or a machine opened is not that
            // same writer's (`verdict_is_not_the_openers`).
            batch = batch.and(act.put_proposal(place, entity, &ProposalRow { proposal: id, opener: act.cx.actor, reason, opener_class: Some(writer.writer.class) })?);
            id
        }
    };
    let row = ForkRow { fork, base: base.version.clone(), proposal, opener: act.cx.actor, rewrite: rewrite.is_some(), state: ForkState::Open, opened_at: act.cx.at, reopened: None };
    batch = batch.and(act.put_fork(place, &row)?);
    Ok((Forked { fork, base: row.base, proposal }, batch))
}

pub(super) fn fork(act: &Act, args: ForkArgs) -> Result<Answer, Refusal> {
    let (place, kind) = act.entity(args.entity)?;
    let base = act.text(DocumentId::head(args.entity), args.at.as_ref())?;
    let (forked, batch) = open_fork(act, (&place, &kind), args.entity, &base, args.proposal, args.reason, None)?;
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
    let (forked, batch) = open_fork(act, (&place, &kind), args.entity, &base, args.proposal, args.reason, Some((&args.text, &args.sources)))?;
    done(&forked, batch, Some(receipts::REWRITE_FORKED))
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
fn verdict_is_not_the_openers(act: &Act, entity: EntityId, proposal: Id) -> Result<(), Refusal> {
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

pub(super) fn accept(act: &Act, args: AcceptArgs) -> Result<Answer, Refusal> {
    let (entity, pending, how, each): (_, Vec<ForkRow>, _, BTreeMap<_, _>) = match args {
        AcceptArgs::Fork { fork, how } => (fork.entity, vec![act.fork_row(fork)?], how, BTreeMap::new()),
        AcceptArgs::Proposal { entity, proposal, how, each } => {
            // The forks of one proposal settle together: every open fork of it that this act is shown.
            let pending: Vec<ForkRow> = act.rows_of::<ForkRow>(&kinds::FORK, entity).into_iter().filter(|f| f.proposal == proposal && f.state == ForkState::Open).collect();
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
    let head_line = DocumentId::head(entity);
    let head = act.text(head_line, None)?;
    let to_settle = pending.into_iter().map(|row| {
        let settlement = match each.get(&row.fork).copied().unwrap_or(Verdict::Accept(how)) {
            Verdict::Accept(AcceptHow::Merge) => Settlement::Merge,
            Verdict::Accept(AcceptHow::Switch) => Settlement::Switch,
            Verdict::Reject => Settlement::Reject,
        };
        ForkToSettle { settlement, is_pending: row.state == ForkState::Open, base: HeadAt { document: head_line, version: row.base.clone() }, fork: row }
    });
    // One batch for the whole accept, or none: the first fork that cannot settle refuses the act. The plan walks
    // the forks in order on the head as the accept moves it.
    let mut imports = Batch::new();
    let mut brought_in = 0;
    let steps = plan_accept(&head_line, head.version.clone(), to_settle, |row: &ForkRow, _head_then: &Version| {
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
        let fork = act.text(row.fork, None)?;
        let (after, wrote) = act.memory.import(act.view, &kind, &act.writer(), head_line, row.fork, &fork.version)?;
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
            HeadChange::ForkMergedIn => ForkState::Merged,
            HeadChange::SwitchedToFork => ForkState::Switched,
        };
        let head_move = match moved {
            None => None,
            // Each head move names the head's true version before and after ITS step.
            Some((before, after)) => {
                let head_move = Id::of(PURPOSE_HEAD_MOVE, &[&entity.id().to_stored(), &row.fork.fork.map(|op| op.id().to_stored()).unwrap_or([0; 33]), &act.cx.act.to_stored()]);
                let how = if change == HeadChange::SwitchedToFork { HeadMoveHow::Switch } else { HeadMoveHow::Merge };
                let moved = HeadMoveRow { head_move, before, after: after.clone(), how, fork: row.fork, at: act.cx.at, undone: false };
                batch = batch.and(act.put_head_move(&place, entity, &moved)?);
                head_after = Some(after);
                Some(head_move)
            }
        };
        batch = batch.and(act.put_fork(&place, &row)?);
        forks.push(ForkSettled { fork: row.fork, state: row.state, head_move });
    }
    let ends_in = word_of(&forks);
    done(&Settled { forks, head: head_after }, batch, Some(ends_in))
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
    // The head reads again as it read before the accept: one operation of the core's, made on the accepted version,
    // that changes only the runs the accept changed. No operation is taken away: the accepted text stays readable
    // at its version. The words it puts back are a copy of older words: it is written from the rows THEY were
    // written from, so an erase of such a row reaches the copy too (no unsourced copy of historic text).
    let before = act.text(head_line, Some(&moved.before))?;
    let runs = changed_runs(&head.text, &before.text).ok_or_else(|| Refusal::new(words::UNDO_TOO_LARGE, "the accept changed more characters than one undo puts back: accept a fork that restores the old text, or edit it back"))?;
    let restored: Vec<_> = runs.iter().flat_map(|run| before.places[run.text.0..run.text.1].iter().copied()).collect();
    let sources = sources_of_words(act, args.entity, &restored)?;
    let chars: Vec<char> = before.text.chars().collect();
    let changes = runs.iter().map(|run| core_pack_api::document::TextChange { from: head.cursor(run.base.0), to: head.cursor(run.base.1), insert: chars[run.text.0..run.text.1].iter().collect() }).collect();
    let (after, mut batch) = act.memory.edit(act.view, &kind, &act.writer(), head_line, &head.version, changes, act.source(), &sources)?;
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
    done(&Settled { forks: vec![ForkSettled { fork: row.fork, state, head_move: None }], head: None }, act.put_fork(&place, &row)?, Some(word))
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
    done(&Settled { forks: vec![ForkSettled { fork: row.fork, state: row.state, head_move: None }], head: None }, act.put_fork(&place, &row)?, Some(receipts::REOPENED))
}
