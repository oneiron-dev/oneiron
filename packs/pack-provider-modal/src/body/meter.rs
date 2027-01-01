//! `compute.rent.meter`: what the workspace used, what stands in it and what its credits have left, in one page.

use super::*;

/// How far the clock of the control app may run before this one.
const SKEW_MS: u64 = 5_000;

impl Entry<'_> {
    pub(super) fn meter(&self, ask: MeterAsk) -> Result<Answer, Refusal> {
        let (bound, now) = (self.bound(&ask.ctx)?, self.cx.at);
        // Everything stands on the one page: another cursor is none of ours.
        if !ask.cursor.is_empty() {
            return Err(unreadable("the cursor"));
        }
        let ours = self.is_ours(&bound)?;
        let (meter, evidence) = self.reading(&bound, ask.period_start)?;
        let in_time = meter.as_of.0 <= now.0.saturating_add(SKEW_MS);
        let whole = ours && in_time && meter.whole;
        let mut flags = guard::billed_flags(meter.billed);
        if !ours {
            flags.push(words::WRONG_CONTROL_APP);
        }
        if over_cap(&meter, &bound.terms) {
            flags.push(said::VOLUME_OVER_CAP);
        }
        if !whole {
            flags.push(said::PARTIAL_READING);
        }
        let mut postings = meter.spent.clone();
        postings.push(beside(&meter));
        for posting in &mut postings {
            posting.settled &= whole;
        }
        let as_of = meter.as_of.min(now);
        say(&MeterPage {
            v: V1,
            sequence: as_of.0,
            as_of,
            // Modal says of no moment that nothing before it will change.
            through: meter.through.unwrap_or(ask.period_start).min(as_of),
            funds: funds(&meter, &bound.terms),
            postings,
            quota: Vec::new(),
            boxes: meter.boxes,
            volumes: meter.volumes,
            flags,
            cash: match meter.billed {
                0 => CashRisk::Unknown,
                _ => CashRisk::Possible,
            },
            auto_top_up: Switch::Unknown,
            tariff: price::tariff_id(&meter.tariff),
            whole,
            next: None,
            evidence,
        })
    }
}

/// Whether the volumes that stand are at the cap already.
fn over_cap(meter: &Meter, terms: &Terms) -> bool {
    let peaks: Vec<u64> = meter.volumes.iter().map(|one| one.bytes).collect();
    !guard::volumes_fit(&peaks, 0, 0, 0, terms.volume_cap_bytes)
}

/// The credits in the order Modal draws them down. Modal says what was used and not what is left: of the month's own
/// credit that is its grant less everything metered, of one given once nobody here knows what other months drew.
fn funds(meter: &Meter, terms: &Terms) -> Vec<FundReading> {
    let used = meter.metered.max(meter.credits_applied);
    let fund = |tranche: &str, granted, remaining, drain_order, ends_at| FundReading {
        tranche: format!("{}/{tranche}", meter.workspace),
        unit: wire::usd_micro(),
        granted,
        remaining,
        drain_order,
        ends_at,
    };
    let left = terms.monthly_credit.map(|all| all.saturating_sub(used));
    let ends_at = Some(meter.cycle_end);
    let month = fund("monthly", terms.monthly_credit, left, 1, ends_at);
    let promo = terms.promo_credit;
    let promo = promo.map(|(all, ends_at)| fund("promo", Some(all), None, 2, Some(ends_at)));
    std::iter::once(month).chain(promo).collect()
}

/// What the cycle cost beside the leases: the control app's own time, and whatever else runs in the workspace. It
/// grows until the cycle ends.
fn beside(meter: &Meter) -> PostingObs {
    let leases = money::sum(meter.spent.iter().map(|one| one.amount)).unwrap_or(u64::MAX);
    PostingObs {
        id: format!("beside/{}", meter.cycle_start.0),
        lease_tag: String::new(),
        unit: wire::usd_micro(),
        amount: meter.metered.saturating_sub(leases),
        at: meter.report_end,
        settled: false,
    }
}
