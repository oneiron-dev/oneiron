//! The gate's sentences (the pack's brief, section 6), each AGAINST THE STAND-IN: one test per sentence, named as the
//! sentence. Against a real GCE account every one is NOT PASSED (no real account in this build).

use crate::calling_pack::{CALL_DOWN, CALL_LOOK_UP, CALL_QUOTE, CALL_UP};
use crate::stand_in::*;
use core_gate::types::CallAnswer;
use core_pack_api::rows::scope::Moment;
use pack_rented_machine_providers::gce::{PACK, keys, kinds, words, wire};
use pack_rented_machine_providers::rent_port::*;
use proofs_host::refused;

const HOUR_MS: u64 = 3_600_000;

/// The terms the quote answers for the one class the stand-in vault offers.
fn quoted(vault: &Vault) -> RentTerms {
    RentTerms { class: "g2-standard-8".into(), region: ZONE.into(), rate: 3, startup_ms: 60_000, teardown_ms: 30_000, rounding_ms: 60_000, provider_ends_box: true, quoted_at: Moment(vault.now()), kept_disk_rate: None }
}

fn up_ask(vault: &Vault, key: &str) -> RentUp {
    RentUp { key: a_key(key), account: Vault::account(), class: "g2-standard-8".into(), region: ZONE.into(), ends_at: Moment(vault.now() + HOUR_MS), link: b"pair:stand-in-link-0001".to_vec(), terms: Some(quoted(vault)) }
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

/// The stored rows of the pack's tables other than its accounts, by a scan of every stored row.
fn rows_of_a_box(vault: &mut Vault) -> usize {
    let rows = vault.stored_rows().iter().filter(|(key, _)| key.table.is_under(&PACK) && key.table != kinds::ACCOUNT).count();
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
    assert_eq!(vault.owner::<_, RentState>(CALL_UP, &ask, home()), RentState::Refused { word: TERMS_CHANGED }, "no row gives the handed terms");
    vault.ticks(3);
    assert_eq!(vault.compute_requests(), Vec::<String>::new(), "no request left for the provider");
}

/// Sentences 2, 3 and 7's first half need the create to leave: it is a PAID request (class `Pay` in the pack's
/// table), and the core sends a paid request only under a hold (need G103/MW-1). The lead's ruling of 3 Dec (the
/// second mend run, line 1): Gone and NotThere only on proof. Up answers, a Down comes before the create left: GCE
/// holds no box and no operation of the key, which proves nothing (the core sends the create after the act's
/// commit, and again), so the look-up cannot tell and the Down is Asked. Then the create leaves and the box stands:
/// the vault was never told Gone. Only the offerer's word that the create was told NOT sent makes the absence proof.
#[test]
fn a_down_before_the_create_left_is_never_gone() {
    let mut vault = offered(true);
    assert_eq!(up(&mut vault, "attempt 1"), RentState::Asked, "the create is journalled with the act");
    let not_told = RentLookUp { key: a_key("attempt 1"), account: Vault::account(), up_told: None };
    let down_not_told = RentDown { key: a_key("attempt 1"), account: Vault::account(), resource: None, up_told: None };
    assert_eq!(vault.owner::<_, RentState>(CALL_DOWN, &down_not_told, home()), RentState::Asked, "a Down before the create left is not Gone");
    assert_eq!(vault.owner::<_, RentState>(CALL_LOOK_UP, &not_told, home()), RentState::CannotTell, "no operation and no box prove nothing");
    assert_eq!(look_up(&mut vault, "attempt 1"), RentState::CannotTell, "nor when the create was told sent");
    assert_eq!(down(&mut vault, "attempt 1"), RentState::Asked);
    // The create leaves (under a hold, G103) and GCE makes the box: it stands, and nothing said it was gone.
    vault.far.lock().unwrap().holds_ours(&a_key("attempt 1"));
    let name = wire::box_name(&a_key("attempt 1"));
    assert_eq!(look_up(&mut vault, "attempt 1"), RentState::Up { resource: format!("{ZONE}/{name}"), rate: 3, machine: None });
    assert_eq!(down(&mut vault, "attempt 1"), RentState::Asked, "the delete is asked of the box that stands");
    vault.ticks(3);
    assert_eq!(vault.far.lock().unwrap().deletes, 1, "the box is deleted, not forgotten");
}

/// The lead's ruling of 3 Dec (line 1, a): the create's outcome entry tells the offerer what the core told, by
/// `gpu.rent.up_told`, and keeps no row after. Here the core holds the paid create without a hold and tells it
/// failed: the word is "not sent", and only with that word in the request is the absence proof.
#[test]
fn the_outcome_of_a_create_is_told_to_the_offerer_and_only_then_is_absence_proof() {
    let mut vault = offered(true);
    assert_eq!(up(&mut vault, "attempt 3"), RentState::Asked);
    assert_eq!(rows_of_a_box(&mut vault), 1, "the create's row holds the key until the core tells");
    vault.ticks(3);
    assert!(vault.far.lock().unwrap().inserts.is_empty(), "no create left: the core holds a paid request without a hold");
    let heard = crate::calling_pack::heard(&a_key("attempt 3"));
    assert_eq!(heard.len(), 1, "told once: {heard:?}");
    assert!(!heard[0].sent && !heard[0].not_confirmed && !heard[0].word.is_empty(), "told not sent, with the core's word: {heard:?}");
    assert_eq!(rows_of_a_box(&mut vault), 0, "no row of this pack remains once told");
    let down_told = RentDown { key: a_key("attempt 3"), account: Vault::account(), resource: None, up_told: Some(false) };
    assert_eq!(vault.owner::<_, RentState>(CALL_DOWN, &down_told, home()), RentState::Gone { billed_ms: Some(0) }, "nothing was made: nothing billed");
    let look = RentLookUp { key: a_key("attempt 3"), account: Vault::account(), up_told: Some(false) };
    assert_eq!(vault.owner::<_, RentState>(CALL_LOOK_UP, &look, home()), RentState::NotThere);
    vault.ticks(3);
    assert_eq!(vault.far.lock().unwrap().deletes, 0, "no delete was sent for a box nobody made");
}

/// The lead's ruling 2: a box is ours only by its labels. A box of the key's name without them is reported
/// (`rented.gce.unknown_box`) by Up, LookUp and Down, and is neither adopted nor deleted.
#[test]
fn a_box_without_our_labels_is_never_adopted_nor_deleted() {
    let mut vault = offered(true);
    let name = wire::box_name(&a_key("attempt 1"));
    vault.far.lock().unwrap().holds(&name, serde_json::json!({ wire::VAULT_LABEL: "0000000000000000000000000000000000000000" }));
    let unknown = RentState::Refused { word: words::UNKNOWN_BOX };
    assert_eq!(up(&mut vault, "attempt 1"), unknown, "Up does not adopt it");
    assert_eq!(look_up(&mut vault, "attempt 1"), unknown, "LookUp reports it");
    assert_eq!(down(&mut vault, "attempt 1"), unknown, "Down does not delete it");
    vault.ticks(3);
    let far = vault.far.lock().unwrap();
    assert_eq!((far.inserts.len(), far.deletes, far.instances.len()), (0, 0, 1), "no create, no delete; the box stands");
}

/// The lead's ruling 3: the box's absence proves nothing while an operation of ours is not done.
#[test]
fn a_box_whose_delete_is_not_done_is_asked_and_not_gone() {
    let mut vault = with_a_box_standing();
    let key = a_key("attempt 1");
    let id = wire::request_id(&[b"delete", key.as_bytes()]);
    {
        let mut far = vault.far.lock().unwrap();
        far.instances.clear();
        far.operations.insert(id.clone(), serde_json::json!({ "kind": "compute#operation", "clientOperationId": id, "operationType": "delete", "status": "RUNNING", "insertTime": "1970-01-01T00:30:00.000+00:00" }));
    }
    assert_eq!(look_up(&mut vault, "attempt 1"), RentState::Asked, "a 404 while our delete runs is not gone");
    assert_eq!(down(&mut vault, "attempt 1"), RentState::Asked, "nor for a Down asked again");
    vault.far.lock().unwrap().operations.get_mut(&id).unwrap()["status"] = serde_json::json!("DONE");
    assert_eq!(look_up(&mut vault, "attempt 1"), RentState::CannotTell, "done, but GCE gives no end of the delete: the billed time cannot be told");
    vault.far.lock().unwrap().operations.get_mut(&id).unwrap()["endTime"] = serde_json::json!("1970-01-01T01:00:00.000+00:00");
    assert_eq!(look_up(&mut vault, "attempt 1"), RentState::Gone { billed_ms: Some(HOUR_MS) }, "gone once GCE says the delete is done, billed from the create's taking to the delete's end");
    assert_eq!(vault.far.lock().unwrap().deletes, 0, "no delete was sent again");
}

/// A box that stands at GCE under the key (an earlier act made it).
fn with_a_box_standing() -> Vault {
    let vault = offered(true);
    vault.far.lock().unwrap().holds_ours(&a_key("attempt 1"));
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
    // The lead's ruling of 3 Dec (line 3): the rate it was rented at, never today's row: the Owner takes the row away.
    let unset = vault.set(None, keys::CLASSES, core_pack_api::decls::setting::Value::Map(Default::default()));
    assert!(!matches!(unset, CallAnswer::Refused { .. }), "{unset:?}");
    assert_eq!(look_up(&mut vault, "attempt 1"), RentState::Up { resource: format!("{ZONE}/{name}"), rate: 3, machine: None }, "the box's own rate, not 0");
    let far = vault.far.lock().unwrap();
    assert_eq!((far.instances.len(), far.inserts.len()), (1, 0), "one box for the key and no create");
}

#[test]
fn down_is_confirmed_by_the_provider_and_no_row_of_this_pack_remains() {
    let mut vault = with_a_box_standing();
    up(&mut vault, "attempt 1");
    assert_eq!(rows_of_a_box(&mut vault), 0, "the pack keeps no row of a box");
    assert_eq!(down(&mut vault, "attempt 1"), RentState::Asked, "the delete is journalled");
    assert_eq!(vault.far.lock().unwrap().deletes, 0, "nothing leaves before the act's commit and a tick");
    vault.far.lock().unwrap().clock_s += 3600;
    vault.ticks(3);
    assert_eq!(vault.far.lock().unwrap().deletes, 1, "one delete left");
    // The lead's ruling of 3 Dec (line 3): the billed time from GCE's own operation times, never a silent None.
    assert_eq!(look_up(&mut vault, "attempt 1"), RentState::Gone { billed_ms: Some(HOUR_MS) }, "gone once GCE answers the box is not there");
    assert_eq!(down(&mut vault, "attempt 1"), RentState::Gone { billed_ms: Some(HOUR_MS) });
    assert_eq!(vault.far.lock().unwrap().deletes, 1, "no delete sent again once GCE says it is gone");
    assert_eq!(rows_of_a_box(&mut vault), 0, "no row of this pack remains for the box");
}

/// A twin of HIGH 5: a resource naming another zone is a wish; the box standing in its own zone is not "gone".
#[test]
fn a_down_handed_another_zone_finds_the_box_where_it_stands() {
    let mut vault = with_a_box_standing();
    let name = wire::box_name(&a_key("attempt 1"));
    let ask = RentDown { key: a_key("attempt 1"), account: Vault::account(), resource: Some(format!("us-east1-b/{name}")), up_told: Some(true) };
    assert_eq!(vault.owner::<_, RentState>(CALL_DOWN, &ask, home()), RentState::Asked, "the delete is asked, not a false gone");
    vault.ticks(3);
    assert_eq!(vault.far.lock().unwrap().deletes, 1, "the box was deleted in its own zone");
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

/// The lead's ruling 5: Up rents by the terms it is handed, never by a fresh read of the key. Without them, or with a
/// row changed since the quote, no request leaves.
#[test]
fn a_start_without_its_quoted_terms_asks_for_no_box() {
    let mut vault = offered(true);
    let mut ask = up_ask(&vault, "attempt 1");
    ask.terms = None;
    assert_eq!(refused(vault.owner_answer(CALL_UP, &ask, home())).word, words::TERMS_NOT_HANDED);
    let mut ask = up_ask(&vault, "attempt 1");
    ask.terms.as_mut().expect("terms").rate = 2;
    assert_eq!(vault.owner::<_, RentState>(CALL_UP, &ask, home()), RentState::Refused { word: TERMS_CHANGED }, "the row no longer offers the quoted rate: the port's word");
    let mut ask = up_ask(&vault, "attempt 1");
    ask.terms.as_mut().expect("terms").kept_disk_rate = Some(9);
    assert_eq!(vault.owner::<_, RentState>(CALL_UP, &ask, home()), RentState::Refused { word: TERMS_CHANGED }, "nor the quoted disk rate");
    vault.ticks(3);
    assert!(vault.compute_requests().is_empty(), "no request left for the provider");
}

#[test]
fn a_provider_that_cannot_enforce_an_end_creates_nothing() {
    let mut vault = offered(false);
    let mut ask = up_ask(&vault, "attempt 1");
    ask.terms.as_mut().expect("terms").provider_ends_box = false;
    assert_eq!(vault.owner::<_, RentState>(CALL_UP, &ask, home()), RentState::Refused { word: BOX_HAS_NO_END });
    vault.ticks(3);
    assert!(vault.far.lock().unwrap().inserts.is_empty(), "no create left");
}

/// Sentence 5: a member with no power over orders is refused BY ITS WORD and causes no request at either service;
/// the login's kept value goes to the issuer alone, the short-lived one to GCE's compute host alone, and neither
/// is in a stored row (receipts are rows) nor in an answer.
#[test]
fn a_member_with_no_power_causes_no_request_and_the_key_is_in_no_row() {
    let mut vault = offered(true);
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
    assert!(compute.iter().all(|seen| !String::from_utf8_lossy(&seen.body).contains(CLIENT_ID)), "nor the client");
    for value in [refresh, SHORT_LIVED, std::str::from_utf8(CLIENT_SECRET).expect("text")] {
        assert!(vault.tables_holding(value.as_bytes()).is_empty(), "the login is in no stored row: {:?}", vault.tables_holding(value.as_bytes()));
        assert!(answers.iter().all(|answer| !format!("{answer:?}").contains(value)), "nor in an answer");
    }
}

/// Sentence 8: the boot image is risky. A member the Owner lets change Settings (the core's power, at the vault
/// where the keys are set) sets the normal key and is refused the risky one by its word.
#[test]
fn a_member_cannot_change_the_boot_image() {
    use core_pack_api::base::register::Name;
    use core_pack_api::decls::setting::Value;
    let mut vault = offered(true);
    let member = vault.let_in("member", Some(home()));
    vault.give(core_pack_api::decls::grant::Holder::person(member.person), None, &[Name::new("setting.set")], core_grant::Reach::Vault);
    let control = vault.set_signed(Some(member.key), keys::CLASSES, Value::Map(Default::default()));
    assert!(!matches!(control, CallAnswer::Refused { .. }), "the same member sets the normal key: {control:?}");
    let changed = refused(vault.set(Some(member.key), keys::BOOT_IMAGE, Value::Text("projects/example-other/global/images/other".into())));
    assert_eq!(changed.word, Name::new("setting.risky_needs_owner"), "{}", changed.why);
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
    let ask = RentLookUp { key: a_key("attempt 1"), account: Vault::account(), up_told: Some(true) };
    let refusal = refused(vault.owner_answer(CALL_LOOK_UP, &ask, elsewhere()));
    assert_eq!(refusal.word, words::NO_SUCH_ACCOUNT, "the account connected at home is not there elsewhere: {}", refusal.why);
    let down_ask = RentDown { key: a_key("attempt 1"), account: Vault::account(), resource: None, up_told: Some(true) };
    assert_eq!(refused(vault.owner_answer(CALL_DOWN, &down_ask, elsewhere())).word, words::NO_SUCH_ACCOUNT);
    vault.ticks(3);
    assert!(vault.compute_requests().is_empty(), "no request left for the provider");
    assert_eq!(vault.far.lock().unwrap().instances.len(), 1, "the box stands");
}

/// GCE's deletes and the boxes it holds.
fn deletes_and_boxes(vault: &Vault) -> (usize, usize) {
    let far = vault.far.lock().unwrap();
    (far.deletes, far.instances.len())
}

/// Two passes of the sweep job (its cadence is ten minutes).
fn sweeps(vault: &mut Vault) {
    for _ in 0..2 {
        vault.tick_after(601_000);
    }
}

/// gpu-jobs' fifteenth issue (the reading's HIGH body.rs:366): GCE ignores a repeat of a request id it knows, so a
/// delete it failed is never asked again under its own. The look-up answers the port's word `gpu.rent_delete_failed`
/// only while the last delete sent failed and no newer one is journalled; the offerer's Down in that pass asks again
/// at once under an id derived from the failed one; the box is deleted; a look-up (a read) deletes no row, and the
/// next whole sweep deletes the rows kept for the gone box.
#[test]
fn a_failed_delete_is_told_by_the_ports_word_and_the_next_down_asks_again_at_once() {
    let mut vault = with_a_box_standing();
    let shown = RentState::Up { resource: format!("{ZONE}/{}", wire::box_name(&a_key("attempt 1"))), rate: 3, machine: None };
    vault.far.lock().unwrap().fail_deletes = 1;
    assert_eq!(down(&mut vault, "attempt 1"), RentState::Asked);
    assert_eq!(look_up(&mut vault, "attempt 1"), shown, "a delete journalled, not failed: what GCE shows");
    vault.ticks(3);
    assert_eq!(deletes_and_boxes(&vault), (1, 1), "GCE took the delete and failed it: the box stands");
    assert_eq!(look_up(&mut vault, "attempt 1"), RentState::Refused { word: DELETE_FAILED }, "the last delete sent failed: the port's word");
    assert_eq!(deletes_and_boxes(&vault).0, 1, "the look-up sends no delete");
    assert_eq!(down(&mut vault, "attempt 1"), RentState::Asked, "the Down of that pass asks again at once");
    assert_eq!(look_up(&mut vault, "attempt 1"), shown, "a newer delete is journalled: the word is given no more");
    vault.ticks(3);
    assert_eq!(deletes_and_boxes(&vault), (2, 0), "the second delete, under a new id, deleted the box");
    assert!(matches!(look_up(&mut vault, "attempt 1"), RentState::Gone { billed_ms: Some(_) }), "gone, with its billed time");
    assert!(rows_of_a_box(&mut vault) > 0, "a look-up is a read: it deleted no row");
    sweeps(&mut vault);
    assert_eq!(rows_of_a_box(&mut vault), 0, "the whole sweep that no longer shows the box deleted its rows (the reading's MED body.rs:348)");
    assert!(matches!(up(&mut vault, "attempt 1"), RentState::Gone { .. }), "Up after our own delete says gone, as the look-up does");
    assert_eq!(deletes_and_boxes(&vault).0, 2, "no delete is sent once GCE says the box is gone");
}

/// The reading's MED body.rs:118 (the brief's section 3, "termination is asked again until confirmed"): the walk of
/// deletes starts at the newest one journalled, so the ninth failed delete is asked again like the first; the tenth
/// delete, each under a new id, deletes the box.
#[test]
fn a_delete_is_asked_again_after_the_ninth_failure_until_the_box_is_gone() {
    let mut vault = with_a_box_standing();
    vault.far.lock().unwrap().fail_deletes = 9;
    for attempt in 1..=10 {
        assert_eq!(down(&mut vault, "attempt 1"), RentState::Asked, "Down {attempt} asks");
        vault.ticks(3);
        assert_eq!(deletes_and_boxes(&vault).0, attempt, "delete {attempt} left");
    }
    assert_eq!(deletes_and_boxes(&vault), (10, 0), "the tenth delete deleted the box");
    assert!(matches!(look_up(&mut vault, "attempt 1"), RentState::Gone { billed_ms: Some(_) }), "gone, with its billed time");
}

/// The twin for a box GCE stopped by itself (taken away, its disk kept): its failed delete is told by the same word,
/// the next Down deletes it (the box with its `autoDelete` boot disk), its billed time ends at its own stop, and the
/// stop row goes with the next whole sweep.
#[test]
fn a_stopped_box_whose_delete_failed_is_asked_again_and_its_rows_go_with_the_sweep() {
    let mut vault = with_a_box_standing();
    {
        let mut far = vault.far.lock().unwrap();
        far.clock_s += 600;
        far.stops(&wire::box_name(&a_key("attempt 1")));
        far.clock_s += 3_000;
        far.fail_deletes = 1;
    }
    assert_eq!(look_up(&mut vault, "attempt 1"), RentState::TakenAway, "stopped, no delete of ours: taken away");
    assert_eq!(down(&mut vault, "attempt 1"), RentState::Asked);
    vault.ticks(3);
    assert_eq!(look_up(&mut vault, "attempt 1"), RentState::Refused { word: DELETE_FAILED }, "not TakenAway: the last delete failed");
    assert_eq!(down(&mut vault, "attempt 1"), RentState::Asked);
    vault.ticks(3);
    assert_eq!(deletes_and_boxes(&vault), (2, 0), "the stopped box is deleted");
    assert_eq!(look_up(&mut vault, "attempt 1"), RentState::Gone { billed_ms: Some(600_000) }, "billed to the box's own stop");
    sweeps(&mut vault);
    assert_eq!(rows_of_a_box(&mut vault), 0, "no stop row and no asked row outlive the box");
}

/// The reading's MED body.rs:247: GCE stopped the box by itself (its end, or a spot box taken back) before gpu-jobs'
/// Down. The billed time ends at the box's own stop, read while the stopped box is still seen; the kept span after
/// it is the disk's (`kept_disk_rate`), not the machine's. Gone keeps no row of the box.
#[test]
fn the_billed_time_ends_where_gce_stopped_the_box() {
    let mut vault = with_a_box_standing();
    let name = wire::box_name(&a_key("attempt 1"));
    {
        let mut far = vault.far.lock().unwrap();
        far.clock_s += 600;
        far.stops(&name);
        far.clock_s += 3_000;
    }
    assert_eq!(down(&mut vault, "attempt 1"), RentState::Asked);
    vault.ticks(3);
    assert_eq!(down(&mut vault, "attempt 1"), RentState::Gone { billed_ms: Some(600_000) }, "billed to the stop, not to the delete");
    assert_eq!(rows_of_a_box(&mut vault), 0, "no row of the box remains");
}

/// The reading's new HIGH, the path it names: a second Up of one key while the first create has not left. The
/// offerer sends one Up per key; this side refuses a second create too: while a create of the key is journalled and
/// not told (its row stands), Up answers Asked and journals nothing.
#[test]
fn a_second_up_of_a_key_whose_create_has_not_left_makes_no_second_create() {
    let mut vault = offered(true);
    assert_eq!(up(&mut vault, "attempt 4"), RentState::Asked);
    assert_eq!(up(&mut vault, "attempt 4"), RentState::Asked, "the second Up, before any tick");
    assert_eq!(rows_of_a_box(&mut vault), 1, "one create journalled for the key, not two");
    vault.ticks(3);
    assert_eq!(crate::calling_pack::heard(&a_key("attempt 4")).len(), 1, "one create told");
}

/// The lead's ruling of 3 Dec (line 8), the pack's half of sentence 4: the boxes under the vault's tag are listed
/// through the declared find route, a box under the tag that no key of ours names among them, another vault's box
/// not; nothing is deleted. Reporting them to gpu-jobs needs an operation its port does not have (NAMES-GAP).
#[test]
fn the_boxes_under_the_vaults_tag_are_listed_and_none_is_deleted() {
    use pack_rented_machine_providers::gce::{forms::BoxesSeen, verbs};
    let mut vault = with_a_box_standing();
    let tag = wire::account_tag(&home().world, &Vault::account());
    vault.far.lock().unwrap().holds("oneiron-unknown-1", serde_json::json!({ wire::VAULT_LABEL: tag }));
    vault.far.lock().unwrap().holds("oneiron-other-vault-1", serde_json::json!({ wire::VAULT_LABEL: "0000000000000000000000000000000000000000" }));
    let seen: BoxesSeen = vault.owner(verbs::BOX_LIST, &Vault::account(), home());
    let mut resources: Vec<String> = seen.boxes.iter().map(|b| b.resource.clone()).collect();
    resources.sort();
    let ours = wire::box_name(&a_key("attempt 1"));
    assert!(seen.whole, "the stand-in's listing is whole");
    assert_eq!(resources, vec![format!("{ZONE}/{ours}"), format!("{ZONE}/oneiron-unknown-1")], "ours and the unknown box under our tag; not another vault's");
    vault.ticks(3);
    let far = vault.far.lock().unwrap();
    assert_eq!((far.deletes, far.instances.len()), (0, 3), "the listing deletes nothing");
}

/// The lead's ruling of 3 Dec (line 1, c): a Down or a look-up handed an account that is not the one the box was made
/// in finds nothing there, and that proves nothing: never Gone, never not there; the box stands.
#[test]
fn a_down_handed_another_account_than_the_boxs_is_never_gone() {
    let mut vault = with_a_box_standing();
    let other = vault.connect_project("example-project-2").account;
    let ask = RentDown { key: a_key("attempt 1"), account: other, resource: None, up_told: Some(true) };
    assert_eq!(vault.owner::<_, RentState>(CALL_DOWN, &ask, home()), RentState::Asked, "nothing found in another project proves nothing");
    let look = RentLookUp { key: a_key("attempt 1"), account: other, up_told: Some(true) };
    assert_eq!(vault.owner::<_, RentState>(CALL_LOOK_UP, &look, home()), RentState::CannotTell);
    vault.ticks(3);
    let far = vault.far.lock().unwrap();
    assert_eq!((far.deletes, far.instances.len()), (0, 1), "the box stands in its own project");
}
