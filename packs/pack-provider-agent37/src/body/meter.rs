//! `compute.rent.meter`: the wallet, the memory that is awake, and every instance of the account, in one page. Agent37 posts
//! no charge of one instance and certifies no moment up to which its balance is final, so none is claimed.

use super::{Entry, evidence, say, unreadable};
use crate::{price, wire, words};
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::scope::Moment;
use forms_compute::names::{unit, words as said};
use forms_compute::rent::{FundReading, MeterAsk, MeterPage, QuotaReading};
use forms_compute::{BillUnit, BillUnitClass, V1};

impl Entry<'_> {
    pub(super) fn meter(&self, ask: MeterAsk) -> Result<Answer, Refusal> {
        let (bound, _) = self.bound(&ask.ctx)?;
        if !ask.cursor.is_empty() {
            return Err(unreadable("the cursor"));
        }
        let standing = self.standing(&bound)?;
        // Its fields are not known (VERIFY): it is kept by its digest beside the balance, and nothing is read out of it.
        let usage = self.get(bound.with_login(wire::usage()))?;
        let (billing, listed) = (standing.billing, standing.listed);
        let memory = billing.memory_limit_gb.zip(listed.awake_gb());
        let memory = memory.map(|(limit, used)| QuotaReading {
            name: words::AWAKE_MEMORY_GB,
            used,
            limit,
        });
        let mut flags = standing.flags;
        if !flags.is_empty() {
            flags.push(said::STOP_NEW);
        }
        say(&MeterPage {
            v: V1,
            sequence: self.cx.at.0.max(ask.after_sequence.saturating_add(1)),
            as_of: self.cx.at,
            through: Moment(0),
            funds: vec![FundReading {
                tranche: "balance".into(),
                unit: BillUnit {
                    class: BillUnitClass::Credit,
                    name: unit::USD_MICRO,
                },
                granted: None,
                remaining: billing.balance,
                drain_order: 1,
                ends_at: None,
            }],
            postings: Vec::new(),
            quota: memory.into_iter().collect(),
            whole: listed.whole,
            boxes: listed.items.into_iter().map(|one| one.seen).collect(),
            volumes: Vec::new(),
            flags,
            cash: standing.cash,
            auto_top_up: billing.auto_top_up,
            tariff: price::tariff(),
            next: None,
            evidence: evidence(&[standing.proof.as_bytes().as_slice(), &usage.body].concat()),
        })
    }
}
