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
    pub cancelled: bool,
    /// The newest acknowledgement.
    pub acked: Option<Moment>,
    /// The parties of a consult, when its facts name the same ones; `None` when none or when they differ.
    pub consult: Option<(Id, Option<Id>)>,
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
pub fn fold(_facts: &[FactSeen], _closed_tries: &BTreeSet<Id>, _rules: &FoldRules) -> Standing {
    todo!("pure module A: the fold of the facts")
}

/// The bindings a consult's party held when the consult was made, in ascending order. The party acts as itself
/// while it still holds one of them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BindingGeneration {
    bindings: Vec<[u8; 32]>,
}

impl BindingGeneration {
    /// The generation that names every one of `bindings`; `None` when there are none.
    pub fn from_bindings(_bindings: impl IntoIterator<Item = [u8; 32]>) -> Option<BindingGeneration> {
        todo!("pure module A: the binding generation")
    }
    pub fn bindings(&self) -> &[[u8; 32]] {
        &self.bindings
    }
    pub fn names(&self, _binding: &[u8; 32]) -> bool {
        todo!("pure module A: the binding generation")
    }
    /// Two facts for one party meet on the bindings both name; one that names none and one that names some meet on
    /// none.
    pub fn meet(_held: Option<BindingGeneration>, _seen: Option<BindingGeneration>) -> Option<BindingGeneration> {
        todo!("pure module A: the binding generation")
    }
}
