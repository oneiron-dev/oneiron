//! What holds of the account now: its wallet, and every instance in it. Both are asked for each time, before an offer and
//! again before a create.

use super::account::Kept;
use super::{Entry, evidence, unreadable};
use crate::guard;
use crate::price::Size;
use crate::wire::{self, Billing, Listing};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use forms_compute::{CashRisk, Switch};

pub(super) struct Standing {
    /// Why nothing new starts, the first reason first; empty when something may.
    pub flags: Vec<Name>,
    pub cash: CashRisk,
    pub billing: Billing,
    pub listed: Listing,
    /// The digest of Agent37's two answers.
    pub proof: Id,
}

impl Standing {
    pub fn fits(&self, size: &Size) -> Result<(), (Name, u64, u64)> {
        guard::fits(&self.billing, &self.listed, size.memory_gb)
    }

    pub fn covers(&self, maximum: u64) -> Result<(), (Name, u64, u64)> {
        guard::covers(&self.billing, maximum)
    }
}

impl Entry<'_> {
    pub(super) fn standing(&self, bound: &Kept) -> Result<Standing, Refusal> {
        let wallet = self.get(bound.with_login(wire::billing()))?;
        let billing = wire::billing_seen(&wallet).ok_or_else(|| unreadable("the wallet"))?;
        let all = self.get(bound.with_login(wire::instances()))?;
        let listed = wire::instances_seen(&all).ok_or_else(|| unreadable("the instances"))?;
        let cash = match (billing.auto_top_up, billing.past_due) {
            // What was paid before is all that can be spent.
            (Switch::Off, Some(false)) => CashRisk::Impossible,
            (Switch::On, _) | (_, Some(true)) => CashRisk::Possible,
            _ => CashRisk::Unknown,
        };
        Ok(Standing {
            flags: guard::wallet(&billing),
            cash,
            billing,
            listed,
            proof: evidence(&[wallet.body, all.body].concat()),
        })
    }
}
