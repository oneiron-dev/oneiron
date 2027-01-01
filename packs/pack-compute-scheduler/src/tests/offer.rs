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
        word(|o, _| o.ends_at = Moment(NOW.0 + 599_999)),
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
