//! The job `collect`: takes the cost messages of every account, keeps the latest figure of each budget, and only then
//! gives them back as read. Taking one changes what the next pull gives, so none of this runs inside the meter's read.
//! Its rows stand in the job's own place, where the core also tells what became of a pull.
//!
//! One project has one subscription, and may be enrolled with its billing account of before and with the one of now: a figure
//! is kept for the account its message names, whoever pulled it, and only what was kept is given back.

use super::account::account_id;
use super::{Entry, answer};
use crate::forms::{About, ReadoutRow};
use crate::wire::{self, Message};
use crate::{kinds, ports, purposes};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Row, RowKey};
use core_pack_api::{Answer, FarAnswer, PortCall};
use forms_compute::kit::moment;
use std::collections::BTreeMap;

/// A pull with no word on it for so long is given up, and another one leaves.
const GIVEN_UP_MS: u64 = 1_800_000;

/// The pull of one account is one row: the next one takes its place.
fn pull_id(account: &Id) -> Id {
    Id::of(purposes::REQUEST, &[account.as_bytes(), b"pull"])
}

impl Entry<'_> {
    pub(super) fn collect(&self) -> Result<Answer, Refusal> {
        let mut batch = Batch::new();
        let given_up = moment::after(self.cx.at, GIVEN_UP_MS).unwrap_or(self.cx.at);
        for kept in self.every_account() {
            let id = pull_id(&kept.account);
            let before = self.request(&id);
            if before.is_some_and(|(_, row)| row.told.is_none() && self.cx.at < row.not_after) {
                continue;
            }
            let about = (About::Pull(kept.account), given_up);
            let request = kept.with_login(wire::pull(&kept.row.project));
            batch = batch.and(self.send(ports::PULL, request, id, about)?);
        }
        answer(&(), batch)
    }

    /// Keeps what a pull brought, and acknowledges that much of it in the same act: what is given back as read stands here.
    pub(super) fn pulled(&self, puller: &Id, far: Option<&FarAnswer>) -> Result<Batch, Refusal> {
        // An account that is no longer connected, and a pull that does not read, change nothing.
        let pulled = far.and_then(wire::pulled);
        let (Some(kept), Some(pulled)) = (self.account(puller), pulled) else {
            return Ok(Batch::new());
        };
        let mut rows: BTreeMap<Id, (Option<Row>, ReadoutRow)> = BTreeMap::new();
        let mut done = Vec::new();
        for one in pulled {
            let named = one.billing_account.as_ref();
            let named = named.map(|number| account_id(&kept.row.project, number));
            // Of a billing account that is not enrolled nothing is kept, so its message is left where it is.
            if named.is_some_and(|whose| self.account(&whose).is_none()) {
                continue;
            }
            let whose = named.unwrap_or(*puller);
            let (_, costs) = rows.entry(whose).or_insert_with(|| self.readout(&whose));
            keep(costs, &one, named.is_some(), self.cx.at);
            // One that names nobody leaves its doubt here, and comes again for whom it is about.
            done.extend(named.map(|_| one.ack_id));
        }
        if !done.is_empty() {
            let request = wire::acknowledge(&kept.row.project, &done);
            let call = PortCall::new(ports::API, ports::ACKNOWLEDGE);
            let request = kept.with_login(request).encode();
            self.core.call_port(&call, &request, None).journalled()?;
        }
        let mut batch = Batch::new();
        for (whose, (before, costs)) in rows {
            let key = RowKey::by_id(kinds::READOUT, whose);
            batch = batch.and(self.write(key, before.as_ref(), &costs)?);
        }
        Ok(batch)
    }
}

/// Each message is its budget's whole month so far: the one published last counts, in whatever order they come. Of two of
/// one moment the dearer counts, so a zero never hides a cost.
fn keep(costs: &mut ReadoutRow, one: &Message, named: bool, now: Moment) {
    let cost = match &one.cost {
        Some(cost) if named => cost,
        _ => {
            costs.unread = costs.unread.max(Some(one.published.unwrap_or(now)));
            return;
        }
    };
    let Some(cost) = cost else { return };
    let old = costs.costs.get(&cost.budget);
    if old.is_none_or(|old| (old.published, old.cost) < (cost.published, cost.cost)) {
        costs.costs.insert(cost.budget, cost.clone());
    }
}
