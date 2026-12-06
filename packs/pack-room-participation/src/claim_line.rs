//! The claim line of one turn, read from its rows (the design's part 4.2). A row takes the line at a generation or
//! frees it; rows are never changed and meet as a set, so every reader, on every machine, settles the same way from
//! the same rows ([`crate::claim_settle`]). Values in, values out: the body reads the rows and writes the move.

use crate::claim_settle::{ClaimRow, SettleRefusal, claim_that_holds};
use crate::forms::OnceScope;
use std::collections::BTreeSet;

/// One row of a turn's line, as the caller read it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct LineRow<A> {
    pub agent: A,
    pub generation: u64,
    /// True for the row that frees the line.
    pub frees: bool,
}

/// What a turn's line reads as. `next` is the generation a new claim takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Line<A> {
    Free { next: u64 },
    Held { holder: A, generation: u64, next: u64 },
}

/// The line the rows settle to. A claim is live while no row frees it; of the live claims the one
/// [`claim_that_holds`] picks holds the line (an answer seals its claim; else the higher generation, then the lower
/// agent, which is the lower row key). `answerers` spoke the slot's posted answers.
pub fn read_line<A: Ord + Clone>(rows: &[LineRow<A>], answerers: &BTreeSet<A>) -> Result<Line<A>, SettleRefusal> {
    let freed: BTreeSet<(&A, u64)> = rows.iter().filter(|row| row.frees).map(|row| (&row.agent, row.generation)).collect();
    let live: Vec<ClaimRow<(A, u64), A>> = rows
        .iter()
        .filter(|row| !row.frees && !freed.contains(&(&row.agent, row.generation)))
        .map(|row| ClaimRow { row: (row.agent.clone(), row.generation), holder: Some(row.agent.clone()), generation: row.generation })
        .collect();
    let next = rows.iter().map(|row| row.generation).max().map_or(1, |highest| highest.saturating_add(1));
    Ok(match claim_that_holds(&live, answerers)? {
        Some(claim) => Line::Held { holder: claim.row.0.clone(), generation: claim.generation, next },
        None => Line::Free { next },
    })
}

/// What a claim of `agent` does on a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaimMove<A> {
    /// Write the claim row of this generation.
    Take { generation: u64 },
    /// The agent holds the line already: answer the same, write nothing.
    HoldsAlready { generation: u64 },
    /// Another agent holds it: `room.line_held`.
    HeldBy { holder: A, generation: u64 },
}

/// The move of a claim. `holder_released`: the caller found that the holder no longer stands there (it lost its
/// place on the roster or in the audience, or its try ended): the claim takes the line over at the next generation.
pub fn claim_move<A: Ord + Clone>(line: &Line<A>, agent: &A, holder_released: bool) -> ClaimMove<A> {
    match line {
        Line::Free { next } => ClaimMove::Take { generation: *next },
        Line::Held { holder, generation, .. } if holder == agent => ClaimMove::HoldsAlready { generation: *generation },
        Line::Held { next, .. } if holder_released => ClaimMove::Take { generation: *next },
        Line::Held { holder, generation, .. } => ClaimMove::HeldBy { holder: holder.clone(), generation: *generation },
    }
}

/// What a release of `agent`'s claim of `generation` does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleaseMove {
    /// Write the row that frees it.
    Free,
    /// It is freed already: answer the same, write nothing.
    FreeAlready,
    /// The agent took no claim of that generation: `room.slot_scope`.
    NotTaken,
}

pub fn release_move<A: Ord>(rows: &[LineRow<A>], agent: &A, generation: u64) -> ReleaseMove {
    let mine = |frees: bool| rows.iter().any(|row| &row.agent == agent && row.generation == generation && row.frees == frees);
    match (mine(false), mine(true)) {
        (false, _) => ReleaseMove::NotTaken,
        (true, true) => ReleaseMove::FreeAlready,
        (true, false) => ReleaseMove::Free,
    }
}

/// The scope of the slot a claim answers with: the agent's own slot when the turn addresses it (each named agent
/// answers once), the turn's one slot when it does not (one answer of anybody).
pub fn slot_scope<A: PartialEq>(addressed: &[A], agent: &A) -> OnceScope {
    if addressed.contains(agent) { OnceScope::Author } else { OnceScope::All }
}

/// Whether a turn admits a claim of `claimant` (the old claim door's "not addressed", old
/// `crates/oneiron/src/workspace_roster/rooms/mod.rs`, ARCH-0006a): an agent speaks only when the turn names it or
/// it holds an open task of the turn's thread, so it claims no turn that names others and none that names nobody
/// either. A person still may claim a turn that names nobody; on a turn that names others a person is admitted
/// only when it is named: the task ground is an AGENT's alone and is never asked for a person (the old door gave
/// a person none, old `workspace_roster/rooms/participation.rs`, `held_task_in_txn`). `is_a_person` is the PROVED
/// class of the act's actor: a caller whose class is not proved is no person.
// NEED[ROSTER]: the old door's third ground, "it leads the room" (a project's leader answers a person's turn that
// names no agent), and which of the named are agents, are the roster's to say. Until its read is there an agent
// with no name in the turn and no task is refused on EVERY turn, the unnamed one too, and a turn that names
// anybody admits only the named and an agent that holds a task.
pub fn addressed_admits<A: PartialEq>(addressed: &[A], claimant: &A, is_a_person: bool, holds_open_task: impl FnOnce() -> bool) -> bool {
    addressed.contains(claimant) || if is_a_person { addressed.is_empty() } else { holds_open_task() }
}

/// What the task ground reads of one answer of a paged list asked for one task. `C`: the list's cursor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskPage<C> {
    /// The answer holds a task.
    Holds,
    /// No task among the rows this answer walked, and more rows stand after the cursor.
    GoOnAfter(C),
    /// No task, and no row is left to walk.
    End,
}

/// The task ground over EVERY page of a paged list: `page_after` asks the page after a cursor (`None`: the first;
/// it answers `None` when the read is refused or does not read). `Some(true)` at the first page that holds a
/// task; `Some(false)` when the last page held none. No page is skipped and none is taken for the whole: a holder
/// whose task sorts after any number of other rows is found. A cursor that does not move on is no walk in order
/// and ends it. `pages_most` is the walk's ceiling in code, set high (it keeps the process alive, it is no
/// policy): `None` when more pages than that came, which is never "no task".
pub fn holds_a_task_on_some_page<C: Ord>(pages_most: usize, mut page_after: impl FnMut(Option<&C>) -> Option<TaskPage<C>>) -> Option<bool> {
    let mut after: Option<C> = None;
    for _ in 0..pages_most {
        match page_after(after.as_ref()) {
            Some(TaskPage::Holds) => return Some(true),
            Some(TaskPage::GoOnAfter(next)) if after.as_ref().is_none_or(|after| next > *after) => after = Some(next),
            _ => return Some(false),
        }
    }
    None
}

/// What the hook reads of one agent's post that says which turn it answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostOnALine<'a, A> {
    pub agent: &'a A,
    /// The scope of the post's `once_for`.
    pub scope: OnceScope,
    /// The scope the agent's live claim answered with, where the caller read one.
    pub claimed_scope: Option<OnceScope>,
    /// `room.claim_before_speaking`.
    pub claim_before_speaking: bool,
}

/// Why the hook skips a post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkipFor<A> {
    /// It answers a turn whose line it does not hold; `Some`: the holder.
    LineHeld(Option<A>),
    /// Its `once_for` is not in the scope of its slot.
    SlotScope,
    /// It carries no `once_for`: it says no slot it answers.
    NoOnceFor,
    /// Its arguments do not decode as the head of a post.
    Unreadable,
    /// The line of the turn it answers holds more rows than one read takes.
    LineOverCeiling,
}

/// What the hook could read of an agent's post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PostRead<'a, A> {
    /// Its arguments do not decode as the head of a post.
    Unreadable,
    /// It carries no `once_for`.
    NoOnceFor,
    /// It answers a turn whose line holds more rows than one read takes.
    LineOverCeiling,
    /// It answers a turn whose line was read.
    OnALine(Line<A>, PostOnALine<'a, A>),
}

/// The hook's whole rule for an agent's post. It fails CLOSED: with the guard on, a post the hook cannot place on
/// a line is skipped, as the old guard refused every post of an agent that named no claimed turn (old
/// `crates/oneiron/src/workspace_roster/rooms/witness.rs`, `reply_to.ok_or_else(invalid)`).
// NEED[ROSTER]: the old guard's one exception, the first turn of an agent whose offer card was accepted (it lands
// in place of a claim), is judged from the roster's read of the add; until then that turn takes a claim too.
pub fn guard_agent_post<A: Ord + Clone>(read: &PostRead<'_, A>, claim_before_speaking: bool) -> Option<SkipFor<A>> {
    match read {
        PostRead::OnALine(line, post) => guard_post(line, post),
        _ if !claim_before_speaking => None,
        PostRead::Unreadable => Some(SkipFor::Unreadable),
        PostRead::NoOnceFor => Some(SkipFor::NoOnceFor),
        PostRead::LineOverCeiling => Some(SkipFor::LineOverCeiling),
    }
}

/// The hook's rule for the line (the design's part 3.4): with the guard on, a post that answers a turn is let
/// through only from the holder of that turn's line; and a post never carries another scope than its claim's.
/// It only refuses more: `None` lets the post go on to every other check.
// CHOICE[ROOM-guard]: with `room.claim_before_speaking` off the line is not asked, and one answer per slot rests on `once_for` alone.
pub fn guard_post<A: Ord + Clone>(line: &Line<A>, post: &PostOnALine<'_, A>) -> Option<SkipFor<A>> {
    if post.claimed_scope.is_some_and(|claimed| claimed != post.scope) {
        return Some(SkipFor::SlotScope);
    }
    if !post.claim_before_speaking {
        return None;
    }
    match line {
        Line::Held { holder, .. } if holder == post.agent => None,
        Line::Held { holder, .. } => Some(SkipFor::LineHeld(Some(holder.clone()))),
        Line::Free { .. } => Some(SkipFor::LineHeld(None)),
    }
}
