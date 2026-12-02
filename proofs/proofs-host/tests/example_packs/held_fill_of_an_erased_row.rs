//! A held fill of a port between packs is BOUND to the row its request was made from (the packs' need CHAN-R5):
//! the words of an erased row do not stay in what the Gate keeps of a held act, and the Owner's later yes sends
//! nothing. Through the base host in a rooted vault: install, call, the Owner's erase and confirm, ticks.

use super::library::{self, PageArgs};
use super::platform_filler::{Encodes, filler, table_encoded};
use super::platforms::{self, Choice, verbs};
use super::{home, rows_in_form};
use core_gate::core_body::part_a::memory::{REDACT, Redaction};
use core_gate::types::{CallAnswer, Receipt, ReceiptEnd};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{RecordId, record_key};
use proofs_host::{Build, Vault};

/// A rooted vault with the pack that offers the port, one platform whose entry is a SEND (a member's call of it
/// is held for the Owner), and the pack whose pages are sent.
fn vault() -> Vault {
    let (platform, body) = filler("platform-a", Encodes::Sending);
    let build = Build::default().with_pack(platforms::declaration(), platforms::body()).with_pack(platform.clone(), body).with_pack(library::declaration(), library::body());
    let mut vault = Vault::open(build);
    for declaration in [platforms::declaration(), platform, library::declaration()] {
        vault.install(&declaration);
    }
    vault
}

/// The promise "an erase leaves nothing": Bea sends the words of a page through her platform; the platform's own
/// entry is held for the Owner WITH its request, the page's words. The Owner erases the page. After the ticks no
/// table of the vault holds the words (the held fill is gone with them), the held fill ended refused, and a yes of
/// the Owner's to whatever still asks reaches no platform. A page that stands is sent after the yes, once.
#[test]
fn the_words_of_an_erased_page_leave_the_held_fill_of_its_send_and_the_owners_yes_then_sends_nothing() {
    let mut vault = vault();
    let bea = vault.let_in("Bea", Some(home()));
    let _: Choice = vault.done_by(Some(bea.key), verbs::CHOOSE, &Choice { platform: Name::new("platform-a") }, home());
    let entry = Name::new("platform-a.encode");

    // A page that stands: held with the filler, sent once after the Owner's yes.
    let stands: Id = vault.done_by(Some(bea.key), library::verbs::ADD_PAGE, &PageArgs { text: "the heron stands".into() }, home());
    let held = vault.call_as(&bea.key, verbs::SEND_PAGE, &stands, home());
    assert!(matches!(held, CallAnswer::Held { .. }), "the member's act is held with its filler: {held:?}");
    let receipts = vault.confirm_the_one_open_ask();
    assert_eq!(receipts.iter().filter(|receipt| receipt.verb == verbs::SEND_PAGE && receipt.end == ReceiptEnd::Applied).count(), 1, "a page that stands is sent after the yes: {receipts:?}");
    assert_eq!(vault.rows_of::<u64>(&table_encoded("platform-a")), vec![1], "the platform was reached once");
    vault.reopen();

    // A page that is erased while the fill of its send is held.
    let page: Id = vault.done_by(Some(bea.key), library::verbs::ADD_PAGE, &PageArgs { text: "the owl said zebra-quartz".into() }, home());
    let held = vault.call_as(&bea.key, verbs::SEND_PAGE, &page, home());
    assert!(matches!(held, CallAnswer::Held { .. }), "the member's act is held with its filler: {held:?}");
    assert!(vault.tables_holding(b"zebra-quartz").iter().any(|table| table.starts_with("gate.held")), "the held fill keeps its request, the page's words");
    vault.reopen();
    // The ticks after the erase may refuse: the member's own act runs again and finds its page gone.
    vault.erase_confirmed(&record_key(RecordId(page)), home());
    let (erased, _) = vault.ticks_and_refusals(8);
    let kept = vault.tables_holding(b"zebra-quartz");
    vault.reopen();
    let (after_the_yes, _) = vault.confirm_every_open_ask();
    let reached = vault.rows_of::<u64>(&table_encoded("platform-a"));
    assert_eq!((kept, reached), (Vec::<String>::new(), vec![1]), "no table keeps the erased page's words, and the platform was reached for the first page only");
    // The receipts as the vault keeps them: the sweep of an erase reports none of its own to the tick.
    let ends_of = |verb: &Name, receipts: &[Receipt]| -> Vec<(ReceiptEnd, Option<String>)> { receipts.iter().filter(|receipt| &receipt.verb == verb && receipt.end != ReceiptEnd::Held).map(|receipt| (receipt.end, receipt.word.as_ref().map(|word| word.as_str().to_string()))).collect() };
    let receipts = rows_in_form::<Receipt>(&mut vault, &core_gate::kinds::TABLE_RECEIPT);
    let dropped = (ReceiptEnd::Dropped, Some("gate.envelope_changed".to_string()));
    assert_eq!(ends_of(&entry, &receipts).iter().filter(|end| **end == dropped).count(), 1, "the held fill of the erased page ended once, dropped with the word of a changed envelope: {:?}", ends_of(&entry, &receipts));
    assert_eq!(ends_of(&entry, &receipts).iter().filter(|(end, _)| *end == ReceiptEnd::Applied).count(), 1, "and the platform's entry was applied for the first page alone");
    assert_eq!(ends_of(&verbs::SEND_PAGE, &receipts).iter().filter(|(end, _)| *end == ReceiptEnd::Applied).count(), 1, "the member's send of the erased page was not applied: {:?}", ends_of(&verbs::SEND_PAGE, &receipts));
    assert!(erased.iter().chain(&after_the_yes).all(|receipt| receipt.verb != entry || receipt.end != ReceiptEnd::Applied), "no tick after the erase applied the platform's entry");
}

/// The other half, "a change of the row ends the held fill": no erase and so no sweep. The Owner redacts the page
/// while the fill of its send is held, then says yes to the ask: the held fill is not resumed, it ends dropped
/// with the word of a changed envelope, the platform is not reached, and `gate.held` keeps the words no longer.
#[test]
fn a_held_fill_whose_page_was_redacted_ends_at_the_owners_yes_and_reaches_no_platform() {
    let mut vault = vault();
    let bea = vault.let_in("Bea", Some(home()));
    let _: Choice = vault.done_by(Some(bea.key), verbs::CHOOSE, &Choice { platform: Name::new("platform-a") }, home());
    let page: Id = vault.done_by(Some(bea.key), library::verbs::ADD_PAGE, &PageArgs { text: "the owl said zebra-quartz".into() }, home());
    let held = vault.call_as(&bea.key, verbs::SEND_PAGE, &page, home());
    assert!(matches!(held, CallAnswer::Held { .. }), "the member's act is held with its filler: {held:?}");
    let redaction = Redaction { key: record_key(RecordId(page)), text: "taken back".into() };
    let redacted = vault.owner_frame(REDACT, ActInput { place: Some(home()), args: postcard::to_allocvec(&redaction).expect("plain data"), ..ActInput::default() }, home());
    vault.done_or_confirmed(redacted, &REDACT);
    let (after_the_yes, _) = vault.confirm_every_open_ask();
    let entry = Name::new("platform-a.encode");
    let ended: Vec<_> = after_the_yes.iter().filter(|receipt| receipt.verb == entry).map(|receipt| (receipt.end, receipt.word.as_ref().map(|word| word.as_str().to_string()))).collect();
    assert_eq!(ended, vec![(ReceiptEnd::Dropped, Some("gate.envelope_changed".to_string()))], "the held fill ends once, dropped, and is not applied");
    assert!(vault.rows_of::<u64>(&table_encoded("platform-a")).is_empty(), "the platform was not reached");
    assert!(!vault.tables_holding(b"zebra-quartz").iter().any(|table| table.starts_with("gate.held")), "and the held act's kept request is gone");
}

/// A rooted vault whose member's platform is a relay: Bea's send of a page is filled by the relay's entry, BOUND to
/// the page, which hands the text on to a second platform (its entry a send, held for the Owner) and waits on it.
/// The answer: the vault with the relay waiting and the inner fill held, each with the page's words, and the page.
fn relay_waits_on_a_held_send() -> (Vault, Id) {
    let (relay, relay_body) = filler("platform-a", Encodes::RelayingTo("platform-b"));
    let (last, last_body) = filler("platform-b", Encodes::Sending);
    let build = Build::default().with_pack(platforms::declaration(), platforms::body()).with_pack(relay.clone(), relay_body).with_pack(last.clone(), last_body).with_pack(library::declaration(), library::body());
    let mut vault = Vault::open(build);
    for declaration in [platforms::declaration(), relay, last, library::declaration()] {
        vault.install(&declaration);
    }
    let bea = vault.let_in("Bea", Some(home()));
    let _: Choice = vault.done_by(Some(bea.key), verbs::CHOOSE, &Choice { platform: Name::new("platform-a") }, home());
    let page: Id = vault.done_by(Some(bea.key), library::verbs::ADD_PAGE, &PageArgs { text: "the owl said zebra-quartz".into() }, home());
    let answer = vault.call_as(&bea.key, verbs::SEND_PAGE, &page, home());
    let kept = vault.tables_holding(b"zebra-quartz");
    vault.reopen();
    assert!(kept.iter().any(|table| table.starts_with("gate.waiting")) && kept.iter().any(|table| table.starts_with("gate.held")), "the relay waits and the fill it waits on is held, each with the words: {kept:?}; the member was answered {answer:?}");
    (vault, page)
}

/// The twin in what the Gate keeps of an act that WAITS. The member's platform is a relay: its entry, the fill
/// bound to the page, hands the text on to a second platform, whose entry is a send and is held; the relay waits
/// on it. Both rows hold the page's words: the relay's in `gate.waiting`, the held fill's in `gate.held`. After the
/// Owner's erase and the ticks no table holds them, no ask is open and no platform was reached.
#[test]
fn the_words_of_an_erased_page_leave_a_fill_that_waits_and_the_held_fill_it_waits_on() {
    let (mut vault, page) = relay_waits_on_a_held_send();
    vault.erase_confirmed(&record_key(RecordId(page)), home());
    vault.ticks_and_refusals(8);
    let kept = vault.tables_holding(b"zebra-quartz");
    vault.reopen();
    assert_eq!(kept, Vec::<String>::new(), "no table keeps the erased page's words");
    assert!(vault.open_asks().is_empty(), "and no ask is left open for a send of them");
    vault.confirm_every_open_ask();
    assert!(vault.rows_of::<u64>(&table_encoded("platform-b")).is_empty(), "no platform was reached");
}


/// The same relay with NO erase and so no sweep (the second reading of the run that bound a fill): the inner held
/// act was started under the relay's bound fill, so it carries the page as its own bound row. The Owner redacts
/// the page, then says yes to the ask of the inner send: it is not resumed, it ends dropped with the word of a
/// changed envelope, the second platform is never reached, and neither table of the Gate keeps the words.
#[test]
fn a_held_act_under_a_fill_that_waits_ends_at_the_owners_yes_once_the_page_was_redacted() {
    let (mut vault, page) = relay_waits_on_a_held_send();
    let redaction = Redaction { key: record_key(RecordId(page)), text: "taken back".into() };
    let redacted = vault.owner_frame(REDACT, ActInput { place: Some(home()), args: postcard::to_allocvec(&redaction).expect("plain data"), ..ActInput::default() }, home());
    vault.done_or_confirmed(redacted, &REDACT);
    let (after_the_yes, _) = vault.confirm_every_open_ask();
    vault.ticks_and_refusals(8);
    let inner = Name::new("platform-b.encode");
    let ended: Vec<_> = after_the_yes.iter().filter(|receipt| receipt.verb == inner).map(|receipt| (receipt.end, receipt.word.as_ref().map(|word| word.as_str().to_string()))).collect();
    assert_eq!(ended, vec![(ReceiptEnd::Dropped, Some("gate.envelope_changed".to_string()))], "the inner held act ends once, dropped, and is not applied");
    assert!(vault.rows_of::<u64>(&table_encoded("platform-b")).is_empty(), "the second platform was not reached with the redacted page's words");
    let kept: Vec<String> = vault.tables_holding(b"zebra-quartz").into_iter().filter(|table| table.starts_with("gate.held") || table.starts_with("gate.waiting")).collect();
    assert_eq!(kept, Vec::<String>::new(), "what the Gate kept of the two acts is gone");
}
