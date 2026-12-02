//! A held inner act ends with its outer act (the packs' need SUM-HELD-ORPHAN: money left for an act nobody waited
//! for). A body whose inner call is held for an ask, that does NOT wait on it and ends REFUSED, leaves no held act
//! and no ask behind: the Owner's later yes runs nothing. A body that ends DONE left the held act to the Owner on
//! purpose, and it stands. Through the base host in a rooted vault: install, call, the Owner's answers, ticks.

use super::home;
use super::platform_filler::{Encodes, filler, table_encoded};
use super::platforms::{self, Choice, Sent, Text, verbs};
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::base::register::Name;
use proofs_host::{Build, LetIn, Vault};

/// A rooted vault with the pack that offers the port and one platform whose entry is a SEND: a member's call of
/// it is held for the Owner. Bea chose it.
fn vault() -> (Vault, LetIn) {
    let (platform, body) = filler("platform-a", Encodes::Sending);
    let build = Build::default().with_pack(platforms::declaration(), platforms::body()).with_pack(platform.clone(), body);
    let mut vault = Vault::open(build);
    for declaration in [platforms::declaration(), platform] {
        vault.install(&declaration);
    }
    let bea = vault.let_in("Bea", Some(home()));
    let _: Choice = vault.done_by(Some(bea.key), verbs::CHOOSE, &Choice { platform: Name::new("platform-a") }, home());
    (vault, bea)
}

/// After the outer act ended: no ask is open, nothing of the request is kept, and a yes to whatever asks, with the
/// ticks after it, reaches no platform. The entry's one end is "dropped".
fn nothing_is_left_of_the_held_entry(vault: &mut Vault) {
    let kept: Vec<String> = vault.tables_holding(b"zebra-quartz").into_iter().filter(|table| table.starts_with("gate.held")).collect();
    vault.reopen();
    assert_eq!(kept, Vec::<String>::new(), "the held entry's kept request is gone with its outer act");
    let asks = vault.open_asks();
    assert!(asks.is_empty(), "the ask of the held entry is withdrawn with its outer act: {asks:?}");
    let (after, _) = vault.confirm_every_open_ask();
    assert!(vault.rows_of::<u64>(&table_encoded("platform-a")).is_empty(), "the platform was not reached: nobody waited for it");
    assert!(after.iter().all(|receipt| receipt.verb != Name::new("platform-a.encode") || receipt.end != ReceiptEnd::Applied), "no tick applied the entry");
}

/// The body ends REFUSED after its inner call was held: the member's send-now is refused with the pack's own word,
/// nothing of it landed, and the held entry of the platform ends with it.
#[test]
fn a_held_inner_act_is_dropped_and_its_ask_withdrawn_when_its_outer_act_ends_refused() {
    let (mut vault, bea) = vault();
    let answer = vault.call_as(&bea.key, verbs::SEND_NOW, &Text { text: "the owl said zebra-quartz".into() }, home());
    assert!(matches!(&answer, CallAnswer::Refused { refusal, .. } if refusal.word == platforms::words::WOULD_WAIT), "the verb does not wait: {answer:?}");
    nothing_is_left_of_the_held_entry(&mut vault);
}

/// The other way to end: the body ends DONE after its inner call was held. Its own act landed and it chose to go
/// on without the platform, so the held entry is NOT an orphan: it stands for the Owner, whose yes runs it once
/// (a pack's job that asks for a one-way act and goes on is built on this).
#[test]
fn a_held_inner_act_stands_for_the_owner_when_its_outer_act_ends_done_without_waiting() {
    let (mut vault, bea) = vault();
    let sent: Sent = vault.done_by(Some(bea.key), verbs::SEND_IF_FREE, &Text { text: "the owl said zebra-quartz".into() }, home());
    assert_eq!(sent.frame_bytes, 0, "the verb went on without the platform");
    assert_eq!(vault.open_asks().len(), 1, "the ask of the held entry stands");
    let receipts = vault.confirm_the_one_open_ask();
    assert_eq!(receipts.iter().filter(|receipt| receipt.verb == Name::new("platform-a.encode") && receipt.end == ReceiptEnd::Applied).count(), 1, "the Owner's yes runs the entry once: {receipts:?}");
    assert_eq!(vault.rows_of::<u64>(&table_encoded("platform-a")), vec![1], "the platform was reached once");
}

/// The other side: an outer act that WAITS keeps its held inner act, and the Owner's yes runs both, once.
#[test]
fn an_outer_act_that_waits_keeps_its_held_inner_act_and_both_run_after_the_owners_yes() {
    let (mut vault, bea) = vault();
    let answer = vault.call_as(&bea.key, verbs::SEND_TEXT, &Text { text: "the heron stands".into() }, home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "the member's act waits on its held filler: {answer:?}");
    assert_eq!(vault.open_asks().len(), 1, "the ask of the held entry stands while its outer act waits");
    let receipts = vault.confirm_the_one_open_ask();
    assert_eq!(receipts.iter().filter(|receipt| receipt.verb == verbs::SEND_TEXT && receipt.end == ReceiptEnd::Applied).count(), 1, "the waiting act is applied once: {receipts:?}");
    assert_eq!(vault.rows_of::<u64>(&table_encoded("platform-a")), vec![1], "the platform was reached once");
}

/// A wait two deep (the packs' need MR-5): the member's platform is a relay whose own call of a second platform is
/// held. The relay waits on that send, and the member's act waits on the relay: it is answered "held", not
/// refused. One ask is open. After the Owner's yes the send, the relay and the member's act are each applied once.
#[test]
fn an_act_waits_on_an_inner_act_that_itself_waits_and_all_three_run_once_after_the_owners_yes() {
    let (relay, relay_body) = filler("platform-a", Encodes::RelayingTo("platform-b"));
    let (last, last_body) = filler("platform-b", Encodes::Sending);
    let build = Build::default().with_pack(platforms::declaration(), platforms::body()).with_pack(relay.clone(), relay_body).with_pack(last.clone(), last_body);
    let mut vault = Vault::open(build);
    for declaration in [platforms::declaration(), relay, last] {
        vault.install(&declaration);
    }
    let bea = vault.let_in("Bea", Some(home()));
    let _: Choice = vault.done_by(Some(bea.key), verbs::CHOOSE, &Choice { platform: Name::new("platform-a") }, home());
    let answer = vault.call_as(&bea.key, verbs::SEND_TEXT, &Text { text: "the heron stands".into() }, home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "the member's act waits on the relay, which waits on the held send: {answer:?}");
    vault.reopen();
    assert_eq!(vault.open_asks().len(), 1, "one ask: the send's");
    let receipts = vault.confirm_the_one_open_ask();
    let applied = |verb: &Name| receipts.iter().filter(|receipt| &receipt.verb == verb && receipt.end == ReceiptEnd::Applied).count();
    assert_eq!((applied(&Name::new("platform-b.encode")), applied(&Name::new("platform-a.encode")), applied(&verbs::SEND_TEXT)), (1, 1, 1), "the send, the relay and the member's act are each applied once: {receipts:?}");
    assert_eq!(vault.rows_of::<u64>(&table_encoded("platform-b")), vec![1], "the second platform was reached once");
}
