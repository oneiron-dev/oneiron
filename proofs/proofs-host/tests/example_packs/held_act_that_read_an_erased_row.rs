//! A held act that READ a row ends when that row is erased or redacted, whatever its body named (the packs' need
//! TAG-N8): the Gate's own record of what an act's view served travels with every act its body starts. So the
//! words of an erased row do not stay in what the Gate keeps of a held or waiting act, and the Owner's later yes
//! sends nothing. Through the base host in a rooted vault: install, call, the Owner's erase or redaction, ticks.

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

const WORDS: &[u8] = b"zebra-quartz";

/// A rooted vault whose member Bea chose `first` as her platform. `relay`: her platform hands the text on to a
/// second platform and waits on it; the platform that is reached last is a SEND, held for the Owner.
fn vault(relay: bool) -> (Vault, proofs_host::LetIn) {
    let (first, first_body) = filler("platform-a", if relay { Encodes::RelayingTo("platform-b") } else { Encodes::Sending });
    let (last, last_body) = filler("platform-b", Encodes::Sending);
    let build = Build::default().with_pack(platforms::declaration(), platforms::body()).with_pack(first.clone(), first_body).with_pack(last.clone(), last_body).with_pack(library::declaration(), library::body());
    let mut vault = Vault::open(build);
    for declaration in [platforms::declaration(), first, last, library::declaration()] {
        vault.install(&declaration);
    }
    let bea = vault.let_in("Bea", Some(home()));
    let _: Choice = vault.done_by(Some(bea.key), verbs::CHOOSE, &Choice { platform: Name::new("platform-a") }, home());
    (vault, bea)
}

/// Bea quotes a page: the body reads it and hands its words on with no envelope. The act that is held keeps them.
fn quote_held(vault: &mut Vault, bea: &proofs_host::LetIn, text: &str) -> Id {
    let page: Id = vault.done_by(Some(bea.key), library::verbs::ADD_PAGE, &PageArgs { text: text.into() }, home());
    let held = vault.call_as(&bea.key, verbs::QUOTE_PAGE, &page, home());
    assert!(matches!(held, CallAnswer::Held { .. }), "the member's act is held with its filler: {held:?}");
    page
}

fn redact(vault: &mut Vault, page: Id) {
    let redaction = Redaction { key: record_key(RecordId(page)), text: "taken back".into() };
    let redacted = vault.owner_frame(REDACT, ActInput { place: Some(home()), args: postcard::to_allocvec(&redaction).expect("plain data"), ..ActInput::default() }, home());
    vault.done_or_confirmed(redacted, &REDACT);
}

/// What the Gate keeps of held and waiting acts that holds the words.
fn kept_by_the_gate(vault: &mut Vault) -> Vec<String> {
    vault.tables_holding(WORDS).into_iter().filter(|table| table.starts_with("gate.held") || table.starts_with("gate.waiting")).collect()
}

/// The promise "an erase leaves no content anywhere", for a body that named no row: the held fill of a quoted page
/// keeps the page's words; the Owner erases the page; after the ticks no table holds them, the held fill ended
/// dropped, no ask is open and his yes to whatever asks reaches no platform. The other side: the held fill of a
/// page that STANDS is untouched by the erase of another page, and is sent after the yes, once.
#[test]
fn the_words_of_an_erased_page_leave_the_held_act_of_a_body_that_named_no_row() {
    let (mut vault, bea) = vault(false);
    let _stands = quote_held(&mut vault, &bea, "the heron stands");
    let page = quote_held(&mut vault, &bea, "the owl said zebra-quartz");
    assert!(vault.tables_holding(WORDS).iter().any(|table| table.starts_with("gate.held")), "the held fill keeps its request, the page's words");
    vault.reopen();
    vault.erase_confirmed(&record_key(RecordId(page)), home());
    vault.ticks_and_refusals(8);
    let kept = vault.tables_holding(WORDS);
    vault.reopen();
    assert_eq!(kept, Vec::<String>::new(), "no table keeps the erased page's words");
    assert_eq!(vault.open_asks().len(), 1, "the ask of the erased page's send is withdrawn; the one of the page that stands is open");
    vault.confirm_every_open_ask();
    assert_eq!(vault.rows_of::<u64>(&table_encoded("platform-a")), vec![1], "the platform was reached once, for the page that stands");
    let entry = Name::new("platform-a.encode");
    let receipts = rows_in_form::<Receipt>(&mut vault, &core_gate::kinds::TABLE_RECEIPT);
    let ends: Vec<(ReceiptEnd, Option<String>)> = receipts.iter().filter(|receipt| receipt.verb == entry && receipt.end != ReceiptEnd::Held).map(|receipt| (receipt.end, receipt.word.as_ref().map(|word| word.as_str().to_string()))).collect();
    assert_eq!(ends.iter().filter(|end| **end == (ReceiptEnd::Dropped, Some("gate.envelope_changed".to_string()))).count(), 1, "the held fill of the erased page ended once, dropped: {ends:?}");
    assert_eq!(ends.iter().filter(|(end, _)| *end == ReceiptEnd::Applied).count(), 1, "and the entry was applied for the page that stands alone: {ends:?}");
}

/// The fan-out's ruling REDACTION-SWEEP: the commit of a redaction owes the same sweep an erase does. The Owner
/// redacts the quoted page and answers NO ask: after the ticks the held fill is dropped, what the Gate kept of it
/// is gone and its ask is withdrawn; a yes to whatever still asks reaches no platform.
#[test]
fn a_redaction_of_a_page_ends_the_held_act_that_read_it_and_takes_its_kept_request_before_any_yes() {
    let (mut vault, bea) = vault(false);
    let page = quote_held(&mut vault, &bea, "the owl said zebra-quartz");
    redact(&mut vault, page);
    let (swept, _) = vault.ticks_and_refusals(8);
    let entry = Name::new("platform-a.encode");
    let ended: Vec<_> = swept.iter().filter(|receipt| receipt.verb == entry).map(|receipt| (receipt.end, receipt.word.as_ref().map(|word| word.as_str().to_string()))).collect();
    assert_eq!(ended, vec![(ReceiptEnd::Dropped, Some("gate.envelope_changed".to_string()))], "the held fill ends once, dropped, at the ticks after the redaction");
    assert_eq!(kept_by_the_gate(&mut vault), Vec::<String>::new(), "what the Gate kept of the held act is gone");
    vault.reopen();
    assert!(vault.open_asks().is_empty(), "the ask of the send is withdrawn");
    vault.confirm_every_open_ask();
    assert!(vault.rows_of::<u64>(&table_encoded("platform-a")).is_empty(), "the platform was not reached");
}

/// The twin at depth two, for an act that WAITS: Bea's platform is a relay that hands the quoted words on and
/// waits on the second platform's held send. Neither the relay's fill nor the send it waits on was bound to the
/// page by any body. After the Owner's erase and the ticks no table holds the words, no ask is open and no
/// platform was reached.
#[test]
fn the_words_of_an_erased_page_leave_a_waiting_act_and_the_held_act_two_calls_below_the_body_that_read_it() {
    let (mut vault, bea) = vault(true);
    let page: Id = vault.done_by(Some(bea.key), library::verbs::ADD_PAGE, &PageArgs { text: "the owl said zebra-quartz".into() }, home());
    let answer = vault.call_as(&bea.key, verbs::QUOTE_PAGE, &page, home());
    let kept = kept_by_the_gate(&mut vault);
    vault.reopen();
    assert!(kept.iter().any(|table| table.starts_with("gate.waiting")) && kept.iter().any(|table| table.starts_with("gate.held")), "the relay waits and the send it waits on is held, each with the words: {kept:?}; the member was answered {answer:?}");
    vault.erase_confirmed(&record_key(RecordId(page)), home());
    vault.ticks_and_refusals(8);
    let kept = vault.tables_holding(WORDS);
    vault.reopen();
    assert_eq!(kept, Vec::<String>::new(), "no table keeps the erased page's words");
    assert!(vault.open_asks().is_empty(), "and no ask is left open for a send of them");
    vault.confirm_every_open_ask();
    assert!(vault.rows_of::<u64>(&table_encoded("platform-b")).is_empty(), "no platform was reached");
}
