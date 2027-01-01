//! What is asked of AWS more than once: what the account cost this month, and its instances, each proved to be of the
//! account that was enrolled.

use super::account::Kept;
use super::{Entry, evidence, unreadable};
use crate::wire::{self, Budgets, Instance};
use crate::words;
use core_pack_api::RequestFrame;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use forms_compute::names::words as said;

pub(super) struct Standing {
    /// Why nothing new starts, and what follows from it; empty when something may.
    pub flags: Vec<Name>,
    pub budgets: Budgets,
}

pub(super) struct Instances {
    pub items: Vec<Instance>,
    pub next: Option<String>,
    /// The digest of the answer.
    pub proof: Id,
}

impl Entry<'_> {
    /// The two budgets as they stand now. A cost that no credit covers stops what is new, and so does a budget that does not
    /// say.
    pub(super) fn standing(&self, bound: &Kept) -> Result<Standing, Refusal> {
        let far = self.get(bound.with_login(wire::budgets(&bound.row.owner_id)))?;
        let budgets = wire::budgets_seen(&far).ok_or_else(|| unreadable("the budgets"))?;
        if !wire::is_stand_in(&far) {
            let why = "AWS itself needs signed requests: only a stand-in may answer (need G5)";
            return Err(Refusal::new(words::NOT_SIGNED, why));
        }
        let why = match (budgets.net, budgets.gross) {
            (Some(net), _) if net.actual > 0 => Some(said::UNCOVERED_COST),
            (Some(_), Some(_)) => None,
            _ => Some(said::PARTIAL_READING),
        };
        let flags = why.map(|why| vec![why, said::STOP_NEW]);
        Ok(Standing {
            flags: flags.unwrap_or_default(),
            budgets,
        })
    }

    /// One listing of instances. An answer in which one instance is of another account is the answer of another account.
    pub(super) fn instances(&self, bound: &Kept, ask: RequestFrame) -> Result<Instances, Refusal> {
        let far = self.get(bound.with_login(ask))?;
        let listed = wire::instances_seen(&far);
        let listed = listed.ok_or_else(|| unreadable("the instances"))?;
        let mut others = listed.items.iter().map(|one| &one.owner_id);
        if others.any(|owner_id| owner_id != &bound.row.owner_id) {
            let why = "AWS answers for another account than the one that is enrolled";
            return Err(Refusal::new(words::WRONG_ACCOUNT, why));
        }
        Ok(Instances {
            items: listed.items,
            next: listed.next,
            proof: evidence(&far.body),
        })
    }
}
