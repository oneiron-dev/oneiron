//! What is offered, and at what price: a Spot instance at the most it may be charged, which is never more than on demand.

use crate::bench::{Bench, RUN_MS};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use forms_compute::names::{unit, words as said};
use forms_compute::rent::QuoteAsk;
use forms_compute::{
    BillUnitClass, CashRisk, DeviceClaim, FundingTier, IsolationTier, NetworkEgress, Preemptible,
    Sharing, TerminationMode,
};
use pack_provider_aws::{keys, words};

fn words_of(b: &mut Bench, ask: &QuoteAsk) -> Vec<Name> {
    b.quote(ask).denials.into_iter().map(|no| no.word).collect()
}

#[test]
fn spot_and_on_demand_are_two_classes_of_one_list() {
    let mut b = Bench::new();
    let ask = b.quote_ask();
    let offers = b.quote(&ask).offers;
    let classes: Vec<_> = offers.iter().map(|one| one.class.as_str()).collect();
    // The type whose Spot rate is above its rate on demand is in neither.
    assert_eq!(classes, ["c7i.2xlarge/spot", "c7i.2xlarge", "g6e.xlarge"]);
    let (spot, certain) = (&offers[0], &offers[1]);
    // Ten minutes, one, and one and a half; the volume at 4,800 an hour for all of it.
    let f = &spot.facts;
    assert_eq!(
        (f.run_max, f.startup_max, f.teardown_max, f.storage_max),
        (25_334, 2_534, 3_800, 1_000)
    );
    assert_eq!((spot.maximum, f.peak_per_hour), (32_668, 156_800));
    assert_eq!(certain.maximum, 60_000 + 6_000 + 9_000 + 1_000);
    assert_eq!((spot.preemptible, certain.preemptible), (true, false));
    for offer in &offers {
        assert_eq!(offer.region, "us-east-1");
        assert_eq!(offer.isolation, IsolationTier::DedicatedVm);
        // A schedule would be a second request: nothing ends it with its create.
        assert!(matches!(
            offer.termination,
            TerminationMode::ArmedGuardOptIn { .. }
        ));
        assert_eq!(offer.cash, CashRisk::Unknown);
    }

    let only = |b: &mut Bench, wanted: Preemptible| {
        let mut ask = b.quote_ask();
        (ask.class, ask.spec.ext.preemptible) = (String::new(), wanted);
        let offers = b.quote(&ask).offers;
        offers.iter().map(|one| one.preemptible).collect::<Vec<_>>()
    };
    assert_eq!(only(&mut b, Preemptible::Required), [true]);
    assert_eq!(only(&mut b, Preemptible::Forbidden), [false, false]);

    // The other account makes its machines in its own region, where no device is listed.
    b.turn_to(1);
    let ask = b.quote_ask();
    let offers = b.quote(&ask).offers;
    assert_eq!(offers.len(), 2);
    assert!(offers.iter().all(|one| one.region == "us-west-2"));
}

#[test]
fn what_it_has_not_is_said() {
    let mut b = Bench::new();
    let good = b.quote_ask();
    for (change, word) in [
        (
            (|ask| ask.spec.ext.isolation_tier = IsolationTier::MicroVm) as fn(&mut QuoteAsk),
            said::ISOLATION,
        ),
        (
            |ask| ask.spec.ext.network_egress = NetworkEgress::None,
            said::EGRESS,
        ),
        (|ask| ask.region = "us-west-2".into(), said::REGION),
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
    assert_eq!(b.far.seen().len(), 0);
    for (change, word) in [
        (
            (|ask| ask.unit.class = BillUnitClass::Cash) as fn(&mut QuoteAsk),
            said::UNPRICED,
        ),
        (|ask| ask.unit.name = unit::JPY_MICRO, said::UNPRICED),
        (|ask| ask.spec.ext.deadline = Moment(1), said::DEADLINE),
        (|ask| ask.spec.resources.threads = 9, said::TOO_LARGE),
        (
            |ask| {
                ask.spec.ext.deadline = Moment(ask.spec.ext.deadline.0 - 10 * RUN_MS);
            },
            said::DEADLINE,
        ),
    ] {
        let mut ask = good.clone();
        ask.class = "c7i.2xlarge".into();
        change(&mut ask);
        assert_eq!(words_of(&mut b, &ask), [word]);
    }

    let mut gpu = good.clone();
    gpu.spec.resources.devices = vec![DeviceClaim {
        kind: Name::new("gpu"),
        count: 1,
        memory_mib: 20_000,
        features: Vec::new(),
        sharing: Sharing::Exclusive,
    }];
    let offers = b.quote(&gpu).offers;
    assert_eq!((offers.len(), offers[0].class.as_str()), (1, "g6e.xlarge"));

    b.v.put_setting(keys::BOOT_IMAGE, Value::Text(String::new()));
    let denied = b.quote(&good).denials.remove(0);
    let key = Some(keys::BOOT_IMAGE);
    assert_eq!((denied.word, denied.key), (words::NO_BOOT_IMAGE, key));
}
