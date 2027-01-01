//! Whether the account may be used at all: its billing as Google states it now, and the last cost messages.

use super::account::Kept;
use super::{Entry, unreadable};
use crate::forms::ReadoutRow;
use crate::wire::{self, Budget};
use crate::{guard, kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Row, RowKey};
use forms_compute::CashRisk;
use forms_compute::names::words as said;

/// What holds of the account.
pub(super) struct Standing {
    /// Why nothing new starts, the first reason first; empty when something may.
    pub flags: Vec<Name>,
    pub cash: CashRisk,
    pub costs: ReadoutRow,
}

impl Entry<'_> {
    /// Asks Google for the project's billing, and reads the last figures the job kept.
    pub(super) fn standing(&self, bound: &Kept) -> Result<Standing, Refusal> {
        let far = self.get(bound.with_login(wire::billing_info(&bound.row.project)))?;
        let (on_account, on) =
            wire::billing_seen(&far).ok_or_else(|| unreadable("the project's billing"))?;
        let (_, costs) = self.readout(&bound.account);
        let last = costs.costs.get(&Budget::Stop);
        let uncovered = last.is_some_and(|last| last.cost > 0);
        let in_doubt = costs.in_doubt.contains(&Budget::Stop);
        let changed = on && on_account != bound.row.billing_account;
        // The gravest first, each with what follows from it.
        let flags = [
            (!on, said::BILLING_OFF, said::END_ALL),
            (changed, words::BILLING_ACCOUNT_CHANGED, said::STOP_NEW),
            (uncovered, said::UNCOVERED_COST, said::STOP_NEW),
            (in_doubt, said::PARTIAL_READING, said::STOP_NEW),
        ];
        let flags = flags.into_iter().filter(|(holds, ..)| *holds);
        let flags: Vec<Name> = flags.flat_map(|(_, why, then)| [why, then]).collect();
        let trial = bound.row.sku_policy == guard::policy::FREE_TRIAL;
        let cash = match flags.is_empty() {
            // Google charges a trial nothing until its owner upgrades it.
            true if trial => CashRisk::Impossible,
            _ if uncovered => CashRisk::Possible,
            // What an upgraded account is charged once its credit ends, no answer of Google's says.
            _ => CashRisk::Unknown,
        };
        Ok(Standing { flags, cash, costs })
    }

    /// The last figures of the account, and the row they stand in.
    pub(super) fn readout(&self, account: &Id) -> (Option<Row>, ReadoutRow) {
        let row = self.view.get(&RowKey::by_id(kinds::READOUT, *account));
        let costs = row.as_ref().and_then(|row| row.read_in_form().ok());
        (row, costs.unwrap_or_default())
    }
}
