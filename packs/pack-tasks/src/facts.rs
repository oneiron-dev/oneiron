//! The fold of a task's facts: who owns it, who it is assigned to, who holds it, whether it is cancelled. Facts
//! meet as a set: the fold gives the same standing for the same facts in any order. Pure: values in, values out.
// PORTED FROM crates/oneiron/src/task_authority/mod.rs and crates/oneiron/src/task_authority/binding_generation.rs @ fc850abbb26

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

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
    /// The id of the Assigned fact in force.
    pub assignment: Option<Id>,
    /// Two Assigned facts that name different people for the same assignment: nobody is picked, the task is closed.
    pub fork: Option<(Id, Id)>,
    /// The holder of the open try: the Accepted fact that counts and whose try is not closed.
    pub holder: Option<Holder>,
    /// Every try whose Accepted fact counts, open or closed, in the order of their numbers.
    pub tries: Vec<Holder>,
    pub cancelled: bool,
    /// The moment of the earliest Cancelled fact: a result that landed before it stands.
    pub cancelled_at: Option<Moment>,
    /// The newest acknowledgement.
    pub acked: Option<Moment>,
    /// The parties of a consult, when its facts name the same ones; `None` when none or when they differ.
    pub consult: Option<(Id, Option<Id>)>,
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

/// Folds the facts of ONE task. `closed_tries`: the tries a result or a give-back closed. A fact that proves
/// nothing (an assign by neither owner nor lead that is no take, an accept by neither assignee nor owner, an accept
/// whose earlier try is open) is skipped, never an error.
pub fn fold(facts: &[FactSeen], closed_tries: &BTreeSet<Id>, rules: &FoldRules) -> Standing {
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
            _ => {}
        }
    }
    // The parties of a consult: named alike by every fact its asker wrote, and the asker is the owner; else none.
    let parties: BTreeSet<(Id, Option<Id>)> = facts.iter().filter_map(|seen| if let Fact::ConsultAssignee { asker, assignee } = &seen.fact { (*asker == seen.written_by).then_some((*asker, *assignee)) } else { None }).collect();
    standing.consult = parties.first().copied().filter(|(asker, _)| parties.len() == 1 && *asker == owner);

    // The assignments: one slot after another, each slot the Assigned facts that stand in place of the slot before
    // (`replaces`). An Assigned counts from the owner or the lead; on a task open to take also from one who names
    // itself. In one slot an owner's Assigned stands over a take; different people in one slot: a fork.
    let mut ever_assigned: BTreeSet<Id> = BTreeSet::new();
    if !rules.is_ask {
        let assigned: Vec<(Id, Id, Option<Id>, bool)> = facts
            .iter()
            .filter_map(|seen| match &seen.fact {
                Fact::Assigned { to, by, replaces, .. } if *by == seen.written_by && (manages(*by) || (rules.open_to_take && to == by)) => Some((seen.id, *to, *replaces, manages(*by))),
                _ => None,
            })
            .collect();
        let mut slot: BTreeSet<Option<Id>> = [None].into_iter().collect();
        // Each slot holds facts no earlier slot held, so the walk ends within the number of facts.
        for _ in 0..=assigned.len() {
            let here: Vec<&(Id, Id, Option<Id>, bool)> = assigned.iter().filter(|(_, _, replaces, _)| slot.contains(replaces)).collect();
            let managed = here.iter().any(|(_, _, _, managed)| *managed);
            let standing_here: Vec<&&(Id, Id, Option<Id>, bool)> = here.iter().filter(|(_, _, _, by_manager)| *by_manager == managed).collect();
            let people: BTreeSet<Id> = standing_here.iter().map(|(_, to, _, _)| *to).collect();
            let mut named = people.iter().copied();
            match (named.next(), named.next()) {
                (None, _) => break,
                (Some(one), Some(other)) => {
                    standing.fork = Some((one, other));
                    standing.assignee = None;
                    standing.assignment = None;
                    break;
                }
                (Some(one), None) => {
                    standing.assignee = Some(one);
                    standing.assignment = standing_here.iter().map(|(id, _, _, _)| *id).max();
                    ever_assigned.insert(one);
                    slot = here.iter().map(|(id, _, _, _)| Some(*id)).collect();
                }
            }
        }
    }

    // The tries: an Accepted counts when its writer is the one it names, that one was assigned (or owns the task),
    // and the try it follows is closed. The open try's holder is the one assigned now (or the owner); of several
    // the latest stands, by an order over the facts themselves.
    let mut tries: Vec<Holder> = facts
        .iter()
        .filter_map(|seen| match &seen.fact {
            Fact::Accepted { by, attempt, number, after, .. } if *by == seen.written_by && (ever_assigned.contains(by) || *by == owner) && after.is_none_or(|after| closed_tries.contains(&after)) => {
                Some(Holder { by: *by, attempt: *attempt, number: *number, at: seen.at })
            }
            _ => None,
        })
        .collect();
    tries.sort_by_key(|holder| (holder.number, holder.at, holder.by, holder.attempt));
    // Facts are a set: the same fact met twice is one try.
    tries.dedup();
    if standing.fork.is_none() {
        standing.holder = tries.iter().rev().find(|holder| !closed_tries.contains(&holder.attempt) && (Some(holder.by) == standing.assignee || holder.by == owner)).copied();
    }
    standing.tries = tries;
    standing
}

/// The bindings a consult's party held when the consult was made, in ascending order. The party acts as itself
/// while it still holds one of them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BindingGeneration {
    bindings: Vec<[u8; 32]>,
}

impl BindingGeneration {
    /// The generation that names every one of `bindings`; `None` when there are none.
    pub fn from_bindings(bindings: impl IntoIterator<Item = [u8; 32]>) -> Option<BindingGeneration> {
        let sorted: BTreeSet<[u8; 32]> = bindings.into_iter().collect();
        (!sorted.is_empty()).then(|| BindingGeneration { bindings: sorted.into_iter().collect() })
    }
    pub fn bindings(&self) -> &[[u8; 32]] {
        &self.bindings
    }
    pub fn names(&self, binding: &[u8; 32]) -> bool {
        self.bindings.binary_search(binding).is_ok()
    }
    /// Two facts for one party meet on the bindings both name; one that names none and one that names some meet on
    /// none.
    pub fn meet(held: Option<BindingGeneration>, seen: Option<BindingGeneration>) -> Option<BindingGeneration> {
        match (held, seen) {
            (None, None) => None,
            (Some(held), Some(seen)) => Some(BindingGeneration { bindings: held.bindings.into_iter().filter(|binding| seen.names(binding)).collect() }),
            // One fact recorded no binding and the other some: the stricter holds, which no binding satisfies.
            _ => Some(BindingGeneration { bindings: Vec::new() }),
        }
    }
}
