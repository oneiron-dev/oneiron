//! `compute.rent.meter`: what stands in the project, a page at a time: its machines, then its disks. Each page asks for
//! the project's billing again. Google answers no balance, and no moment up to which its charges are all told: neither is
//! claimed here.

use super::{Entry, evidence, say, unreadable};
use crate::purposes;
use crate::wire::{self, Budget};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Moment;
use forms_compute::rent::{FundReading, MeterAsk, MeterPage};
use forms_compute::{BillUnit, BillUnitClass, Switch, V1, encode};

/// Where a reading stands: its number, what it was begun on, which listing, and the token of Google's next page.
fn read_cursor(cursor: &str) -> Option<(u64, &str, &str, &str)> {
    let [sequence, of, what, token] = cursor.splitn(4, '.').collect::<Vec<_>>().try_into().ok()?;
    let known = matches!(what, "instances" | "disks");
    known.then_some((sequence.parse().ok()?, of, what, token))
}

impl Entry<'_> {
    pub(super) fn meter(&self, ask: MeterAsk) -> Result<Answer, Refusal> {
        let (bound, _) = self.bound(&ask.ctx)?;
        let first = self.cx.at.0.max(ask.after_sequence.saturating_add(1));
        let standing = self.standing(&bound)?;
        // The pages of one reading are of one account, one period and one word on its billing.
        let of = encode(&(
            ask.period,
            ask.period_start,
            &standing.flags,
            &standing.costs,
        ));
        let of = evidence(&[bound.account.as_bytes(), of.as_slice()].concat()).to_hex();
        let (sequence, began, what, token) = match ask.cursor.as_str() {
            "" => (first, &*of, "instances", ""),
            cursor => read_cursor(cursor).ok_or_else(|| unreadable("the cursor"))?,
        };
        let same = began == of;
        let (mut boxes, mut volumes) = (Vec::new(), Vec::new());
        let read = if !same {
            // What holds now is told, and this reading never becomes whole: the next one begins anew.
            Ok(((), false, None, standing.proof))
        } else if what == "disks" {
            let listed = self.listing(&bound, (what, wire::disk), "", token);
            listed.map(|(listed, proof)| (volumes = listed.items, listed.whole, listed.next, proof))
        } else {
            let listed = self.listing(&bound, (what, wire::machine), "", token);
            listed.map(|(listed, proof)| {
                let all = listed.items.into_iter().map(|one| one.seen);
                (boxes = all.collect(), listed.whole, listed.next, proof)
            })
        };
        let (_, whole, next, proof) = match read {
            // What ends everything, or stops what is new, is told though the listing cannot be had.
            Err(_) if !standing.flags.is_empty() => ((), false, None, standing.proof),
            read => read?,
        };
        // After the last machines come the first disks.
        let next = match next {
            Some(token) => Some(format!("{sequence}.{of}.{what}.{token}")),
            None => (same && what != "disks").then(|| format!("{sequence}.{of}.disks.")),
        };
        // A budget's amount is a bound the Owner wrote: what credit was granted and what is left of it, nobody says here.
        let costs = standing.costs.costs.get(&Budget::Readout);
        let fund = costs.map(|figure| FundReading {
            tranche: Budget::Readout.name().into(),
            unit: BillUnit {
                class: BillUnitClass::Credit,
                name: figure.unit.clone(),
            },
            granted: None,
            remaining: None,
            drain_order: 1,
            ends_at: None,
        });
        let page = MeterPage {
            v: V1,
            sequence,
            as_of: self.cx.at,
            through: Moment(0),
            funds: fund.into_iter().collect(),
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
        };
        say(&page)
    }
}
