//! The mail pack in a real vault through the Gate: what every pack owes that gate G2's sentences do not already
//! say (`tests/gate_g2.rs` holds the install with no step by hand, the reopen, the second reader and the erase).
//! Here: with the pack's body switched off, the core alone still finds a message and erases it with every row
//! that depends on it; and the copy's own rules through a second and a third firing of the fetch job.

mod harness;

use core_pack_api::rows::memory::{RecordId, record_key};
use core_secret::broker::Placement;
use harness::*;

const HERONS: &str = "From: Bob <bob@example.org>\nTo: ann@example.com\nSubject: Heron count at the lake\nMessage-ID: <m1@example.org>\nDate: Tue, 01 Dec 2026 10:00:00 +0000\n\nWe counted fourteen herons at the north shore this morning.\n";
const INVOICE: &str = "From: carol@example.org\nTo: ann@example.com\nSubject: Invoice for the boat repair\nMessage-ID: <m2@example.org>\nDate: Tue, 01 Dec 2026 11:00:00 +0000\n\nThe keel repair comes to 300. Pay by Friday.\n";

fn with_mail() -> Vault {
    let mut vault = Vault::open(Mailbox::with(&[("m1", "INBOX", HERONS), ("m2", "INBOX", INVOICE)]));
    vault.install();
    vault.connect(Placement::BearerHeader, KEPT);
    vault.fetch();
    vault
}

/// What every pack owes: its records are Memory's, so with its body switched off the core's own search finds a
/// message, and the core's erase reaches the message and every row that depends on it.
#[test]
fn with_the_pack_switched_off_the_core_finds_a_message_and_its_erase_reaches_every_dependent_row() {
    let mut vault = with_mail();
    let message = vault.find("herons")[0].message.message;
    vault.switch_the_pack_off();
    assert_eq!(refused(vault.owner_answer(pack_mail::verbs::ACCOUNT_LIST, &(), home())).word.as_str(), "gate.no_such_verb", "switched off, the pack's verbs are gone");
    assert_eq!(vault.core_search("herons").len(), 1, "the core's own search finds the message");
    vault.erase(&record_key(RecordId(message)));
    assert!(vault.core_search("herons").is_empty(), "after the erase the core's search finds nothing");
    let holding = vault.tables_holding(b"fourteen herons");
    assert!(holding.is_empty(), "rows that still hold the erased message's words: {holding:?}");
    let naming: Vec<String> = vault.stored_rows().into_iter().filter(|(key, row)| key.table.as_str().starts_with("memory.") && row.kind.as_str() != "memory.erase_mark" && (holds(&key.key, &message.to_stored()) || holds(&row.body, &message.to_stored()))).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
    assert!(naming.is_empty(), "rows of Memory left of the erased message: {naming:?}");
}

/// The copy's rules over three firings (old `crates/oneiron/src/mail_pack/importer.rs`): a replay lands nothing
/// twice; a message missing from the service is not deleted here unless the change feed says so; an anchor the
/// service no longer keeps starts the copy again from a listing, and what landed stays once.
#[test]
fn a_replay_lands_nothing_twice_and_a_stale_anchor_starts_the_copy_again() {
    let mut vault = with_mail();
    let requests = vault.service.seen().len();
    vault.fetch();
    assert_eq!(vault.service.seen().len(), requests + 1, "with nothing new, one request: the change feed");
    assert_eq!((vault.find("herons").len(), vault.find("keel").len()), (1, 1));
    // The service forgets its history: the kept anchor is too old.
    vault.far.lock().expect("the mailbox").history_from = 1_000;
    vault.fetch();
    vault.far.lock().expect("the mailbox").history_from = 1;
    vault.fetch();
    vault.fetch();
    assert_eq!((vault.find("herons").len(), vault.find("keel").len()), (1, 1), "the copy started again and nothing landed twice");
    let gets = vault.service.seen().iter().filter(|seen| seen.path.contains("/messages/m")).count();
    assert_eq!(gets, 2, "a message that landed is not read from the service again");
}
