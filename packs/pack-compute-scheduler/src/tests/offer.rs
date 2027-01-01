//! An offer is taken as it was asked for, whole, or not at all.

use super::made_up::*;
use crate::forms::rent::ComputeOffer;
use crate::forms::*;
use crate::names::{provider, words};
use crate::offer::{Wanted, ruled, sound};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use proofs_host::models::id;

fn word(change: impl Fn(&mut ComputeOffer, &mut AccountRow)) -> Option<Name> {
    let (mut one, mut account) = (offer(100), account());
    let (funding, unit, spec) = (one.funding.clone(), one.unit.clone(), spec());
    change(&mut one, &mut account);
    let wanted = Wanted {
        spec: &spec,
        trust: CodeTrust::Own,
        unit: &unit,
        funding: &funding,
        volumes: false,
    };
    let why = sound(&one, &account, wanted, NOW).err()?;
    Some(why[0].word.clone())
}

#[test]
fn every_part_of_an_offer_is_checked() {
    assert_eq!(word(|_, _| {}), None);
    let changed: [fn(&mut ComputeOffer, &mut AccountRow); 9] = [
        |o, _| o.v = 2,
        |o, _| o.provider = provider::MODAL,
        |_, a| a.provider_pin = id("another"),
        |o, _| o.account = id("another"),
        |o, _| o.workspace = id("another"),
        |o, _| o.project = id("another"),
        |o, _| o.unit.class = BillUnitClass::Cash,
        |o, _| o.funding = FundingTier::FreeLocal,
        |o, _| o.bucket = Some((id("bucket"), id("period"))),
    ];
    for change in changed {
        assert_eq!(word(change), Some(words::OFFER_CHANGED));
    }
    let late: [fn(&mut ComputeOffer, &mut AccountRow); 3] = [
        |o, _| o.expires = NOW,
        |o, _| o.latest_accept = NOW,
        |o, _| o.quoted_at = Moment(NOW.0 + 1),
    ];
    for change in late {
        assert_eq!(word(change), Some(words::OFFER_EXPIRED));
    }
    assert_eq!(word(|o, _| o.maximum = 0), Some(words::UNPRICED));
    assert_eq!(word(|o, _| o.maximum = 99), Some(words::UNPRICED));
    assert_eq!(
        word(|o, _| (o.facts.storage_max, o.maximum) = (u64::MAX, u64::MAX)),
        Some(words::UNPRICED)
    );
    assert_eq!(
        word(|o, _| o.ends_at = Moment(o.latest_accept.0 + 629_999)),
        Some(words::DEADLINE)
    );
    assert_eq!(
        word(|o, _| o.ends_at = Moment(o.latest_accept.0 + 630_000)),
        None
    );
    // One that ends when it can last be taken leaves no time at all to whoever takes it then.
    assert_eq!(
        word(|o, _| o.latest_accept = o.ends_at),
        Some(words::DEADLINE)
    );
    assert_eq!(
        word(|o, _| o.ends_at = Moment(NOW.0 + 10 * HOUR + 1)),
        Some(words::DEADLINE)
    );
    assert_eq!(
        word(|_, a| a.regions = vec!["there".into()]),
        Some(words::REGION)
    );
    assert_eq!(
        word(|o, _| o.isolation = IsolationTier::Container),
        Some(words::ISOLATION)
    );
}

/// An end that only this vault brings about is one the Owner allowed for the account, and never one for cash.
#[test]
fn somebody_ends_every_box() {
    let ends = |termination, allowed: &[u8]| {
        word(|o, a| (o.termination, a.termination_optin) = (termination, allowed.to_vec()))
    };
    let hard = |run_ms| TerminationMode::ProviderHardEnd { run_ms };
    assert_eq!(ends(hard(600_000), &[]), None);
    assert_eq!(ends(hard(600_001), &[]), Some(words::UNSUPPORTED));
    let idle = TerminationMode::IdleStopPlusArmedGuard {
        idle_stop_ms: 1,
        delete_after_stop_ms: 0,
    };
    assert_eq!(ends(idle, &[]), Some(words::UNSUPPORTED));
    assert_eq!(ends(idle, &[1]), None);
    let armed = TerminationMode::ArmedGuardOptIn {
        guard_every_ms: 30_000,
    };
    assert_eq!(ends(armed, &[1]), Some(words::UNSUPPORTED));
    assert_eq!(ends(armed, &[2]), None);
    let (mut one, mut account) = (offer(100), account());
    one.funding = FundingTier::OnDemandCash {
        billing_stop_proved: true,
    };
    (one.termination, account.termination_optin) = (armed, vec![2]);
    let (funding, unit, spec) = (one.funding.clone(), one.unit.clone(), spec());
    let wanted = Wanted {
        spec: &spec,
        trust: CodeTrust::Own,
        unit: &unit,
        funding: &funding,
        volumes: false,
    };
    assert_eq!(
        sound(&one, &account, wanted, NOW).unwrap_err()[0].word,
        words::UNSUPPORTED
    );
}

/// The open host is for machines of the vault's own, a fence inside a program is for a program alone, and a whole rented
/// machine is no fence around foreign code.
#[test]
fn a_rented_place_holds_only_what_its_fence_can() {
    let said = |tier, trust, change: fn(&mut ComputeSpec, &mut ComputeOffer)| {
        let (mut one, mut spec) = (offer(100), spec());
        (one.isolation, spec.ext.isolation_tier) = (tier, tier);
        change(&mut spec, &mut one);
        let wanted = Wanted {
            spec: &spec,
            trust,
            unit: &one.unit,
            funding: &one.funding,
            volumes: true,
        };
        sound(&one, &account(), wanted, NOW).map_err(|why| why[0].word.clone())
    };
    let (own, foreign, no) = (CodeTrust::Own, CodeTrust::Foreign, Some(words::ISOLATION));
    let as_is: fn(&mut ComputeSpec, &mut ComputeOffer) = |_, _| {};
    for trust in [own, foreign] {
        assert_eq!(said(IsolationTier::Host, trust, as_is).err(), no);
        assert_eq!(said(IsolationTier::MicroVm, trust, as_is).err(), None);
        assert_eq!(said(IsolationTier::InProgram, trust, as_is).err(), no);
        let runner: fn(&mut ComputeSpec, &mut ComputeOffer) =
            |s, _| s.ext.workload_kind = WorkloadKind::InteractiveSandbox;
        assert_eq!(said(IsolationTier::InProgram, trust, runner).err(), None);
        let on_a_device: fn(&mut ComputeSpec, &mut ComputeOffer) = |s, o| {
            s.ext.workload_kind = WorkloadKind::InteractiveSandbox;
            o.capacity.devices.push(DeviceSlot {
                id: "dev-0".into(),
                kind: Name::new("gpu"),
                memory_mib: 1,
                free_mib: 1,
                features: Vec::new(),
                shareable: false,
                held_alone: false,
                sharers: 0,
            });
        };
        assert_eq!(said(IsolationTier::InProgram, trust, on_a_device).err(), no);
    }
    assert_eq!(said(IsolationTier::DedicatedVm, own, as_is).err(), None);
    assert_eq!(said(IsolationTier::DedicatedVm, foreign, as_is).err(), no);
    // A whole machine is not the small one that was asked for.
    let wants_micro: fn(&mut ComputeSpec, &mut ComputeOffer) =
        |s, _| s.ext.isolation_tier = IsolationTier::MicroVm;
    assert_eq!(said(IsolationTier::DedicatedVm, own, wants_micro).err(), no);
}

#[test]
fn a_rule_bounds_the_amount_the_class_and_the_region() {
    let rule = |per_act_max, classes: &[&str], regions: &[&str]| DrawRuleRow {
        id: id("rule"),
        place: home(),
        subject: id("person"),
        buckets: Vec::new(),
        per_act_max,
        classes: classes.iter().map(|c| c.to_string()).collect(),
        regions: regions.iter().map(|r| r.to_string()).collect(),
        allow_owned: true,
        expires: Moment(u64::MAX),
        revoked: false,
    };
    let may = |rule| ruled(&offer(100), &rule).is_ok();
    assert!(may(rule(100, &[], &[])) && may(rule(100, &["small"], &["here", "there"])));
    assert!(
        !may(rule(99, &[], &[]))
            && !may(rule(100, &["large"], &[]))
            && !may(rule(100, &[], &["there"]))
    );
}

/// The digest names every part of an offer: what differs in one of them, a cheaper one too, is another offer.
#[test]
fn each_part_of_an_offer_is_in_its_digest() {
    let changes: [fn(&mut ComputeOffer); 31] = [
        |o| o.v += 1,
        |o| o.provider = Name::new("provider.other"),
        |o| o.provider_pin = ids("x", 1),
        |o| o.account = ids("x", 1),
        |o| o.workspace = ids("x", 1),
        |o| o.project = ids("x", 1),
        |o| o.class.push('x'),
        |o| o.region.push('x'),
        |o| o.image.push('x'),
        |o| o.capacity.threads += 1,
        |o| o.capacity.memory_mib += 1,
        |o| o.unit.name = Name::new("other.unit"),
        |o| o.maximum -= 1,
        |o| o.maximum += 1,
        |o| o.facts.run_max += 1,
        |o| o.facts.startup_max += 1,
        |o| o.facts.storage_max += 1,
        |o| o.facts.teardown_max += 1,
        |o| o.facts.peak_per_hour += 1,
        |o| o.facts.rounding_ms += 1,
        |o| o.facts.least_billed_ms += 1,
        |o| o.facts.tariff = ids("x", 1),
        |o| o.start_bound_ms = Some(7),
        |o| o.quoted_at.0 += 1,
        |o| o.expires.0 += 1,
        |o| o.latest_accept.0 += 1,
        |o| o.ends_at.0 += 1,
        |o| o.bucket = Some((ids("x", 1), ids("x", 2))),
        |o| o.pay = None,
        |o| o.cash = CashRisk::Unknown,
        |o| o.termination = TerminationMode::ProviderHardEnd { run_ms: 7 },
    ];
    let digest = crate::forms::kit::idem::offer_digest;
    let pay = bucket("one", 1, Moment(NOW.0 + HOUR)).pay;
    assert!(pay.is_some());
    let was = ComputeOffer {
        pay,
        ..offer(1_000)
    };
    for (n, change) in changes.iter().enumerate() {
        let mut other = was.clone();
        change(&mut other);
        assert_ne!(other, was, "{n}");
        assert_ne!(digest(&other), digest(&was), "{n}");
    }
}
