// PORTED FROM crates/oneiron/src/conversation_dag/topology.rs, graph.rs, thread_projection.rs, reply.rs, writes.rs @ fc850abbb26
//! The shape of one conversation as plain values: the parent a record may take across sessions, the chain from a
//! record to its root, a thread read root first with no forks, the threads that hang off a trunk record, the main
//! line a head move marks, and the checks of an append. Nothing here reads a row: the spine hands in the records of
//! one conversation as [`ShapeRecord`]s and writes what these functions answer.

use core_pack_api::base::Id;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// The most records one conversation's shape is built from. A larger set is refused, never cut.
pub const SHAPE_RECORDS_MAX: usize = 1_000_000;

/// Whether a typed record continues the trunk or a thread.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecordKind {
    Record,
    Thread,
}

impl RecordKind {
    pub fn from_thread(thread: bool) -> Self {
        if thread { Self::Thread } else { Self::Record }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Record => "record",
            Self::Thread => "thread",
        }
    }
}

/// Where a record's session sits: an ordinary session, or a sub-session a child run spawned at an anchor turn.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionPlacement {
    Ordinary { session: Id },
    Spawned { session: Id, anchor: Id },
}

impl SessionPlacement {
    pub fn session(self) -> Id {
        match self {
            Self::Ordinary { session } | Self::Spawned { session, .. } => session,
        }
    }

    pub fn anchor(self) -> Option<Id> {
        match self {
            Self::Ordinary { .. } => None,
            Self::Spawned { anchor, .. } => Some(anchor),
        }
    }
}

/// Why a shape refuses. `reason` is the old refusal's text; [`ShapeRefused::StaleHead`] is the pack's
/// `talk.stale_head`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShapeRefused {
    ParentCrossesSubSession,
    ParentEntersSubSession,
    Cycle,
    NotInConversation,
    TwoParents,
    HeadEntersThread,
    SubSessionOnTrunk,
    StaleHead,
    ThreadContinuationOffThread,
    SubSessionRootOffAnchor,
    ParentRequired,
    TooManyRecords,
    BranchOtherSession,
    SpanHasForks,
    SpanAnchorNotAncestor,
    SpanNeedsReply,
    SpanNotReplyChain,
    SpanOtherSession,
    SpanCrossesWithoutSpawn,
    SpanExitsWorker,
}

impl ShapeRefused {
    pub fn reason(self) -> &'static str {
        match self {
            Self::ParentCrossesSubSession => "received Parent crosses sub-session boundary",
            Self::ParentEntersSubSession => "received Parent enters another sub-session",
            Self::Cycle => "the parents of a record make a cycle",
            Self::NotInConversation => "record is not in the conversation",
            Self::TwoParents => "record needs exactly one Parent",
            Self::HeadEntersThread => "HEAD never enters a thread",
            Self::SubSessionOnTrunk => "sub-session records cannot enter the trunk",
            Self::StaleHead => "the head moved since the writer read it",
            Self::ThreadContinuationOffThread => "thread continuations must use reply_in_thread",
            Self::SubSessionRootOffAnchor => "sub-session root must continue its spawning turn",
            Self::ParentRequired => "nonempty conversation requires a Parent",
            Self::TooManyRecords => "the conversation holds more records than one shape is built from (the ceiling in code SHAPE_RECORDS_MAX, 1000000)",
            Self::BranchOtherSession => "branch anchor belongs to another session",
            Self::SpanHasForks => "branch span requires no forks",
            Self::SpanAnchorNotAncestor => "branch span anchor is not an ancestor",
            Self::SpanNeedsReply => "branch span needs a reply",
            Self::SpanNotReplyChain => "branch span is not a reply chain",
            Self::SpanOtherSession => "branch span contains another session",
            Self::SpanCrossesWithoutSpawn => "branch span crosses a session without a spawn",
            Self::SpanExitsWorker => "branch span exits a worker session",
        }
    }
}

impl fmt::Display for ShapeRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.reason())
    }
}

/// The one rule for a Parent across sessions, local and received alike: ordinary containment is not a spawned
/// scope. `source` is the placement of the record that takes the parent, `target` the parent's. Answers the
/// spawning anchor of `source`, if any.
pub fn parent_boundary(
    source: Option<SessionPlacement>,
    target: Option<SessionPlacement>,
    target_id: Id,
) -> Result<Option<Id>, ShapeRefused> {
    let anchor = source.and_then(SessionPlacement::anchor);
    if let Some(anchor) = anchor
        && target_id != anchor
        && target.map(SessionPlacement::session) != source.map(SessionPlacement::session)
    {
        return Err(ShapeRefused::ParentCrossesSubSession);
    }
    if Some(target_id) != anchor
        && let Some(SessionPlacement::Spawned { session, .. }) = target
        && source.map(SessionPlacement::session) != Some(session)
    {
        return Err(ShapeRefused::ParentEntersSubSession);
    }
    Ok(anchor)
}

/// One record of a conversation as the shape reads it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ShapeRecord {
    pub id: Id,
    pub parent: Option<Id>,
    /// A thread record, or a record bound to a thread (FIX 2951).
    pub thread: bool,
    /// Not deleted and not erased.
    pub live: bool,
    /// Its session's placement, when it is in a session; a `Spawned` one is a sub-session's record.
    pub placement: Option<SessionPlacement>,
    /// When it was written: the start of its valid time.
    pub at: u64,
}

impl ShapeRecord {
    fn sub_session(&self) -> bool {
        matches!(self.placement, Some(SessionPlacement::Spawned { .. }))
    }
}

/// A trunk record's thread, read root first with no forks.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ThreadSummary {
    pub root: Id,
    pub tip: Id,
    /// At least 1: a trunk with no reply has no summary.
    pub count: u64,
    pub last_at: u64,
}

/// The main line to a record a head move makes: the path root first, and each parent's main child.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MainLine {
    pub path: Vec<Id>,
    /// `(parent, main child)` for each step of `path`; the head itself has no main child.
    pub marks: Vec<(Id, Id)>,
}

/// An append as the shape checks it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AppendAsk {
    /// The new record's id.
    pub id: Id,
    pub parent: Option<Id>,
    /// It continues a thread, not the trunk.
    pub thread: bool,
    /// It moves the head to itself.
    pub advance: bool,
    /// The head as it stands now on this machine.
    pub head: Option<Id>,
    /// The placement of the session it is written in.
    pub placement: Option<SessionPlacement>,
}

/// What an append that passed changes: the head after it, and the main-line mark it adds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AppendPlan {
    pub head: Option<Id>,
    pub mark: Option<(Id, Id)>,
    /// The spawning anchor of the append's session, when it is a sub-session's.
    pub spawning_turn: Option<Id>,
}

/// The records of one conversation, indexed by id and by parent.
#[derive(Clone, Debug, Default)]
pub struct ConversationShape {
    records: BTreeMap<Id, ShapeRecord>,
    children: BTreeMap<Id, BTreeSet<Id>>,
}

impl ConversationShape {
    /// Indexes `records`. A second record with an id already seen is a record with two parents.
    pub fn new(records: impl IntoIterator<Item = ShapeRecord>) -> Result<Self, ShapeRefused> {
        let mut shape = Self::default();
        for record in records {
            if shape.records.len() == SHAPE_RECORDS_MAX {
                return Err(ShapeRefused::TooManyRecords);
            }
            if shape.records.insert(record.id, record).is_some() {
                return Err(ShapeRefused::TwoParents);
            }
            if let Some(parent) = record.parent {
                shape.children.entry(parent).or_default().insert(record.id);
            }
        }
        Ok(shape)
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    fn record(&self, id: Id) -> Result<&ShapeRecord, ShapeRefused> {
        self.records.get(&id).ok_or(ShapeRefused::NotInConversation)
    }

    fn children(&self, id: Id) -> impl Iterator<Item = &ShapeRecord> {
        self.children.get(&id).into_iter().flatten().filter_map(|child| self.records.get(child))
    }

    /// The chain from the root to `leaf`, root first. Every record on it must be in the conversation.
    pub fn chain_to_root(&self, leaf: Id) -> Result<Vec<Id>, ShapeRefused> {
        let mut records = Vec::new();
        let mut seen = BTreeSet::new();
        let mut cursor = Some(leaf);
        while let Some(id) = cursor {
            if !seen.insert(id) {
                return Err(ShapeRefused::Cycle);
            }
            records.push(id);
            cursor = self.record(id)?.parent;
        }
        records.reverse();
        Ok(records)
    }

    /// The thread under `anchor`, root first with no forks: at each step the live thread child with the smallest
    /// id, in `session` when one is named (`Some(None)`: a child in no session). A thread continues on its
    /// parents; what a reply answers may lie on the trunk.
    pub fn thread_chain(&self, anchor: Id, session: Option<Option<Id>>) -> Result<Vec<Id>, ShapeRefused> {
        let mut current = anchor;
        let mut seen = BTreeSet::from([anchor]);
        let mut replies = Vec::new();
        loop {
            let mut selected = None;
            for child in self.children(current) {
                if !seen.insert(child.id) {
                    return Err(ShapeRefused::Cycle);
                }
                if !child.live || !child.thread {
                    continue;
                }
                let in_session =
                    session.is_none_or(|session| child.placement.map(SessionPlacement::session) == session);
                if selected.is_none() && in_session {
                    selected = Some(child.id);
                }
            }
            let Some(next) = selected else { break };
            replies.push(next);
            current = next;
        }
        Ok(replies)
    }

    /// The thread of `trunk` summed up for `talk.line`: its root, its tip, its count and its last time.
    pub fn thread_summary(&self, trunk: Id) -> Result<Option<ThreadSummary>, ShapeRefused> {
        let replies = self.thread_chain(trunk, None)?;
        let (Some(&root), Some(&tip)) = (replies.first(), replies.last()) else {
            return Ok(None);
        };
        let mut last_at = 0;
        for id in &replies {
            last_at = last_at.max(self.record(*id)?.at);
        }
        Ok(Some(ThreadSummary { root, tip, count: replies.len() as u64, last_at }))
    }

    /// The roots of the threads that hang off `trunk`, in id order: its live thread children but its main child.
    pub fn thread_roots(&self, trunk: Id, main_child: Option<Id>) -> Vec<Id> {
        self.children(trunk)
            .filter(|child| child.live && child.thread && Some(child.id) != main_child)
            .map(|child| child.id)
            .collect()
    }

    /// The main line a head move to `record` makes. The head never enters a thread or a sub-session.
    pub fn main_line_to(&self, record: Id) -> Result<MainLine, ShapeRefused> {
        let path = self.chain_to_root(record)?;
        for id in &path {
            let on_path = self.record(*id)?;
            if on_path.thread {
                return Err(ShapeRefused::HeadEntersThread);
            }
            if on_path.sub_session() {
                return Err(ShapeRefused::SubSessionOnTrunk);
            }
        }
        let marks = path.windows(2).map(|pair| (pair[0], pair[1])).collect();
        Ok(MainLine { path, marks })
    }

    /// The checks of an append, in the old order, and what it changes. A fork is a second child of one parent and
    /// copies nothing (TALK-I1); the head moves only from the head that stands, and a thread never moves it
    /// (TALK-I2).
    pub fn plan_append(&self, ask: &AppendAsk) -> Result<AppendPlan, ShapeRefused> {
        if ask.thread && ask.advance {
            return Err(ShapeRefused::HeadEntersThread);
        }
        if ask.advance && ask.parent != ask.head {
            return Err(ShapeRefused::StaleHead);
        }
        let spawning_turn = ask.placement.and_then(SessionPlacement::anchor);
        if spawning_turn.is_some() && ask.advance {
            return Err(ShapeRefused::StaleHead);
        }
        if let Some(parent) = ask.parent {
            for ancestor in self.chain_to_root(parent)? {
                if !ask.thread && self.record(ancestor)?.thread {
                    return Err(ShapeRefused::ThreadContinuationOffThread);
                }
            }
            let target = if Some(parent) == spawning_turn { None } else { self.record(parent)?.placement };
            parent_boundary(ask.placement, target, parent)?;
        } else {
            if spawning_turn.is_some() {
                return Err(ShapeRefused::SubSessionRootOffAnchor);
            }
            if !self.is_empty() {
                return Err(ShapeRefused::ParentRequired);
            }
        }
        Ok(AppendPlan {
            head: if ask.advance { Some(ask.id) } else { ask.head },
            mark: ask.parent.filter(|_| ask.advance).map(|parent| (parent, ask.id)),
            spawning_turn,
        })
    }

    /// Whether a record written under `parent` reads from `turn` (a quote's turn): a room-level turn, neither a
    /// thread reply nor a sub-session's, reads from every branch; any other only from a branch that runs through it.
    pub fn branch_reads(&self, parent: Option<Id>, turn: Id) -> Result<bool, ShapeRefused> {
        let quoted = self.record(turn)?;
        if !quoted.thread && !quoted.sub_session() {
            return Ok(true);
        }
        Ok(match parent {
            Some(parent) => self.chain_to_root(parent)?.contains(&turn),
            None => false,
        })
    }

    /// The session a branch anchor belongs to: a sub-session's record is read only inside its own session, named
    /// as `session`; any other anchor answers `None`.
    pub fn branch_anchor_session(&self, anchor: Id, session: Option<Id>) -> Result<Option<Id>, ShapeRefused> {
        let record = self.record(anchor)?;
        if !record.sub_session() {
            return Ok(None);
        }
        let membership = record.placement.map(SessionPlacement::session);
        if session.is_none() || session != membership {
            return Err(ShapeRefused::BranchOtherSession);
        }
        Ok(membership)
    }

    /// The exact reply chain after `after` through `through` (for `talk.read.span`): neither the head nor a newer
    /// sibling enters it, and `after` itself is not covered. Each step is a thread reply of the step before; in
    /// `session` when one is named; a session changes only into a sub-session at its spawning turn, and never
    /// from a sub-session back to a plain one.
    pub fn branch_span(
        &self,
        after: Id,
        through: Id,
        session: Option<Id>,
        include_forks: bool,
    ) -> Result<Vec<Id>, ShapeRefused> {
        if include_forks {
            return Err(ShapeRefused::SpanHasForks);
        }
        let mut parent = *self.record(after)?;
        let path = self.chain_to_root(through)?;
        let boundary = path.iter().position(|id| *id == after).ok_or(ShapeRefused::SpanAnchorNotAncestor)?;
        let replies = &path[boundary + 1..];
        if replies.is_empty() {
            return Err(ShapeRefused::SpanNeedsReply);
        }
        for reply in replies {
            let reply = *self.record(*reply)?;
            if !reply.thread || reply.parent != Some(parent.id) {
                return Err(ShapeRefused::SpanNotReplyChain);
            }
            let reply_session = reply.placement.map(SessionPlacement::session);
            if session.is_some_and(|selected| reply_session != Some(selected)) {
                return Err(ShapeRefused::SpanOtherSession);
            }
            if reply_session != parent.placement.map(SessionPlacement::session) {
                if reply.sub_session() {
                    if reply.placement.and_then(SessionPlacement::anchor) != Some(parent.id) {
                        return Err(ShapeRefused::SpanCrossesWithoutSpawn);
                    }
                } else if parent.sub_session() {
                    return Err(ShapeRefused::SpanExitsWorker);
                }
            }
            parent = reply;
        }
        Ok(replies.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::Purpose;

    const TEST: Purpose = Purpose::new("talk.test.record");

    fn id(n: u8) -> Id {
        Id::of(TEST, &[&[n]])
    }

    fn rec(n: u8, parent: Option<u8>, thread: bool) -> ShapeRecord {
        ShapeRecord { id: id(n), parent: parent.map(id), thread, live: true, placement: None, at: u64::from(n) }
    }

    fn ask(n: u8, parent: Option<u8>, head: Option<u8>) -> AppendAsk {
        AppendAsk {
            id: id(n),
            parent: parent.map(id),
            thread: false,
            advance: true,
            head: head.map(id),
            placement: None,
        }
    }

    #[test]
    fn a_fork_is_a_second_child_and_the_head_moves_only_from_the_head_that_stands() {
        let shape = ConversationShape::new([rec(1, None, false), rec(2, Some(1), false)]).unwrap();
        let plan = shape.plan_append(&ask(3, Some(2), Some(2))).unwrap();
        assert_eq!((plan.head, plan.mark), (Some(id(3)), Some((id(2), id(3)))));
        assert_eq!(shape.plan_append(&ask(4, Some(1), Some(2))), Err(ShapeRefused::StaleHead));
        let fork = AppendAsk { advance: false, ..ask(4, Some(1), Some(2)) };
        assert_eq!(
            shape.plan_append(&fork).unwrap(),
            AppendPlan { head: Some(id(2)), mark: None, spawning_turn: None }
        );
    }

    #[test]
    fn a_thread_never_moves_the_head_and_the_trunk_never_continues_a_thread() {
        let shape = ConversationShape::new([rec(1, None, false), rec(2, Some(1), true)]).unwrap();
        let thread = AppendAsk { thread: true, ..ask(3, Some(2), Some(1)) };
        assert_eq!(shape.plan_append(&thread), Err(ShapeRefused::HeadEntersThread));
        let reply = AppendAsk { advance: false, ..thread };
        assert_eq!(shape.plan_append(&reply).unwrap().head, Some(id(1)));
        let trunk = AppendAsk { advance: false, ..ask(3, Some(2), Some(1)) };
        assert_eq!(shape.plan_append(&trunk), Err(ShapeRefused::ThreadContinuationOffThread));
    }

    #[test]
    fn a_first_record_needs_an_empty_conversation_and_a_sub_session_root_its_anchor() {
        let empty = ConversationShape::new([]).unwrap();
        assert!(empty.plan_append(&ask(1, None, None)).is_ok());
        let shape = ConversationShape::new([rec(1, None, false)]).unwrap();
        assert_eq!(shape.plan_append(&ask(2, None, Some(1))), Err(ShapeRefused::StaleHead));
        let rootless = AppendAsk { advance: false, ..ask(2, None, Some(1)) };
        assert_eq!(shape.plan_append(&rootless), Err(ShapeRefused::ParentRequired));
        let spawned = Some(SessionPlacement::Spawned { session: id(9), anchor: id(1) });
        let sub_root = AppendAsk { placement: spawned, ..rootless };
        assert_eq!(empty.plan_append(&sub_root), Err(ShapeRefused::SubSessionRootOffAnchor));
        let sub_turn = AppendAsk { parent: Some(id(1)), ..sub_root };
        assert_eq!(shape.plan_append(&sub_turn).unwrap().spawning_turn, Some(id(1)));
        assert_eq!(shape.plan_append(&AppendAsk { advance: true, ..sub_turn }), Err(ShapeRefused::StaleHead));
    }

    #[test]
    fn a_parent_never_crosses_or_enters_a_sub_session() {
        let (a, b) = (id(7), id(8));
        let spawned = |session| Some(SessionPlacement::Spawned { session, anchor: id(1) });
        let ordinary = |session| Some(SessionPlacement::Ordinary { session });
        assert_eq!(parent_boundary(spawned(a), None, id(1)), Ok(Some(id(1))));
        assert_eq!(parent_boundary(spawned(a), ordinary(b), id(2)), Err(ShapeRefused::ParentCrossesSubSession));
        assert_eq!(parent_boundary(spawned(a), ordinary(a), id(2)), Ok(Some(id(1))));
        assert_eq!(parent_boundary(ordinary(a), spawned(b), id(2)), Err(ShapeRefused::ParentEntersSubSession));
        assert_eq!(parent_boundary(None, ordinary(b), id(2)), Ok(None));
    }

    #[test]
    fn a_thread_is_read_root_first_with_no_forks_and_skips_what_is_gone() {
        let mut gone = rec(2, Some(1), true);
        gone.live = false;
        let shape = ConversationShape::new([
            rec(1, None, false),
            gone,
            rec(3, Some(1), true),
            rec(4, Some(3), true),
            rec(5, Some(3), true),
            rec(6, Some(1), false),
        ])
        .unwrap();
        let first = id(4).min(id(5));
        assert_eq!(shape.thread_chain(id(1), None).unwrap(), vec![id(3), first]);
        let summary = shape.thread_summary(id(1)).unwrap().unwrap();
        assert_eq!((summary.root, summary.tip, summary.count), (id(3), first, 2));
        assert_eq!(shape.thread_roots(id(1), Some(id(6))), vec![id(3)]);
        assert_eq!(shape.thread_summary(id(6)).unwrap(), None);
    }

    #[test]
    fn a_thread_read_in_one_session_takes_only_its_children() {
        let mut other = rec(2, Some(1), true);
        other.placement = Some(SessionPlacement::Ordinary { session: id(20) });
        let shape = ConversationShape::new([rec(1, None, false), other, rec(3, Some(1), true)]).unwrap();
        assert_eq!(shape.thread_chain(id(1), Some(None)).unwrap(), vec![id(3)]);
        assert_eq!(shape.thread_chain(id(1), Some(Some(id(20)))).unwrap(), vec![id(2)]);
    }

    #[test]
    fn the_main_line_never_enters_a_thread_or_a_sub_session() {
        let mut sub = rec(4, Some(1), false);
        sub.placement = Some(SessionPlacement::Spawned { session: id(9), anchor: id(1) });
        let shape =
            ConversationShape::new([rec(1, None, false), rec(2, Some(1), false), rec(3, Some(2), true), sub]).unwrap();
        let line = shape.main_line_to(id(2)).unwrap();
        assert_eq!((line.path, line.marks), (vec![id(1), id(2)], vec![(id(1), id(2))]));
        assert_eq!(shape.main_line_to(id(3)), Err(ShapeRefused::HeadEntersThread));
        assert_eq!(shape.main_line_to(id(4)), Err(ShapeRefused::SubSessionOnTrunk));
    }

    #[test]
    fn a_branch_span_is_an_exact_reply_chain_that_enters_a_sub_session_only_at_its_spawn() {
        let spawned = |anchor| Some(SessionPlacement::Spawned { session: id(30), anchor: id(anchor) });
        let mut worker = rec(4, Some(3), true);
        worker.placement = spawned(3);
        let mut stray = rec(6, Some(5), true);
        stray.placement = spawned(1);
        let mut back = rec(7, Some(4), true);
        back.placement = None;
        let shape = ConversationShape::new([
            rec(1, None, false),
            rec(2, Some(1), true),
            rec(3, Some(2), true),
            worker,
            rec(5, Some(1), true),
            stray,
            back,
        ])
        .unwrap();
        assert_eq!(shape.branch_span(id(1), id(4), None, false).unwrap(), vec![id(2), id(3), id(4)]);
        assert_eq!(shape.branch_span(id(1), id(4), None, true), Err(ShapeRefused::SpanHasForks));
        assert_eq!(shape.branch_span(id(4), id(4), None, false), Err(ShapeRefused::SpanNeedsReply));
        assert_eq!(shape.branch_span(id(5), id(4), None, false), Err(ShapeRefused::SpanAnchorNotAncestor));
        assert_eq!(shape.branch_span(id(1), id(6), None, false), Err(ShapeRefused::SpanCrossesWithoutSpawn));
        assert_eq!(shape.branch_span(id(1), id(7), None, false), Err(ShapeRefused::SpanExitsWorker));
        assert_eq!(shape.branch_span(id(3), id(4), Some(id(31)), false), Err(ShapeRefused::SpanOtherSession));
        assert_eq!(shape.branch_span(id(3), id(4), Some(id(30)), false).unwrap(), vec![id(4)]);
        assert_eq!(shape.branch_span(id(2), id(2), None, false), Err(ShapeRefused::SpanNeedsReply));
        assert_eq!(shape.branch_anchor_session(id(4), Some(id(30))), Ok(Some(id(30))));
        assert_eq!(shape.branch_anchor_session(id(4), None), Err(ShapeRefused::BranchOtherSession));
        assert_eq!(shape.branch_anchor_session(id(2), None), Ok(None));
    }

    #[test]
    fn a_quote_reads_a_room_level_turn_from_any_branch_and_a_thread_turn_only_on_its_own() {
        let shape = ConversationShape::new([
            rec(1, None, false),
            rec(2, Some(1), true),
            rec(3, Some(2), true),
            rec(4, Some(1), true),
        ])
        .unwrap();
        assert_eq!(shape.branch_reads(None, id(1)), Ok(true));
        assert_eq!(shape.branch_reads(Some(id(4)), id(1)), Ok(true));
        assert_eq!(shape.branch_reads(Some(id(3)), id(2)), Ok(true));
        assert_eq!(shape.branch_reads(Some(id(4)), id(2)), Ok(false));
        assert_eq!(shape.branch_reads(None, id(2)), Ok(false));
    }

    #[test]
    fn a_cycle_a_stranger_and_a_second_parent_are_refused() {
        let shape = ConversationShape::new([rec(1, Some(2), false), rec(2, Some(1), false)]).unwrap();
        assert_eq!(shape.chain_to_root(id(1)), Err(ShapeRefused::Cycle));
        let shape = ConversationShape::new([rec(1, Some(9), false)]).unwrap();
        assert_eq!(shape.chain_to_root(id(1)), Err(ShapeRefused::NotInConversation));
        assert_eq!(
            ConversationShape::new([rec(1, None, false), rec(1, Some(2), false)]).err(),
            Some(ShapeRefused::TwoParents)
        );
    }
}
