//! The gate's sentences (the pack's brief, section 6), each AGAINST THE STAND-IN: one test per sentence, named as the
//! sentence. Against a real GCE account every one is NOT PASSED (no real account in this build).

use crate::calling_pack::{CALL_DOWN, CALL_LOOK_UP, CALL_QUOTE, CALL_UP};
use crate::stand_in::*;
use core_gate::types::CallAnswer;
use core_pack_api::rows::scope::Moment;
use pack_rented_machine_providers::gce::{keys, kinds, words, wire};
use pack_rented_machine_providers::rent_port::*;
use proofs_host::refused;

const HOUR_MS: u64 = 3_600_000;

fn up_ask(vault: &Vault, key: &str) -> RentUp {
    RentUp { key: a_key(key), account: Vault::account(), class: "g2-standard-8".into(), region: "us-central1".into(), ends_at: Moment(vault.now() + HOUR_MS), link: b"pair:stand-in-link-0001".to_vec() }
}

fn up(vault: &mut Vault, key: &str) -> RentState {
    let ask = up_ask(vault, key);
    vault.owner(CALL_UP, &ask, home())
}

fn look_up(vault: &mut Vault, key: &str) -> RentState {
    vault.owner(CALL_LOOK_UP, &RentLookUp { key: a_key(key), account: Vault::account() }, home())
}

fn down(vault: &mut Vault, key: &str) -> RentState {
    vault.owner(CALL_DOWN, &RentDown { key: a_key(key), account: Vault::account(), resource: None }, home())
}

/// The rows of the pack's box table, by a scan of every stored row.
fn box_rows(vault: &mut Vault) -> usize {
    let rows = vault.stored_rows().iter().filter(|(key, _)| key.table == kinds::BOX).count();
    vault.reopen();
    rows
}

/// A vault with the account connected and one class offered.
fn offered(ends: bool) -> Vault {
    let mut vault = Vault::installed();
    vault.connect();
    vault.offer(ends);
    vault
}

#[test]
fn with_the_classes_empty_no_request_leaves_for_the_provider() {
    let mut vault = Vault::installed();
    vault.connect();
    let ask = RentQuoteAsk { account: Vault::account(), request: Request::default(), class: String::new(), region: String::new() };
    let quote = refused(vault.owner_answer(CALL_QUOTE, &ask, home()));
    assert_eq!(quote.word, words::NO_SUCH_CLASS, "no rented offer with the classes empty: {}", quote.why);
    let ask = up_ask(&vault, "attempt 1");
    let start = refused(vault.owner_answer(CALL_UP, &ask, home()));
    assert_eq!(start.word, words::NO_SUCH_CLASS, "{}", start.why);
    vault.ticks(3);
    assert_eq!(vault.compute_requests(), Vec::<String>::new(), "no request left for the provider");
}

/// Sentences 2, 3 and 7's first half need the create to leave: it is a PAID request (class `Pay` in the pack's
/// table), and the core sends a paid request only under a hold (need G103/MW-1). This test proves the side that
/// holds today: the create is journalled once, does not leave, and its outcome is told on as the core's word.
#[test]
fn the_create_is_a_paid_request_and_leaves_only_under_a_hold() {
    let mut vault = offered(true);
    assert_eq!(up(&mut vault, "attempt 1"), RentState::Asked, "the create is journalled with the act");
    vault.ticks(3);
    assert!(vault.far.lock().unwrap().inserts.is_empty(), "no create left: the core holds a paid request without a hold");
    let told = look_up(&mut vault, "attempt 1");
    assert_eq!(told, RentState::Refused { word: core_pack_api::base::register::Name::new("secret.paid_without_hold") }, "the outcome is told on as the core's word");
    assert_eq!(up(&mut vault, "attempt 1"), told, "the key's create is not sent again");
    vault.ticks(3);
    let asked: Vec<String> = vault.compute_requests().into_iter().filter(|r| r.starts_with("POST")).collect();
    assert!(asked.is_empty(), "{asked:?}");
}

/// A box that stands at GCE under the key (an earlier act made it).
fn with_a_box_standing() -> Vault {
    let vault = offered(true);
    vault.far.lock().unwrap().holds(&wire::box_name(&a_key("attempt 1")));
    vault
}

#[test]
fn a_box_that_stands_under_the_key_is_found_and_no_second_is_made() {
    let mut vault = with_a_box_standing();
    let name = wire::box_name(&a_key("attempt 1"));
    assert_eq!(up(&mut vault, "attempt 1"), RentState::Up { resource: format!("{ZONE}/{name}"), rate: 3, machine: None }, "found before any create");
    vault.ticks(3);
    assert_eq!(up(&mut vault, "attempt 1"), RentState::Up { resource: format!("{ZONE}/{name}"), rate: 3, machine: None });
    assert_eq!(look_up(&mut vault, "attempt 1"), RentState::Up { resource: format!("{ZONE}/{name}"), rate: 3, machine: None });
    let far = vault.far.lock().unwrap();
    assert_eq!((far.instances.len(), far.inserts.len()), (1, 0), "one box for the key and no create");
}

#[test]
fn down_is_confirmed_by_the_provider_and_no_row_of_this_pack_remains() {
    let mut vault = with_a_box_standing();
    up(&mut vault, "attempt 1");
    assert_eq!(box_rows(&mut vault), 1, "the box row stands before the down");
    assert_eq!(down(&mut vault, "attempt 1"), RentState::Asked, "the delete is journalled");
    assert_eq!(vault.far.lock().unwrap().deletes, 0, "nothing leaves before the act's commit and a tick");
    vault.ticks(3);
    assert_eq!(vault.far.lock().unwrap().deletes, 1, "one delete left");
    assert_eq!(look_up(&mut vault, "attempt 1"), RentState::Gone { billed_ms: None }, "gone once GCE answers the box is not there");
    assert_eq!(down(&mut vault, "attempt 1"), RentState::Gone { billed_ms: None });
    assert_eq!(vault.far.lock().unwrap().deletes, 1, "no delete sent again once GCE says it is gone");
    assert_eq!(box_rows(&mut vault), 0, "no row of this pack remains for the box");
}

#[test]
fn a_box_the_provider_takes_away_is_told_by_look_up() {
    let mut vault = with_a_box_standing();
    up(&mut vault, "attempt 1");
    vault.far.lock().unwrap().stops(&wire::box_name(&a_key("attempt 1")));
    assert_eq!(look_up(&mut vault, "attempt 1"), RentState::TakenAway);
    vault.far.lock().unwrap().instances.clear();
    assert_eq!(look_up(&mut vault, "attempt 1"), RentState::TakenAway, "a box this pack found and nobody here deleted is taken away");
    assert_eq!(vault.far.lock().unwrap().deletes, 0, "the look-up deletes nothing");
}

#[test]
fn a_provider_that_cannot_enforce_an_end_creates_nothing() {
    let mut vault = offered(false);
    assert_eq!(up(&mut vault, "attempt 1"), RentState::Refused { word: BOX_HAS_NO_END });
    vault.ticks(3);
    assert!(vault.far.lock().unwrap().inserts.is_empty(), "no create left");
}

#[test]
fn a_member_with_no_power_causes_no_request_and_the_key_is_in_no_row() {
    let mut vault = offered(true);
    let mia = vault.let_in("Mia", Some(home()));
    let ask = up_ask(&vault, "attempt 1");
    let answer = vault.call_as(&mia.key, CALL_UP, &ask, home());
    assert!(!matches!(answer, CallAnswer::Done { .. }), "a member with no power over orders makes no box: {answer:?}");
    vault.ticks(3);
    assert!(vault.compute_requests().is_empty(), "no request to the provider");
    vault.far.lock().unwrap().holds(&wire::box_name(&a_key("attempt 2")));
    up(&mut vault, "attempt 2");
    down(&mut vault, "attempt 2");
    vault.ticks(3);
    let seen = vault.service.seen();
    assert!(seen.iter().any(|seen| seen.header("authorization").is_some_and(|v| v.starts_with("Bearer stand-in-access-"))), "the login was used, renewed at the issuer");
    assert!(seen.iter().filter(|seen| seen.header("authorization").is_some()).all(|seen| seen.path.starts_with("/compute/")), "the login goes only to the host of the pack's table");
    for value in [&REFRESH[..], b"stand-in-access-"] {
        assert!(vault.tables_holding(value).is_empty(), "the login is in no stored row: {:?}", vault.tables_holding(value));
    }
}

#[test]
fn a_member_cannot_change_the_boot_image() {
    let mut vault = offered(true);
    let mia = vault.let_in("Mia", Some(home()));
    let changed = vault.set(Some(mia.key), keys::BOOT_IMAGE, core_pack_api::decls::setting::Value::Text("projects/example-other/global/images/other".into()));
    assert!(!matches!(changed, CallAnswer::Done { .. }), "a member does not change the risky key: {changed:?}");
}

#[test]
fn close_reopen_and_tick_give_the_same_answer_once() {
    let mut vault = with_a_box_standing();
    let first = up(&mut vault, "attempt 1");
    vault.reopen();
    vault.ticks(4);
    assert_eq!(up(&mut vault, "attempt 1"), first, "the same answer after a close, a reopen and ticks");
    assert_eq!(look_up(&mut vault, "attempt 1"), first);
    let far = vault.far.lock().unwrap();
    assert_eq!((far.inserts.len(), far.deletes, far.instances.len()), (0, 0, 1), "nothing was sent again");
}

#[test]
fn a_call_at_another_place_does_not_reach_the_account_or_the_provider() {
    let mut vault = with_a_box_standing();
    let ask = RentLookUp { key: a_key("attempt 1"), account: Vault::account() };
    let refusal = refused(vault.owner_answer(CALL_LOOK_UP, &ask, elsewhere()));
    assert_eq!(refusal.word, words::NO_SUCH_ACCOUNT, "the account connected at home is not there elsewhere: {}", refusal.why);
    let down_ask = RentDown { key: a_key("attempt 1"), account: Vault::account(), resource: None };
    assert_eq!(refused(vault.owner_answer(CALL_DOWN, &down_ask, elsewhere())).word, words::NO_SUCH_ACCOUNT);
    vault.ticks(3);
    assert!(vault.compute_requests().is_empty(), "no request left for the provider");
    assert_eq!(vault.far.lock().unwrap().instances.len(), 1, "the box stands");
}
