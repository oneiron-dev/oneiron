//! The fold of a task's facts: who owns it, who it is assigned to, who holds it, whether it is cancelled. Facts
//! meet as a set: the fold gives the same standing for the same facts in any order. Pure: values in, values out.
// PORTED FROM crates/oneiron/src/task_authority/mod.rs and crates/oneiron/src/task_authority/binding_generation.rs @ fc850abbb26

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// How one try was disposed. A fact about the try, never a state of the task.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum TryDisposition {
    /// The start was refused: the try did not go on as a model's start.
    RefusedStart,
    /// The try went on. Recording it does not release an open try.
    Continued,
    /// A receipt of a row for this try. A different reason is a different receipt.
    RowReceipt,
}

/// One fact of a task. A fact is never changed and never taken back; there is no fact for "done", for a give-back
/// or for a lapse (a result or a report closes a try).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Fact {
    /// Who owns the task: its maker.
    Owner { owner: Id },
    /// The task is assigned to `to` by `by`. `replaces`: the Assigned fact this one stands in place of (a reassign);
    /// `sets_aside`: the result a redo sets aside.
    Assigned { to: Id, by: Id, replaces: Option<Id>, sets_aside: Option<Id> },
    /// `by` accepted (or took) the task: the try `attempt`, its number, the try it follows (`after`, which must be
    /// closed for this fact to count) and the machine it was accepted on, where the core names one.
    Accepted { by: Id, attempt: Id, number: u32, after: Option<Id>, machine: Option<Id> },
    /// The parties of a consult: its asker and the one it is addressed to.
    ConsultAssignee { asker: Id, assignee: Option<Id> },
    /// The task is cancelled by `by`.
    Cancelled { by: Id },
    /// `by` acknowledged the task's end as it stood.
    Acked { by: Id },
    /// One occurrence of a habit: `by` checked in, and `checkin` is the child made for it. A fact of the HABIT, so
    /// that a habit's check-ins are read by its own key's prefix; the day is the day of the fact's stamp. (Added at
    /// the end of the form after its first publication.)
    CheckedIn { by: Id, checkin: Id },
    /// The task is given to `to` by `by` in a dispatch (`tasks.dispatch`, row m3-dispatch-many-by-a-seat): written by
    /// that verb alone, whose power the Gate judged at the act (the Owner's, or his gift by name), so it counts from
    /// its proved writer as an owner's Assigned does, in the first slot. (Added at the end of the form after its first
    /// publication.)
    Given { to: Id, by: Id },
    /// The task is closed by `by` with the result `result` (`tasks.steer`, row m3-steer-table-inside): written by
    /// that verb alone, whose power the Gate judged at the act, so the result it names closes the task as an
    /// owner's result with no try does. (Added at the end of the form after its first publication.)
    Closed { by: Id, result: Id },
    /// The task is opened again by `by`: the result `sets_aside` closes it no more (`tasks.steer`'s reopen).
    /// (Added at the end of the form after its first publication.)
    Reopened { by: Id, sets_aside: Id },
    /// A disposition of the try `attempt`, written by `by`: a refused start, a continuation, or a
    /// row receipt. It is a fact about the try, never a state of the task. (Added at the end of
    /// the form after its first publication.)
    TryDisposed { by: Id, attempt: Id, kind: TryDisposition, reason: String },
    Paused {
        by: Id,
        attempt: Id,
        reason: String,
        head: String,
        session: String,
        session_id: String,
        via: String,
    },
    Resumed { by: Id, pause: Id },
    /// A standing handed-in try released and paused by an authorized non-holder adapter
    /// (`tasks.pause_handed_in`), keeping adapter actor, counted holder, attempt, hand-in proof,
    /// ordinal, and pause metadata distinct. (Appended at tag 13 after prior variants.)
    PausedHandedIn {
        by: Id,
        holder: Id,
        attempt: Id,
        hand_in: Id,
        hand_in_seq: u64,
        reason: String,
        head: String,
        session: String,
        session_id: String,
        via: String,
    },
}

/// A fact as it is stored: its row's own id, who the Gate stamped as its writer, and when.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FactSeen {
    pub id: Id,
    pub fact: Fact,
    /// The writer by the Gate's stamp: a fact counts by who PROVABLY wrote it, never by a name inside it.
    pub written_by: Id,
    pub at: Moment,
}

/// Who holds a task: the one whose Accepted fact counts, with its try.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Holder {
    pub by: Id,
    pub attempt: Id,
    pub number: u32,
    pub at: Moment,
}

/// What a task's facts prove.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Standing {
    /// `None`: no Owner fact proves an owner, and nothing else of the task counts.
    pub owner: Option<Id>,
    /// The one the task is assigned to by the Assigned fact in force.
    pub assignee: Option<Id>,
    /// The Assigned fact a next one names as the one it stands in place of: the one in force, on a fork one of the
    /// forked ones, and after a take that was given back that take.
    pub assignment: Option<Id>,
    /// Two Assigned facts that name different people for the same assignment (two of the owner or the lead, or
    /// two takes that met): nobody is picked and both are named. The tries of both count, so nothing either of
    /// them finished is dropped; an Assigned of the owner that stands in place of the forked ones resolves it.
    pub fork: Option<(Id, Id)>,
    /// The Assigned fact in force is a take (its writer named itself on a task open to take).
    pub by_take: bool,
    /// The holder of the open try: the Accepted fact that counts and whose try is not closed.
    pub holder: Option<Holder>,
    /// Every try whose Accepted fact counts, open or closed, in the order of their numbers.
    pub tries: Vec<Holder>,
    /// The tries the fold itself closed: the open tries of one who stands no more (a taker over whose take an
    /// owner's Assigned stands; an assignee a reassign replaced before it met the accept). Such a try counts (a
    /// result it gets is kept), is never the open try and is not the try a next one follows.
    pub overruled: BTreeSet<Id>,
    pub cancelled: bool,
    /// The moment of the earliest Cancelled fact: a result that landed before it stands.
    pub cancelled_at: Option<Moment>,
    /// The newest acknowledgement.
    pub acked: Option<Moment>,
    /// The parties of a consult, when its facts name the same ones; `None` when none or when they differ.
    pub consult: Option<(Id, Option<Id>)>,
    /// The results a steering close names, each with the one who wrote the close (a Closed fact from its proved
    /// writer): such a result closes the task as an owner's result with no try does.
    pub closed_by_steering: BTreeSet<(Id, Id)>,
    /// The moment of the newest steering reopen (a Reopened fact from its proved writer; row m3-done-task-opens-again):
    /// the task is open again from there. Every Assigned (a give, a take) and every try stamped at or before it
    /// stands no more, so the reopened task reads open and is taken like any open task; the tries stay in `tries`.
    pub reopened_at: Option<Moment>,
    /// The tries a reopen ended: each try accepted at or before `reopened_at` that was still open (it ended at the
    /// close the reopen undid, or by the reopen). Such a try counts (a result it got is kept), is never the open try,
    /// and IS the try a next one follows (its number goes on).
    pub ended_by_reopen: BTreeSet<Id>,
}

impl Standing {
    /// Whether the newest acknowledgement answers an end of the task that was settled at `settled_at`: an end
    /// before the acknowledgement, or in its own moment, is answered; a later one never (an acknowledgement
    /// answers what stood when it was made).
    pub fn ack_answers(&self, settled_at: Moment) -> bool {
        self.acked.is_some_and(|acked| settled_at <= acked)
    }
}

/// What the fold is told beside the facts: values the body read, never a name inside a fact.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct FoldRules {
    /// The project's lead, who may assign beside the owner.
    pub lead: Option<Id>,
    /// The task is open to take: an Assigned fact whose writer names ITSELF counts (a take). An owner's Assigned
    /// for the same assignment stands over it.
    pub open_to_take: bool,
    /// The task is an ask: it takes no assignee (those asked are in its form), so Assigned facts are skipped.
    pub is_ask: bool,
}

/// Folds the facts of ONE task. `closed_tries`: the tries a result or a give-back closed; `given_back`: those of
/// them a give-back or a refusal closed. A fact that proves nothing (an assign by neither owner nor lead that is no
/// take, an accept by neither assignee nor owner, an accept whose earlier try is open) is skipped, never an error.
pub fn fold(facts: &[FactSeen], closed_tries: &BTreeSet<Id>, given_back: &BTreeSet<Id>, rules: &FoldRules) -> Standing {
    let mut standing = Standing::default();
    // The owner is proved by a fact its own writer wrote. Two facts that name different owners: nobody is picked,
    // and nothing else of the task counts (a forked proof is a refusal, not a coin flip).
    let owners: BTreeSet<Id> = facts.iter().filter_map(|seen| matches!(&seen.fact, Fact::Owner { owner } if *owner == seen.written_by).then_some(seen.written_by)).collect();
    let (Some(owner), 1) = (owners.first().copied(), owners.len()) else { return standing };
    standing.owner = Some(owner);
    let manages = |who: Id| who == owner || Some(who) == rules.lead;
    for seen in facts {
        match &seen.fact {
            // A cancel counts from any proved writer: it takes away, it gives nothing.
            Fact::Cancelled { by } if *by == seen.written_by => {
                standing.cancelled = true;
                standing.cancelled_at = Some(standing.cancelled_at.map_or(seen.at, |at| at.min(seen.at)));
            }
            // An acknowledgement counts from the owner or the lead; the newest stands.
            Fact::Acked { by } if *by == seen.written_by && manages(*by) => standing.acked = standing.acked.max(Some(seen.at)),
            // A steering close counts from its proved writer: the Gate judged the steering power at the act.
            Fact::Closed { by, result } if *by == seen.written_by => {
                standing.closed_by_steering.insert((*result, *by));
            }
            _ => {}
        }
    }
    // The parties of a consult: named alike by every fact its asker wrote, and the asker is the owner; else none.
    let parties: BTreeSet<(Id, Option<Id>)> = facts.iter().filter_map(|seen| if let Fact::ConsultAssignee { asker, assignee } = &seen.fact { (*asker == seen.written_by).then_some((*asker, *assignee)) } else { None }).collect();
    standing.consult = parties.first().copied().filter(|(asker, _)| parties.len() == 1 && *asker == owner);

    // The assignments: one slot after another, each slot the Assigned facts that stand in place of the slot before
    // (`replaces`). An Assigned counts from the owner or the lead; on a task open to take also from one who names
    // itself (a take). In one slot an owner's Assigned stands over a take. Different people named in one slot are a
    // FORK, of the owner's facts or of takes alike: nobody is picked by a stamp or by the order of arrival, and a
    // later slot (an Assigned that stands in place of a forked one) resolves it. A take whose taker gave back every
    // try it made is spent: the task is open again for another taker.
    // A STEERING REOPEN (row m3-done-task-opens-again): from its proved writer, as a steering close counts (the Gate
    // judged the steering power at the act). What was given or taken before the newest one stands no more.
    standing.reopened_at = facts.iter().filter(|seen| matches!(&seen.fact, Fact::Reopened { by, .. } if *by == seen.written_by)).map(|seen| seen.at).max();
    let reopened_at = standing.reopened_at;
    let since_reopen = |seen: &FactSeen| reopened_at.is_none_or(|at| seen.at > at);
    let mut ever_assigned: BTreeSet<Id> = BTreeSet::new();
    if !rules.is_ask {
        let assigned: Vec<(Id, Id, Option<Id>, bool, bool)> = facts
            .iter()
            .filter_map(|seen| match &seen.fact {
                Fact::Assigned { to, by, replaces, .. } if *by == seen.written_by && (manages(*by) || (rules.open_to_take && to == by)) => Some((seen.id, *to, *replaces, manages(*by), since_reopen(seen))),
                // A dispatch: the Gate admitted its writer to the giving of the place's rows, as the fold cannot read a
                // Grant (a cancel counts from any proved writer for the same reason: its verb is judged at the act).
                Fact::Given { to, by } if *by == seen.written_by => Some((seen.id, *to, None, true, since_reopen(seen))),
                _ => None,
            })
            .collect();
        let spent = |taker: Id| {
            let mut tries = facts.iter().filter_map(|seen| match &seen.fact {
                Fact::Accepted { by, attempt, .. } if *by == seen.written_by && *by == taker && since_reopen(seen) => Some(*attempt),
                _ => None,
            });
            let mut any = false;
            tries.all(|attempt| {
                any = true;
                given_back.contains(&attempt)
            }) && any
        };
        // The walk of the slots: everyone a counted Assigned named (`ever`), and who stands at the last slot. It runs
        // over every Assigned for `ever_assigned`, and again over those since the newest reopen for who stands now.
        let walk = |since_only: bool| {
            let assigned: Vec<(Id, Id, Option<Id>, bool)> = assigned.iter().filter(|(.., since)| *since || !since_only).map(|(id, to, replaces, managed, _)| (*id, *to, *replaces, *managed)).collect();
            let (mut ever, mut stands) = (BTreeSet::new(), (None, None, false, None));
            let mut slot: BTreeSet<Option<Id>> = [None].into_iter().collect();
            // Each slot holds facts no earlier slot held, so the walk ends within the number of facts.
            for _ in 0..=assigned.len() {
                let here: Vec<&(Id, Id, Option<Id>, bool)> = assigned.iter().filter(|(_, _, replaces, _)| slot.contains(replaces)).collect();
                if here.is_empty() {
                    break;
                }
                // Everyone a counted Assigned named was assigned once: a try of theirs counts, whoever stands now.
                ever.extend(here.iter().map(|(_, to, _, _)| *to));
                let managed = here.iter().any(|(_, _, _, managed)| *managed);
                let standing_here: Vec<&&(Id, Id, Option<Id>, bool)> = here.iter().filter(|(_, to, _, by_manager)| if managed { *by_manager } else { !spent(*to) }).collect();
                let people: BTreeSet<Id> = standing_here.iter().map(|(_, to, _, _)| *to).collect();
                let mut named = people.iter().copied();
                let (one, other) = (named.next(), named.next());
                let assignment = standing_here.iter().map(|(id, _, _, _)| *id).max().or_else(|| here.iter().map(|(id, _, _, _)| *id).max());
                stands = (one.zip(other), one.filter(|_| other.is_none()), !managed && one.is_some(), assignment);
                slot = here.iter().map(|(id, _, _, _)| Some(*id)).collect();
            }
            (ever, stands)
        };
        let (ever, mut stands) = walk(false);
        ever_assigned = ever;
        if reopened_at.is_some() {
            stands = walk(true).1;
        }
        (standing.fork, standing.assignee, standing.by_take, standing.assignment) = stands;
    }
    // The tries a reopen ended: every try accepted at or before it.
    if let Some(reopened) = reopened_at {
        standing.ended_by_reopen = facts.iter().filter_map(|seen| match &seen.fact {
            Fact::Accepted { by, attempt, .. } if *by == seen.written_by && seen.at <= reopened => Some(*attempt),
            _ => None,
        }).collect();
    }

    // The tries: an Accepted counts when its writer is the one it names, that one was assigned (or owns the task),
    // and the try it follows is closed. The open try's holder is the one assigned now (or the owner); of several
    // the latest stands, by an order over the facts themselves. On a fork nobody holds the task, and the tries of
    // both count as they are. With no fork, an open try of one who was assigned and stands no more (a taker an
    // owner's Assigned stood over, an assignee a reassign replaced on a machine that had not met the accept) is
    // OVERRULED: the fold closes it in this same reading, with no report of another machine, so it never stands in
    // the way of the assignee's try.
    if standing.fork.is_none() {
        standing.overruled = facts
            .iter()
            .filter_map(|seen| match &seen.fact {
                Fact::Accepted { by, attempt, .. } if *by == seen.written_by && ever_assigned.contains(by) && Some(*by) != standing.assignee && *by != owner && !closed_tries.contains(attempt) && !standing.ended_by_reopen.contains(attempt) => Some(*attempt),
                _ => None,
            })
            .collect();
    }
    let closed = |attempt: &Id| closed_tries.contains(attempt) || standing.overruled.contains(attempt) || standing.ended_by_reopen.contains(attempt);
    let mut tries: Vec<Holder> = facts
        .iter()
        .filter_map(|seen| match &seen.fact {
            Fact::Accepted { by, attempt, number, after, .. } if *by == seen.written_by && (ever_assigned.contains(by) || *by == owner) && after.is_none_or(|after| closed(&after)) => {
                Some(Holder { by: *by, attempt: *attempt, number: *number, at: seen.at })
            }
            _ => None,
        })
        .collect();
    tries.sort_by_key(|holder| (holder.number, holder.at, holder.by, holder.attempt));
    // Facts are a set: the same fact met twice is one try.
    tries.dedup();
    if standing.fork.is_none() {
        standing.holder = tries.iter().rev().find(|holder| !closed_tries.contains(&holder.attempt) && !standing.ended_by_reopen.contains(&holder.attempt) && (Some(holder.by) == standing.assignee || holder.by == owner)).copied();
    }
    standing.tries = tries;
    standing
}
