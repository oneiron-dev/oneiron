//! `compute.rent.meter`: what stands in the account's region, a page at a time: its instances, then the volumes no instance
//! holds. Each page asks for the two budgets again. Amazon certifies no moment up to which a figure is final, so none is
//! claimed.

use super::{Entry, evidence, say, unreadable};
use crate::{purposes, wire};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Moment;
use forms_compute::rent::{FundReading, MeterAsk, MeterPage};
use forms_compute::{BillUnit, BillUnitClass, CashRisk, Switch, V1, encode};

/// Where a reading stands: its number, which listing, and the token of EC2's next page.
fn read_cursor(cursor: &str) -> Option<(u64, &str, &str)> {
    let mut parts = cursor.splitn(3, '.');
    let (sequence, what, token) = (parts.next()?, parts.next()?, parts.next()?);
    let known = matches!(what, "instances" | "volumes");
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
        let (standing, region) = (self.standing(&bound)?, &bound.row.region);
        let (mut boxes, mut volumes) = (Vec::new(), Vec::new());
        let (next, proof) = if what == "instances" {
            let listed = self.instances(&bound, wire::instances(region, token))?;
            // One that ended is shown for a while, and costs nothing any more.
            let stand = listed.items.into_iter().filter(|one| !one.ended);
            boxes = stand.map(|one| one.seen).collect();
            (listed.next, listed.proof)
        } else {
            let far = self.get(bound.with_login(wire::lone_volumes(region, token)))?;
            let listed = wire::volumes_seen(&far).ok_or_else(|| unreadable("the volumes"))?;
            volumes = listed.items;
            (listed.next, evidence(&far.body))
        };
        // After the last instances come the first volumes.
        let next = match next {
            Some(token) => Some(format!("{sequence}.{what}.{token}")),
            None => (what == "instances").then(|| format!("{sequence}.volumes.")),
        };
        // The credit as its budget shows it: the limit the Owner gave it, less what was used before any credit.
        let fund = |gross: wire::Spent| FundReading {
            tranche: "oneiron-gross".into(),
            unit: BillUnit {
                class: BillUnitClass::Credit,
                name: wire::UNIT,
            },
            granted: Some(gross.limit),
            remaining: Some(gross.limit.saturating_sub(gross.actual)),
            drain_order: 1,
            ends_at: None,
        };
        let uncovered = standing.budgets.net.is_some_and(|net| net.actual > 0);
        say(&MeterPage {
            v: V1,
            sequence,
            as_of: self.cx.at,
            through: Moment(0),
            funds: standing.budgets.gross.into_iter().map(fund).collect(),
            postings: Vec::new(),
            quota: Vec::new(),
            boxes,
            volumes,
            flags: standing.flags,
            cash: match uncovered {
                true => CashRisk::Possible,
                false => CashRisk::Unknown,
            },
            // Amazon has no such switch: an account pays as it goes, which `cash` says.
            auto_top_up: Switch::Off,
            tariff: Id::of(purposes::TARIFF, &[&encode(&self.listed())]),
            whole: true,
            next,
            evidence: proof,
        })
    }
}
