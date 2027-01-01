//! What is offered, at what price, and what the free trial does not pay for.

use crate::bench::{Bench, RUN_MS};
use core_pack_api::rows::scope::Moment;
use forms_compute::names::{unit, words as said};
use forms_compute::rent::QuoteAsk;
use forms_compute::{
    BillUnit, BillUnitClass, CashRisk, DeviceClaim, FundingTier, IsolationTier, NetworkEgress,
    Preemptible, Sharing, TerminationMode,
};
use pack_provider_gcp::{guard::policy, keys, words};

fn a_gpu(ask: &mut QuoteAsk) {
    ask.spec.resources.devices = vec![DeviceClaim {
        kind: core_pack_api::base::register::Name::new("gpu"),
        count: 1,
        memory_mib: 20_000,
        features: Vec::new(),
        sharing: Sharing::Exclusive,
    }];
}

fn words_of(b: &mut Bench, ask: &QuoteAsk) -> Vec<core_pack_api::base::register::Name> {
    b.quote(ask).denials.into_iter().map(|no| no.word).collect()
}

/// The same hours in two currencies, each from its own rates: none is worked out from the other.
#[test]
fn a_quote_is_exact_in_dollars_and_in_yen() {
    let mut b = Bench::new();
    let mut ask = b.quote_ask();
    let offers = b.quote(&ask).offers;
    assert_eq!(offers.len(), 1);
    let one = &offers[0];
    // 90,000 an hour: 10 minutes, one minute and a minute and a half; the disk at 1,200 for all of it.
    let f = &one.facts;
    assert_eq!(
        (f.run_max, f.startup_max, f.teardown_max, f.storage_max),
        (15_000, 1_500, 2_250, 250)
    );
    assert_eq!((one.maximum, f.peak_per_hour), (19_000, 91_200));
    assert_eq!((f.rounding_ms, f.least_billed_ms), (1_000, 60_000));
    assert_eq!(
        one.termination,
        TerminationMode::ProviderHardEnd { run_ms: RUN_MS }
    );
    assert_eq!(one.isolation, IsolationTier::DedicatedVm);
    // The name of a trial proves no trial: nothing here says that no cash can be charged.
    assert_eq!(one.cash, CashRisk::Unknown);
    assert_eq!(one.ends_at, Moment(one.latest_accept.0 + RUN_MS + 150_000));

    ask.unit.name = unit::JPY_MICRO;
    let yen = b.quote(&ask).offers.remove(0);
    assert_eq!((yen.maximum, yen.facts.run_max), (2_850_000, 2_250_000));
    assert_eq!(yen.facts.tariff, one.facts.tariff);

    // A class with no rate in the unit has no price, and cash is none of the two.
    b.turn_to(1);
    let mut ask = b.quote_ask();
    ask.class = "c3-highcpu-176".into();
    assert_eq!(b.quote(&ask).offers.len(), 1);
    ask.unit.name = unit::JPY_MICRO;
    assert_eq!(words_of(&mut b, &ask), [said::UNPRICED]);
    ask.unit = BillUnit {
        class: BillUnitClass::Cash,
        name: unit::USD_MICRO,
    };
    assert_eq!(words_of(&mut b, &ask), [said::UNPRICED]);
}

/// The trial pays for no device and nothing Google may take back: that is known without asking Google anything.
#[test]
fn the_free_trial_is_refused_devices_and_spot_before_anything_is_asked() {
    let mut b = Bench::new();
    let mut gpu = b.quote_ask();
    a_gpu(&mut gpu);
    let mut spot = b.quote_ask();
    spot.spec.ext.preemptible = Preemptible::Required;
    for ask in [&gpu, &spot] {
        let reply = b.quote(ask);
        assert!(reply.offers.is_empty());
        assert_eq!(reply.denials[0].word, words::SKU_NOT_COVERED);
    }
    assert_eq!(b.far.since().len(), 0);

    // A family it does not pay for, and a region nobody checked.
    for (class, region) in [
        ("g2-standard-8", ""),
        ("c3-highcpu-176", ""),
        ("e2-standard-2/spot", ""),
        ("e2-standard-2", "europe-west1"),
    ] {
        let mut ask = b.quote_ask();
        (ask.class, ask.region) = (class.into(), region.into());
        ask.spec.ext.preemptible = Preemptible::Allowed;
        assert_eq!(
            words_of(&mut b, &ask),
            [words::SKU_NOT_COVERED],
            "{class} {region}"
        );
    }

    // An upgraded account gets each of them, unless the bucket it draws on is the trial's.
    b.turn_to(1);
    for (ask, class) in [
        (&mut gpu, "g2-standard-8"),
        (&mut spot, "e2-standard-2/spot"),
    ] {
        ask.ctx = b.ctx.clone();
        let offers = b.quote(ask).offers;
        assert_eq!((offers.len(), offers[0].class.as_str()), (1, class));
        assert_eq!(offers[0].cash, CashRisk::Unknown);
        ask.funding = FundingTier::PromoGrant {
            expires_at: Moment(u64::MAX),
            sku_policy: policy::FREE_TRIAL,
        };
        assert_eq!(words_of(&mut b, ask), [words::SKU_NOT_COVERED]);
    }
}

#[test]
fn what_it_has_not_is_said() {
    let mut b = Bench::new();
    let mut ask = b.quote_ask();
    ask.spec.ext.isolation_tier = IsolationTier::MicroVm;
    ask.spec.ext.network_egress = NetworkEgress::None;
    ask.spec.ext.run_ms = 1_000;
    let expected = [said::ISOLATION, said::EGRESS, said::DEADLINE];
    assert_eq!(words_of(&mut b, &ask), expected);

    // Google ends a machine at a whole second: a run that is none is not cut to fit.
    let mut ask = b.quote_ask();
    ask.spec.ext.run_ms = RUN_MS + 500;
    assert_eq!(words_of(&mut b, &ask), [said::DEADLINE]);

    let mut ask = b.quote_ask();
    ask.region = "us-central1".into();
    ask.spec.resources.memory_mib = 1 << 20;
    assert!(words_of(&mut b, &ask).contains(&said::TOO_LARGE));
    let mut ask = b.quote_ask();
    ask.spec.ext.deadline = Moment(b.v.now() + RUN_MS);
    assert!(words_of(&mut b, &ask).contains(&said::DEADLINE));

    b.v.put_setting(
        keys::BOOT_IMAGE,
        core_pack_api::decls::setting::Value::Text(String::new()),
    );
    let ask = b.quote_ask();
    let denied = b.quote(&ask).denials.remove(0);
    assert_eq!(
        (denied.word, denied.key),
        (words::NO_BOOT_IMAGE, Some(keys::BOOT_IMAGE))
    );
}
