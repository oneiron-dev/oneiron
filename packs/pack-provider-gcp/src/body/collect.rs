//! The job `collect`: takes the cost messages of every account, keeps the latest figure of each budget, and only then
//! gives them back as read. Taking one changes what the next pull gives, so none of this runs inside the meter's read.
//! Its rows stand in the job's own place, where the core also tells what became of a pull.

use super::account::Kept;
use super::{Entry, answer};
use crate::forms::{About, ReadoutRow};
use crate::wire::{self, Budget, Cost, Pulled};
use crate::{kinds, ports, purposes};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, RowKey};
use core_pack_api::{Answer, FarAnswer, PortCall};
use forms_compute::kit::moment;

/// A pull with no word on it for so long is given up, and another one leaves.
const GIVEN_UP_MS: u64 = 1_800_000;

/// The pull of one budget is one row: the next one takes its place.
fn pull_id(account: &Id, budget: Budget) -> Id {
    let parts = [account.as_bytes().as_slice(), budget.name().as_bytes()];
    Id::of(purposes::REQUEST, &parts)
}

impl Entry<'_> {
    pub(super) fn collect(&self) -> Result<Answer, Refusal> {
        let mut batch = Batch::new();
        for kept in self.every_account() {
            for budget in Budget::ALL {
                let id = pull_id(&kept.account, budget);
                let waits = self.request(&id).is_some_and(|(_, row)| {
                    let until = moment::after(row.asked_at, GIVEN_UP_MS);
                    row.told.is_none() && until.is_some_and(|until| self.cx.at < until)
                });
                if waits {
                    continue;
                }
                let about = About::Pull(kept.account, budget);
                let request = kept.with_login(wire::pull(&kept.row.project, budget));
                batch = batch.and(self.send(ports::PULL, request, id, about)?);
            }
        }
        answer(&(), batch)
    }

    /// Keeps what a pull brought, and acknowledges it in the same act: what is given back as read stands here.
    pub(super) fn pulled(
        &self,
        account: &Id,
        budget: Budget,
        far: Option<&FarAnswer>,
    ) -> Result<Batch, Refusal> {
        // An account that is no longer connected, and a pull that brought nothing that reads, change nothing.
        let pulled = far.and_then(wire::pulled);
        let pulled = pulled.filter(|pulled| !pulled.ack_ids.is_empty());
        let (Some(kept), Some(pulled)) = (self.account(account), pulled) else {
            return Ok(Batch::new());
        };
        let (before, mut costs) = self.readout(account);
        keep(&mut costs, &kept, budget, &pulled);
        let request = wire::acknowledge(&kept.row.project, budget, &pulled.ack_ids);
        let call = PortCall::new(ports::API, ports::ACKNOWLEDGE);
        let request = kept.with_login(request).encode();
        self.core.call_port(&call, &request, None).journalled()?;
        let key = RowKey::by_id(kinds::READOUT, *account);
        self.write(key, before.as_ref(), &costs)
    }
}

/// Each message is its budget's whole month so far: the one published last counts, in whatever order they come.
fn keep(costs: &mut ReadoutRow, kept: &Kept, pulled_from: Budget, pulled: &Pulled) {
    let number = kept.row.billing_account.rsplit('/').next();
    let ours = |cost: &&Cost| {
        let about = cost.billing_account.as_deref();
        about.is_none_or(|one| Some(one) == number)
    };
    for cost in pulled.costs.iter().filter(ours) {
        let old = costs.costs.get(&cost.budget);
        if old.is_none_or(|old| old.published < cost.published) {
            costs.costs.insert(cost.budget, cost.clone());
            costs.in_doubt.remove(&cost.budget);
        }
    }
    if pulled.unread {
        costs.in_doubt.insert(pulled_from);
    }
}
