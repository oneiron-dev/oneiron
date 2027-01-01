//! `compute.rent.meter`: what stands in the project, a page at a time: its machines, then its disks. Each page asks for
//! the project's billing again. What the month cost is the last figure the job `collect` kept: Google answers no balance.

use super::{Entry, say, unreadable};
use crate::purposes;
use crate::wire::{self, Budget, Cost};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Moment;
use forms_compute::rent::{FundReading, MeterAsk, MeterPage};
use forms_compute::{BillUnit, BillUnitClass, Switch, V1, encode};

/// Where a reading stands: its number, which listing, and the token of Google's next page.
fn read_cursor(cursor: &str) -> Option<(u64, &str, &str)> {
    let mut parts = cursor.splitn(3, '.');
    let (sequence, what, token) = (parts.next()?, parts.next()?, parts.next()?);
    let known = matches!(what, "instances" | "disks");
    known.then_some((sequence.parse().ok()?, what, token))
}

impl Entry<'_> {
    pub(super) fn meter(&self, ask: MeterAsk) -> Result<Answer, Refusal> {
        let (bound, _) = self.bound(&ask.ctx)?;
        let first = self.cx.at.0.max(ask.after_sequence.saturating_add(1));
        let (sequence, what, token) = match ask.cursor.as_str() {
            "" => (first, "instances", ""),
            cursor => read_cursor(cursor).ok_or_else(|| unreadable("the cursor"))?,
        };
        let standing = self.standing(&bound)?;
        let (mut boxes, mut volumes) = (Vec::new(), Vec::new());
        let (whole, next, proof) = if what == "disks" {
            let (listed, proof) = self.listing(&bound, (what, wire::disk), "", token)?;
            volumes = listed.items;
            (listed.whole, listed.next, proof)
        } else {
            let (listed, proof) = self.listing(&bound, (what, wire::machine), "", token)?;
            boxes = listed.items.into_iter().map(|one| one.seen).collect();
            (listed.whole, listed.next, proof)
        };
        // After the last machines come the first disks.
        let next = match next {
            Some(token) => Some(format!("{sequence}.{what}.{token}")),
            None => (what != "disks").then(|| format!("{sequence}.disks.")),
        };
        let costs = &standing.costs.costs;
        let (all, net) = (costs.get(&Budget::Readout), costs.get(&Budget::Stop));
        // Of a budget that never spoke nobody knows anything.
        let both = all.zip(net);
        let through = both.map(|(all, net)| all.published.min(net.published));
        say(&MeterPage {
            v: V1,
            sequence,
            as_of: self.cx.at,
            through: through.unwrap_or(Moment(0)),
            funds: all.into_iter().map(fund).collect(),
            postings: Vec::new(),
            quota: Vec::new(),
            boxes,
            volumes,
            flags: standing.flags,
            cash: standing.cash,
            // Google has no such switch: an account pays as it goes or not at all, which `cash` says.
            auto_top_up: Switch::Off,
            tariff: Id::of(purposes::TARIFF, &[&encode(&self.listed())]),
            whole,
            next,
            evidence: proof,
        })
    }
}

/// The credit as its budget shows it: the amount the Owner gave it, less what was used before any credit.
fn fund(figure: &Cost) -> FundReading {
    FundReading {
        tranche: Budget::Readout.name().into(),
        unit: BillUnit {
            class: BillUnitClass::Credit,
            name: figure.unit.clone(),
        },
        granted: Some(figure.amount),
        remaining: Some(figure.amount.saturating_sub(figure.cost)),
        drain_order: 1,
        ends_at: None,
    }
}
