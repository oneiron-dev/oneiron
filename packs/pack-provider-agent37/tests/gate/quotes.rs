//! What is offered and at what price, and the wallet: asked about at the quote, and again before the create.

use crate::agent37::clean_wallet;
use crate::bench::{Bench, RUN_MS};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use forms_compute::names::{unit, words as said};
use forms_compute::rent::{OfferFacts, QuoteAsk, RentState};
use forms_compute::{
    BillUnitClass, CashRisk, FundingTier, IsolationTier, NetworkEgress, Preemptible, Switch,
    TerminationMode,
};
use pack_provider_agent37::words;
use serde_json::{Value, json};

fn words_of(b: &mut Bench, ask: &QuoteAsk) -> Vec<Name> {
    b.quote(ask).denials.into_iter().map(|no| no.word).collect()
}

/// Both types are containers until somebody proves more; the vCPUs and the memory of a `vm` cost two and a half times as
/// much, and its disk the same.
#[test]
fn a_quote_is_the_tariff_exactly_for_both_types() {
    let mut b = Bench::new();
    let ask = b.quote_ask();
    let offers = b.quote(&ask).offers;
    let (one, vm) = (&offers[0], &offers[1]);
    assert_eq!((one.class.as_str(), vm.class.as_str()), ("default", "vm"));
    // 8.80 dollars a month for ten minutes, for two and for seventy-five; the disk at 1.60 for all of it.
    let parts = |f: &OfferFacts| (f.run_max, f.startup_max, f.teardown_max, f.storage_max);
    assert_eq!(parts(&one.facts), (2_010, 402, 15_069, 3_179));
    assert_eq!(parts(&vm.facts), (5_023, 1_005, 37_672, 3_179));
    assert_eq!((one.maximum, vm.maximum), (20_660, 46_879));
    let hour = (one.facts.peak_per_hour, vm.facts.peak_per_hour);
    assert_eq!(hour, (14_247, 32_329));
    for offer in &offers {
        assert_eq!(offer.isolation, IsolationTier::Container);
        assert_eq!(offer.cash, CashRisk::Impossible);
        assert_eq!(offer.start_bound_ms, None);
        assert_eq!(
            offer.termination,
            TerminationMode::IdleStopPlusArmedGuard {
                idle_stop_ms: 900_000,
                delete_after_stop_ms: 3_600_000,
            }
        );
        assert_eq!(
            offer.ends_at,
            // The same start, run and end that are paid for.
            Moment(offer.latest_accept.0 + 120_000 + RUN_MS + 4_500_000)
        );
    }
}

#[test]
fn what_it_has_not_is_said_and_asks_nothing() {
    let mut b = Bench::new();
    let good = b.quote_ask();
    for (change, word) in [
        (
            (|ask| ask.spec.ext.isolation_tier = IsolationTier::MicroVm) as fn(&mut QuoteAsk),
            said::ISOLATION,
        ),
        (
            |ask| ask.spec.ext.isolation_tier = IsolationTier::DedicatedVm,
            said::ISOLATION,
        ),
        (
            |ask| ask.spec.ext.network_egress = NetworkEgress::None,
            said::EGRESS,
        ),
        (
            |ask| ask.spec.ext.preemptible = Preemptible::Required,
            said::INTERRUPTIBLE,
        ),
        (|ask| ask.region = "eu".into(), said::REGION),
        (
            |ask| {
                ask.funding = FundingTier::OnDemandCash {
                    billing_stop_proved: true,
                }
            },
            said::UNSUPPORTED,
        ),
        (|ask| ask.spec.ext.run_ms = 0, said::DEADLINE),
    ] {
        let mut ask = good.clone();
        change(&mut ask);
        assert_eq!(words_of(&mut b, &ask), [word]);
    }
    assert_eq!(b.far.api.seen().len(), 0);
    for (change, word) in [
        (
            (|ask| ask.unit.class = BillUnitClass::Cash) as fn(&mut QuoteAsk),
            said::UNPRICED,
        ),
        (|ask| ask.unit.name = unit::JPY_MICRO, said::UNPRICED),
        (|ask| ask.spec.ext.deadline = Moment(1), said::DEADLINE),
    ] {
        let mut ask = good.clone();
        change(&mut ask);
        assert_eq!(words_of(&mut b, &ask), [word.clone(), word]);
    }
}

/// A wallet that fills itself is cash by another name, and one in debt makes nothing. What is not said plainly blocks.
#[test]
fn a_wallet_that_is_not_plainly_clean_makes_nothing_at_the_quote_and_at_the_create() {
    let mut b = Bench::new();
    let (top_up, due) = (words::AUTO_TOP_UP_ON, words::PAST_DUE);
    for (field, value, word, cash, switch) in [
        (
            "auto_top_up",
            json!({ "enabled": true, "threshold_usd": 10 }),
            &top_up,
            CashRisk::Possible,
            Switch::On,
        ),
        (
            "auto_top_up",
            json!({}),
            &top_up,
            CashRisk::Unknown,
            Switch::Unknown,
        ),
        (
            "auto_top_up",
            json!({ "enabled": "false" }),
            &top_up,
            CashRisk::Unknown,
            Switch::Unknown,
        ),
        (
            "auto_top_up",
            Value::Null,
            &top_up,
            CashRisk::Unknown,
            Switch::Unknown,
        ),
        (
            "past_due",
            json!(true),
            &due,
            CashRisk::Possible,
            Switch::Off,
        ),
        (
            "past_due",
            Value::Null,
            &due,
            CashRisk::Unknown,
            Switch::Off,
        ),
    ] {
        b.far.far().first().billing = clean_wallet();
        // The quote saw a clean wallet; it changed before the create.
        let ask = b.up_ask("a box");
        b.far.far().first().billing[field] = value.clone();
        let word = word.clone();
        assert_eq!(
            b.up(&ask),
            RentState::Refused { word: word.clone() },
            "{value}"
        );
        let quote = b.quote_ask();
        let reply = b.quote(&quote);
        assert!(reply.offers.is_empty());
        assert_eq!(reply.denials[0].word, word, "{value}");
        let page = b.meter("");
        assert_eq!(page.flags, [word, said::STOP_NEW]);
        assert_eq!((page.cash, page.auto_top_up), (cash, switch), "{value}");
    }
    assert_eq!((b.far.creates().len(), b.far.far().made), (0, 0));
}

/// What is left must be known and cover the most a box may cost, at the quote and again at the create. Exactly enough is
/// enough, and a dearer type is refused beside a cheaper one that is covered.
#[test]
fn a_box_the_balance_does_not_cover_is_not_made() {
    let mut b = Bench::new();
    b.far.far().first().billing["balance_usd"] = json!("0.02066");
    let quote = b.quote_ask();
    let reply = b.quote(&quote);
    assert_eq!((reply.offers.len(), reply.offers[0].maximum), (1, 20_660));
    let denied = &reply.denials[0];
    assert_eq!(denied.word, words::BALANCE_TOO_LOW);
    assert_eq!((denied.needs, denied.has), (Some(46_879), Some(20_660)));
    let ask = b.up_ask("a box");
    for (left, word) in [
        (json!("0.0206599"), words::BALANCE_TOO_LOW),
        (json!(-1), said::PARTIAL_READING),
        (Value::Null, said::PARTIAL_READING),
    ] {
        b.far.far().first().billing["balance_usd"] = left.clone();
        let state = b.up(&ask);
        assert_eq!(state, RentState::Refused { word: word.clone() }, "{left}");
        assert!(words_of(&mut b, &quote).contains(&word), "{left}");
    }
    assert_eq!(b.meter("").flags, [said::PARTIAL_READING, said::STOP_NEW]);
    assert_eq!(b.far.creates().len(), 0);
    b.far.far().first().billing["balance_usd"] = json!("0.02066");
    let ask = b.up_ask("a covered box");
    assert_eq!(b.up(&ask), RentState::Requested);
    assert_eq!(b.far.creates().len(), 1);
}

/// What is awake counts, what is of an unknown state too, and what sleeps does not. Exactly enough is enough.
#[test]
fn an_instance_that_does_not_fit_the_awake_memory_is_not_made() {
    let mut b = Bench::new();
    b.far.far().stands("awake", "running", json!(150));
    b.far.far().stands("strange", "hibernating", json!(41.5));
    b.far.far().stands("asleep", "asleep", json!(64));
    // 200 less 150 and 42 is 8: the box fits.
    let ask = b.up_ask("a box");
    let page = b.meter("");
    let quota = &page.quota[0];
    assert_eq!((quota.used, quota.limit), (192, 200));
    assert_eq!(page.funds[0].remaining, Some(41_870_000));
    assert_eq!(page.boxes.len(), 3);

    b.far.far().stands("one-more", "starting", json!(1));
    let word = said::QUOTA_EXHAUSTED;
    assert_eq!(b.up(&ask), RentState::Refused { word: word.clone() });
    let quote = b.quote_ask();
    let denied = b.quote(&quote).denials.remove(0);
    assert_eq!(
        (denied.word, denied.needs, denied.has),
        (word, Some(8), Some(7))
    );

    // The memory of one that is awake, or the limit, is not known.
    let word = said::PARTIAL_READING;
    b.far.far().stands("one-more", "running", Value::Null);
    assert_eq!(b.up(&ask), RentState::Refused { word: word.clone() });
    b.far.far().first().instances.clear();
    b.far.far().first().billing["memory_limit_gb"] = Value::Null;
    assert_eq!(b.up(&ask), RentState::Refused { word });
    assert_eq!(b.far.creates().len(), 0);
}
