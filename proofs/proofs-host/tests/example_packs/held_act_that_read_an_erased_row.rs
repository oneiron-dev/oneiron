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

pub(super) const WORDS: &[u8] = b"zebra-quartz";

/// A rooted vault whose member Bea chose `platform-a`, whose entry is what `first` says: a SEND (held for the
/// Owner), a relay that hands the text on to `platform-b` (a send) and waits on it, or a read.
pub(super) fn vault(first: Encodes) -> (Vault, proofs_host::LetIn) {
    let (first, first_body) = filler("platform-a", first);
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
pub(super) fn quote_held(vault: &mut Vault, bea: &proofs_host::LetIn, text: &str) -> Id {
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
    let (mut vault, bea) = vault(Encodes::Sending);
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
    let (mut vault, bea) = vault(Encodes::Sending);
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
    let (mut vault, bea) = vault(Encodes::RelayingTo("platform-b"));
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

/// The audit's H14, what the Gate keeps of an act that is DONE: a write's answer is kept for a repeat of its call
/// (`gate.call`). Bea's quote of a page is done at once (her platform's entry is a read) and answers with the
/// words it quoted. The Owner erases the page: after the ticks no table holds the words, and the row of the call
/// is still there, so a repeat starts no second act.
#[test]
fn the_kept_answer_of_a_write_that_read_an_erased_page_leaves_with_the_erase() {
    let (mut vault, bea) = vault(Encodes::Reading);
    let page: Id = vault.done_by(Some(bea.key), library::verbs::ADD_PAGE, &PageArgs { text: "the owl said zebra-quartz".into() }, home());
    let done = vault.call_as(&bea.key, verbs::QUOTE_PAGE, &page, home());
    assert!(matches!(done, CallAnswer::Done { .. }), "the quote is done at once: {done:?}");
    assert!(vault.tables_holding(WORDS).iter().any(|table| table.starts_with("gate.call")), "the answer kept for a repeat holds the page's words");
    vault.reopen();
    let calls_before = vault.stored_rows().into_iter().filter(|(key, _)| key.table == core_gate::kinds::TABLE_CALL).count();
    vault.reopen();
    vault.erase_confirmed(&record_key(RecordId(page)), home());
    vault.ticks_and_refusals(8);
    let kept = vault.tables_holding(WORDS);
    let calls_after = vault.stored_rows().into_iter().filter(|(key, _)| key.table == core_gate::kinds::TABLE_CALL).count();
    vault.reopen();
    assert_eq!(kept, Vec::<String>::new(), "no table keeps the erased page's words");
    assert!(calls_after >= calls_before, "the keys of the calls stay: only the kept answer left");
}

/// The fan-out's ruling REDACTION-SWEEP, for what the Gate keeps of an act that is DONE: "the same sweep an erase
/// does". Bea's quote of a page is done at once and its answer, kept for a repeat, holds the page's words. The
/// Owner redacts the page: after the ticks no row of the Gate's holds the words the redaction took out, and the
/// row of the call is still there, so a repeat starts no second act.
#[test]
fn the_kept_answer_of_a_write_that_read_a_page_leaves_with_its_redaction() {
    let (mut vault, bea) = vault(Encodes::Reading);
    let page: Id = vault.done_by(Some(bea.key), library::verbs::ADD_PAGE, &PageArgs { text: "the owl said zebra-quartz".into() }, home());
    let done = vault.call_as(&bea.key, verbs::QUOTE_PAGE, &page, home());
    assert!(matches!(done, CallAnswer::Done { .. }), "the quote is done at once: {done:?}");
    let of_the_gate = |vault: &mut Vault| -> Vec<String> { vault.tables_holding(WORDS).into_iter().filter(|table| table.starts_with("gate.")).collect() };
    assert!(of_the_gate(&mut vault).iter().any(|table| table.starts_with("gate.call")), "the answer kept for a repeat holds the page's words");
    let calls_before = vault.stored_rows().into_iter().filter(|(key, _)| key.table == core_gate::kinds::TABLE_CALL).count();
    vault.reopen();
    redact(&mut vault, page);
    let (_, refused) = vault.ticks_and_refusals(8);
    assert!(refused.is_empty(), "the sweep the redaction owed landed and was cleared: {refused:?}");
    let kept = of_the_gate(&mut vault);
    let calls_after = vault.stored_rows().into_iter().filter(|(key, _)| key.table == core_gate::kinds::TABLE_CALL).count();
    vault.reopen();
    assert_eq!(kept, Vec::<String>::new(), "no row of the Gate's keeps the words the redaction took out");
    assert!(calls_after >= calls_before, "the keys of the calls stay: only the kept answer left");
}

/// An answer that is not kept is handed once to the act that waited (the packs' need SUM-HELD-UNKEPT), and an erase
/// reaches that hand-over too. Bea's quote of a page waits on a send whose verb keeps no answer. The Owner says yes
/// to the send and erases the page before the next tick. After the ticks no table holds the page's words: not the
/// row of the act that waited, which carried the send's answer for its one hand-over, and no other; and the quote
/// was not applied.
#[test]
fn an_erase_between_the_yes_and_the_hand_over_of_an_answer_that_is_not_kept_leaves_no_word_of_it() {
    let (mut vault, bea) = vault(Encodes::SendingUnkept);
    let page: Id = vault.done_by(Some(bea.key), library::verbs::ADD_PAGE, &PageArgs { text: "the owl said zebra-quartz".into() }, home());
    let held = vault.call_as(&bea.key, verbs::QUOTE_PAGE, &page, home());
    assert!(matches!(held, CallAnswer::Held { .. }), "the member's act waits on the held send: {held:?}");
    vault.answer_the_one_open_ask();
    vault.erase_confirmed(&record_key(RecordId(page)), home());
    let (receipts, _) = vault.ticks_and_refusals(8);
    let kept = vault.tables_holding(WORDS);
    vault.reopen();
    assert_eq!(kept, Vec::<String>::new(), "no table keeps the erased page's words, the handed answer among them");
    assert!(receipts.iter().all(|receipt| receipt.verb != verbs::QUOTE_PAGE || receipt.end != ReceiptEnd::Applied), "the quote of the erased page was not applied: {receipts:?}");
    assert!(vault.open_asks().is_empty(), "and nothing asks");
}

/// The hand-over itself, with no erase: after the Owner's yes the send runs once, and the quote that waited is
/// handed its answer and lands, once. No row of the Gate's keeps the answer after it.
#[test]
fn an_answer_that_is_not_kept_is_handed_once_to_the_quote_that_waited_on_its_held_send() {
    let (mut vault, bea) = vault(Encodes::SendingUnkept);
    let page: Id = vault.done_by(Some(bea.key), library::verbs::ADD_PAGE, &PageArgs { text: "the heron stands".into() }, home());
    let held = vault.call_as(&bea.key, verbs::QUOTE_PAGE, &page, home());
    assert!(matches!(held, CallAnswer::Held { .. }), "the member's act waits on the held send: {held:?}");
    let receipts = vault.confirm_the_one_open_ask();
    assert_eq!(receipts.iter().filter(|receipt| receipt.verb == verbs::QUOTE_PAGE && receipt.end == ReceiptEnd::Applied).count(), 1, "the quote that waited is handed the answer and lands once: {receipts:?}");
    assert_eq!(vault.rows_of::<u64>(&table_encoded("platform-a")), vec![1], "the platform was reached once");
    let by_the_gate: Vec<String> = vault.tables_holding(b"platform-a:the heron stands").into_iter().filter(|table| table.starts_with("gate.")).collect();
    assert_eq!(by_the_gate, Vec::<String>::new(), "the send's answer (the frame) is on no row of the Gate's after the hand-over");
}
