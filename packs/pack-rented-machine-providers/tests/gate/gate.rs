//! The gate's sentences (the pack's brief, section 6), each AGAINST THE STAND-IN: one test per sentence, named as the
//! sentence. Against a real GCE account every one is NOT PASSED (no real account in this build).

use crate::calling_pack::{CALL_DOWN, CALL_LOOK_UP, CALL_UP};
use crate::stand_in::*;
use core_pack_api::rows::scope::Moment;
use pack_rented_machine_providers::gce::{wire, words};
use pack_rented_machine_providers::rent_port::*;
use proofs_host::refused;

const HOUR_MS: u64 = 3_600_000;

fn up_ask(vault: &Vault, key: &str) -> RentUp {
    let terms = RentTerms {
        class: "g2-standard-8".into(), region: ZONE.into(), rate: 3,
        startup_ms: 60_000, teardown_ms: 30_000, rounding_ms: 60_000,
        provider_ends_box: true, quoted_at: Moment(vault.now()), kept_disk_rate: None,
    };
    RentUp {
        key: a_key(key), account: Vault::account(), class: terms.class.clone(), region: terms.region.clone(),
        ends_at: Moment(vault.now() + HOUR_MS), link: b"pair:stand-in-link-0001".to_vec(), terms: Some(terms),
    }
}

fn up(vault: &mut Vault, key: &str) -> RentState {
    let ask = up_ask(vault, key);
    vault.owner(CALL_UP, &ask, home())
}

fn look_up(vault: &mut Vault, key: &str) -> RentState {
    vault.owner(CALL_LOOK_UP, &RentLookUp { key: a_key(key), account: Vault::account(), up_told: Some(true) }, home())
}

fn down(vault: &mut Vault, key: &str) -> RentState {
    vault.owner(CALL_DOWN, &RentDown { key: a_key(key), account: Vault::account(), resource: None, up_told: Some(true) }, home())
}

/// A vault with the account connected and one class offered.
fn offered() -> Vault {
    let mut vault = Vault::installed();
    vault.connect();
    vault.offer();
    vault
}

#[test]
fn a_box_the_provider_takes_away_is_told_by_look_up() {
    let mut vault = offered();
    vault.far.lock().unwrap().holds_ours(&a_key("attempt 1"));
    up(&mut vault, "attempt 1");
    vault.far.lock().unwrap().stops(&wire::box_name(&a_key("attempt 1")));
    assert_eq!(look_up(&mut vault, "attempt 1"), RentState::TakenAway);
    vault.far.lock().unwrap().instances.clear();
    assert_eq!(look_up(&mut vault, "attempt 1"), RentState::TakenAway, "a box this pack found and nobody here deleted is taken away");
    assert_eq!(vault.far.lock().unwrap().deletes, 0, "the look-up deletes nothing");
}

#[test]
fn a_member_with_no_power_causes_no_request_and_the_key_is_in_no_row() {
    let mut vault = offered();
    let member = vault.let_in("member", Some(home()));
    let ask = up_ask(&vault, "attempt 1");
    let refusal = refused(vault.call_as(&member.key, CALL_UP, &ask, home()));
    assert_eq!(refusal.word, core_pack_api::base::register::Name::new("grant.missing_power"), "{}", refusal.why);
    vault.ticks(3);
    assert!(vault.service.seen().is_empty() && vault.issuer.seen().is_empty(), "no request to either service");
    vault.far.lock().unwrap().holds_ours(&a_key("attempt 2"));
    let answers = [up(&mut vault, "attempt 2"), look_up(&mut vault, "attempt 2"), down(&mut vault, "attempt 2")];
    vault.ticks(3);
    let refresh = std::str::from_utf8(REFRESH).expect("text");
    let (compute, issuer) = (vault.service.seen(), vault.issuer.seen());
    assert!(!compute.is_empty() && !issuer.is_empty(), "both services were reached");
    assert!(compute.iter().all(|seen| seen.header("authorization").is_some_and(|v| v.starts_with(&format!("Bearer {SHORT_LIVED}")))), "GCE is sent the short-lived login");
    assert!(compute.iter().all(|seen| seen.header("host") == Some(wire::HOST)), "every compute request names GCE's host");
    assert!(compute.iter().all(|seen| !String::from_utf8_lossy(&seen.body).contains(refresh) && seen.headers.iter().all(|(_, v)| !v.contains(refresh))), "the kept value never goes to GCE");
    assert!(issuer.iter().all(|seen| seen.method == "POST" && seen.path == "/token" && seen.header("host") == Some(ISSUER) && String::from_utf8_lossy(&seen.body).contains(refresh)), "the kept value goes to the issuer alone");
    assert!(compute.iter().all(|seen| !String::from_utf8_lossy(&seen.body).contains(CLIENT_ID)));
    assert!(!compute.iter().any(|seen| seen.method == "POST"));
    for value in [refresh, SHORT_LIVED, std::str::from_utf8(CLIENT_SECRET).expect("text")] {
        let rows = vault.tables_holding(value.as_bytes());
        assert!(rows.is_empty(), "login in {rows:?}");
        assert!(answers.iter().all(|answer| !format!("{answer:?}").contains(value)), "nor in an answer");
    }
}

// Guards: mismatched quoted terms must not rent or bill a box that was never quoted for.
#[test]
fn up_with_terms_of_another_class_or_zone_asks_for_no_box() {
    let mut vault = offered();
    let mut wrong_class = up_ask(&vault, "attempt 1");
    wrong_class.class = "g2-standard-16".into();
    let mut wrong_zone = up_ask(&vault, "attempt 2");
    wrong_zone.region = "europe-west1-b".into();
    for ask in [wrong_class, wrong_zone] {
        let denial = refused(vault.owner_answer(CALL_UP, &ask, home()));
        assert_eq!(denial.word, words::TERMS_NOT_HANDED);
    }
    vault.ticks(3);
    assert!(vault.service.seen().is_empty(), "no request left for the provider");
}
