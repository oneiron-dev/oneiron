//! Which of many is taken (CS-6): the order is one, it is the written one, and cash is not in it.

use super::made_up::*;
use crate::forms::kit::idem;
use crate::forms::rent::ComputeOffer;
use crate::forms::seen::{FundingView, RankKey, Take, WhyKind};
use crate::forms::*;
use crate::names::{provider, unit, words};
use crate::plan::{Bid, decide};
use crate::rank::{self, Asked, Facts};
use crate::spec::blocked;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use proofs_host::models::id;
use proptest::prelude::*;
use std::collections::BTreeSet;

const WINDOW: u64 = 50;

#[derive(Clone, Debug)]
struct Cand {
    tier: u8,
    fits: bool,
    expires_in: u64,
    pref: u16,
    bound: Option<u64>,
    interruptible: bool,
    jpy: bool,
    maximum: u64,
    account: u8,
    seed: u8,
}

fn cand() -> impl Strategy<Value = Cand> {
    let first = (
        0u8..6,
        prop::bool::weighted(0.75),
        prop_oneof![Just(WINDOW - 1), Just(WINDOW), Just(WINDOW + 1), 1u64..200],
    );
    let bound = prop_oneof![
        Just(None),
        Just(Some(0)),
        (4_999u64..=5_001).prop_map(Some),
        (9_999u64..=10_001).prop_map(Some)
    ];
    let rest = (
        0u16..2,
        bound,
        any::<bool>(),
        any::<bool>(),
        1u64..4,
        0u8..2,
        0u8..3,
    );
    (first, rest).prop_map(
        |((tier, fits, expires_in), (pref, bound, interruptible, jpy, maximum, account, seed))| {
            Cand {
                tier,
                fits,
                expires_in,
                pref,
                bound,
                interruptible,
                jpy,
                maximum,
                account,
                seed,
            }
        },
    )
}

impl Cand {
    fn ends(&self) -> Moment {
        Moment(NOW.0 + self.expires_in)
    }

    fn funding(&self) -> FundingTier {
        match self.tier {
            0 => FundingTier::FreeLocal,
            1 => FundingTier::GrantPool {
                period_end: self.ends(),
            },
            2 => FundingTier::FreeMonthly {
                resets_day: 1,
                period_end: self.ends(),
            },
            3 => promo(self.ends()),
            4 => FundingTier::PrepaidCredit {
                auto_top_up_must_be_off: true,
            },
            _ => FundingTier::OnDemandCash {
                billing_stop_proved: true,
            },
        }
    }

    fn unit(&self) -> BillUnit {
        let name = if self.jpy {
            unit::JPY_MICRO
        } else {
            unit::USD_MICRO
        };
        BillUnit { name, ..credit() }
    }

    fn offer(&self) -> ComputeOffer {
        ComputeOffer {
            funding: self.funding(),
            unit: self.unit(),
            account: ids("acct", self.account),
            start_bound_ms: self.bound,
            preemptible: self.interruptible,
            image: format!("image-{}", self.seed),
            ..offer(self.maximum)
        }
    }

    fn bid(&self, asked: &Asked) -> Bid {
        let (tier, offer, unit) = (self.funding(), self.offer(), self.unit());
        let facts = Facts {
            tier: &tier,
            burn_by: Some(self.ends()),
            owner_pref: self.pref,
            start_bound_ms: self.bound,
            preemptible: self.interruptible,
            provider: provider::STANDIN,
            billing_domain: id("billing"),
            account: offer.account,
            workspace: offer.workspace,
            project: offer.project,
            chain: id("chain"),
            bucket: id("bucket"),
            period: id("period"),
            unit: Some(&unit),
            maximum: self.maximum,
            left_above_floor: 0,
            region: offer.region.clone(),
            class: offer.class.clone(),
            machine: id("machine"),
            devices: Vec::new(),
            offer_digest: idem::offer_digest(&offer),
        };
        Bid {
            provider: provider::STANDIN,
            account: offer.account,
            class: offer.class.clone(),
            region: offer.region.clone(),
            key: rank::key(facts, asked),
            take: Some(Take::Remote {
                offer: Box::new(offer),
            }),
            funding: tier.clone(),
            unit: Some(unit.clone()),
            maximum: self.maximum,
            blocked: if self.fits {
                Vec::new()
            } else {
                vec![blocked(words::STOP_NEW)]
            },
        }
    }

    /// The order as the specification lists it, written down again.
    fn order(&self, asked: &Asked) -> impl Ord + use<> {
        let free = self.tier == 2 || self.tier == 3;
        let burns = free
            && asked.class != OrderClass::Interactive
            && self.expires_in <= asked.burn_window_ms;
        let band = match self.tier {
            _ if burns => 0,
            0 => 1,
            1 => 2,
            2 | 3 => 3,
            _ => 4,
        };
        let bound = self.bound.unwrap_or(u64::MAX);
        (
            band,
            if free { self.expires_in } else { u64::MAX },
            self.pref,
            if asked.class == OrderClass::Interactive {
                bound / 5_000 + u64::from(!bound.is_multiple_of(5_000))
            } else {
                0
            },
            asked.allows_interruption && self.interruptible,
            bound,
            ids("acct", self.account),
            self.unit().name,
            self.maximum,
            idem::offer_digest(&self.offer()),
        )
    }
}

fn digest(take: &Take) -> Id {
    let Take::Remote { offer } = take else {
        panic!("every one is remote")
    };
    idem::offer_digest(offer)
}

fn asked() -> impl Strategy<Value = Asked> {
    let class = prop_oneof![
        Just(OrderClass::Interactive),
        Just(OrderClass::Normal),
        Just(OrderClass::Background)
    ];
    (
        class,
        any::<bool>(),
        prop_oneof![2 => Just(0u64), 3 => Just(WINDOW)],
    )
        .prop_map(|(class, allows_interruption, burn_window_ms)| Asked {
            class,
            allows_interruption,
            burn_window_ms,
            now: NOW,
        })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn the_first_in_the_written_order_is_taken_in_whatever_order_they_came(
        cands in prop::collection::vec(cand(), 0..=8), asked in asked(), turn in 0usize..8, twice in 0usize..8, cash_shown in any::<bool>(),
    ) {
        let view = if cash_shown { FundingView::ShowCash } else { FundingView::NonCash };
        let bids: Vec<Bid> = cands.iter().map(|one| one.bid(&asked)).collect();
        let plan = decide(&bids, view, 64, NOW);
        let best = cands
            .iter()
            .filter(|one| one.fits && one.tier != 5)
            .min_by_key(|one| one.order(&asked));
        prop_assert_eq!(
            plan.pick.as_ref().map(|pick| digest(&pick.take)),
            best.map(|one| idem::offer_digest(&one.offer()))
        );

        // Cash is listed apart, when asked for or when nothing else is left, and is nowhere else.
        let costs = cands
            .iter()
            .filter(|one| one.tier == 5)
            .map(|one| idem::offer_digest(&one.offer()));
        let costs: BTreeSet<Id> = if cash_shown || best.is_none() {
            costs.collect()
        } else {
            BTreeSet::new()
        };
        prop_assert_eq!(
            plan.cash.iter().map(|one| one.offer_digest).collect::<BTreeSet<_>>(),
            costs
        );
        let costs_cash = |tier: &FundingTier| matches!(tier, FundingTier::OnDemandCash { .. });
        prop_assert_eq!(plan.candidates.iter().filter(|one| costs_cash(&one.funding)).count(), 0);
        prop_assert!(plan.candidates.iter().all(|one| one.key.is_some() == one.blocked.is_empty()));

        let mut turned = bids.clone();
        turned.reverse();
        turned.rotate_left(turn.min(bids.len()));
        turned.extend(bids.get(twice).cloned());
        prop_assert_eq!(decide(&turned, view, 64, NOW), plan);
    }

    /// The line that says why names the first part in which the two differ.
    #[test]
    fn the_reason_is_the_first_difference(a in cand(), b in cand(), asked in asked()) {
        let free = |one: &Cand| Cand { fits: true, tier: one.tier.min(4), ..one.clone() };
        let (a, b) = (free(&a), free(&b));
        let key = |one: &Cand| -> RankKey { one.bid(&asked).key.unwrap() };
        let (first, second) = (key(&a).min(key(&b)), key(&a).max(key(&b)));
        if first == second {
            return Ok(());
        }
        let said = rank::why(&first, &second).kind;
        // Each part in the written order, and whether the two are one in it. Nothing before the named part differs.
        let same = [
            first.band == second.band,
            first.burn_by_ms == second.burn_by_ms,
            first.owner_pref == second.owner_pref,
            first.interactive_start_step == second.interactive_start_step,
            first.interruption_penalty == second.interruption_penalty,
            first.ready_bound_ms == second.ready_bound_ms,
        ];
        let upto = |n: usize| same[..n].iter().all(|one| *one);
        let holds = match said {
            WhyKind::BurnWindow => first.band == 0 && second.band > 0,
            WhyKind::OwnedFits => first.band == 1 && second.band > 1,
            WhyKind::Tier => first.band > 1 && first.band < second.band,
            WhyKind::BurnsFirst => upto(1) && first.burn_by_ms < second.burn_by_ms,
            WhyKind::OwnerPref => upto(2) && first.owner_pref < second.owner_pref,
            WhyKind::StartsSooner => {
                (upto(3) && first.interactive_start_step < second.interactive_start_step)
                    || (upto(5) && first.ready_bound_ms < second.ready_bound_ms)
            }
            WhyKind::NotInterruptible => upto(4) && first.interruption_penalty < second.interruption_penalty,
            WhyKind::CheaperSameUnit => {
                upto(6) && first.unit_name == second.unit_name && first.maximum < second.maximum
            }
            WhyKind::Tie => upto(6) && (first.account != second.account || first.unit_name != second.unit_name || first.maximum == second.maximum),
            WhyKind::NoOwnedFit => false,
        };
        prop_assert!(holds, "{said:?}");
    }
}

#[test]
fn credit_that_ends_goes_before_the_owned_machine_only_inside_the_window() {
    let one = |tier, expires_in| Cand {
        tier,
        fits: true,
        expires_in,
        pref: 0,
        bound: Some(0),
        interruptible: false,
        jpy: false,
        maximum: 1,
        account: 0,
        seed: 0,
    };
    let taken = |class, burn_window_ms, soon| {
        let asked = Asked {
            class,
            allows_interruption: false,
            burn_window_ms,
            now: NOW,
        };
        let bids = [one(0, 1), one(3, soon), one(4, 1)].map(|one| one.bid(&asked));
        decide(&bids, FundingView::NonCash, 8, NOW)
            .pick
            .unwrap()
            .key
            .band
    };
    assert_eq!(taken(OrderClass::Normal, 0, 1), 1);
    assert_eq!(taken(OrderClass::Normal, WINDOW, WINDOW), 0);
    assert_eq!(taken(OrderClass::Normal, WINDOW, WINDOW + 1), 1);
    assert_eq!(taken(OrderClass::Interactive, WINDOW, 1), 1);
}

/// Two amounts in two units are never held against each other.
#[test]
fn a_smaller_number_of_another_unit_is_not_cheaper() {
    let asked = Asked {
        class: OrderClass::Normal,
        allows_interruption: false,
        burn_window_ms: 0,
        now: NOW,
    };
    let one = |jpy, maximum| Cand {
        tier: 4,
        fits: true,
        expires_in: 1,
        pref: 0,
        bound: None,
        interruptible: false,
        jpy,
        maximum,
        account: 0,
        seed: 0,
    };
    let pick = |a: Cand, b: Cand| {
        decide(
            &[a.bid(&asked), b.bid(&asked)],
            FundingView::NonCash,
            8,
            NOW,
        )
        .pick
        .unwrap()
        .key
        .unit_name
    };
    assert_eq!(
        pick(one(true, 1), one(false, 1_000)),
        pick(one(true, 1_000), one(false, 1))
    );
}
