//! Whether the account may be used at all: its billing as Google states it now, and the last cost messages.

use super::account::Kept;
use super::{Entry, evidence, unreadable};
use crate::forms::ReadoutRow;
use crate::wire::{self, Budget};
use crate::{kinds, words};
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
    /// The digest of Google's word on the billing.
    pub proof: Id,
}

impl Entry<'_> {
    /// The billing account the project is on now, whether billing is on, and the digest of that answer.
    pub(super) fn billing(&self, bound: &Kept) -> Result<(String, bool, Id), Refusal> {
        let project = &bound.row.project;
        let far = self.get(bound.with_login(wire::billing_info(project)))?;
        let (account, on) =
            wire::billing_seen(&far, project).ok_or_else(|| unreadable("the project's billing"))?;
        Ok((account, on, evidence(&far.body)))
    }

    /// Asks Google for the project's billing, and reads the last figures the job kept.
    pub(super) fn standing(&self, bound: &Kept) -> Result<Standing, Refusal> {
        let (on_account, on, proof) = self.billing(bound)?;
        let (_, costs) = self.readout(&bound.account);
        let last = costs.costs.get(&Budget::Stop);
        let uncovered = last.is_some_and(|last| last.cost > 0);
        // Whatever did not read is settled by a figure published after it, and by no other.
        let in_doubt = costs.unread.is_some() && costs.unread >= last.map(|last| last.published);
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
        // A trial may have been upgraded under the same id, and no answer of Google's says what follows a credit.
        let cash = [CashRisk::Unknown, CashRisk::Possible][usize::from(uncovered)];
        let standing = Standing {
            flags,
            cash,
            costs,
            proof,
        };
        Ok(standing)
    }

    /// The last figures of the account, and the row they stand in.
    pub(super) fn readout(&self, account: &Id) -> (Option<Row>, ReadoutRow) {
        let row = self.view.get(&RowKey::by_id(kinds::READOUT, *account));
        let costs = row.as_ref().and_then(|row| row.read_in_form().ok());
        (row, costs.unwrap_or_default())
    }
}
