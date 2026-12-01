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

/// The pace of a copy is values in the cursor and keys, with no timer in the pack (the open pull requests 7782,
/// 7973 and 7974 of the old repository): a step whose share of the minute is spent stops cleanly, keeps what
/// landed, says until when the copy rests, and the next firing goes on from the same page.
#[test]
fn a_copy_whose_share_of_the_minute_is_spent_stops_cleanly_and_goes_on_at_the_next_firing() {
    use core_pack_api::decls::setting::Value;
    use pack_mail::forms::CursorRow;
    let mut vault = Vault::open(Mailbox::with(&[("m1", "INBOX", HERONS), ("m2", "INBOX", INVOICE)]));
    vault.install();
    // The profile costs 1 unit, the listing 5, a message 5: 12 units a minute let one message through.
    done(vault.set(None, pack_mail::keys::PACE_COPY_UNITS_A_MINUTE, Value::Int(12)), &pack_mail::keys::PACE_COPY_UNITS_A_MINUTE);
    vault.connect(Placement::BearerHeader, KEPT);
    vault.fetch();
    assert_eq!((vault.find("herons").len(), vault.find("keel").len()), (1, 0), "what fitted landed and is kept");
    let cursor = vault.rows_of::<CursorRow>(&pack_mail::kinds::TABLE_CURSOR).pop().expect("the account's cursor");
    assert!(cursor.rests_until.is_some() && !cursor.listed && cursor.minute_units == 11, "the copy rests until its window reopens, on the same page: {cursor:?}");
    vault.reopen();
    vault.fetch();
    assert_eq!((vault.find("herons").len(), vault.find("keel").len()), (1, 1), "the next firing lands the rest");
    assert_eq!(vault.service.seen().iter().filter(|seen| seen.path.contains("/messages/m1")).count(), 1, "and reads nothing twice");
}

/// Keep-on-delete and forget (old `crates/oneiron/src/mail_pack/provider_delete.rs`; the open pull request 7672):
/// when the service deletes a message whose copy the vault keeps, mail writes the labelled state of that copy in
/// the commit that learns it, a change another pack can hear, and judges nothing from it; the copy is kept. With
/// `mail.copy.forget_when_service_deletes` on, the copy leaves the reads as well, by Memory's own move.
#[test]
fn a_copy_whose_message_the_service_deleted_is_kept_and_labelled_or_forgotten_when_the_key_says_so() {
    use core_pack_api::decls::setting::Value;
    use pack_mail::forms::{CopyState, MessageStateRow};
    let mut vault = with_mail();
    vault.far.lock().expect("the mailbox").deletes("m1");
    vault.fetch();
    assert_eq!(vault.find("herons").len(), 1, "the copy is kept");
    let states = vault.rows_of::<MessageStateRow>(&pack_mail::kinds::TABLE_MESSAGE_STATE);
    assert_eq!(states.iter().filter(|state| state.state == CopyState::DeletedAtService).count(), 1, "and its state row says the service deleted it: {states:?}");
    vault.reopen();
    done(vault.set(None, pack_mail::keys::COPY_FORGET_WHEN_SERVICE_DELETES, Value::Bool(true)), &pack_mail::keys::COPY_FORGET_WHEN_SERVICE_DELETES);
    vault.far.lock().expect("the mailbox").deletes("m2");
    vault.fetch();
    assert!(vault.find("keel").is_empty(), "with the key on, the copy is forgotten with its message");
    assert_eq!(vault.find("herons").len(), 1, "a copy labelled before the key was on stays");
}

/// The import of a mail archive (old `crates/oneiron/src/mail_pack/mbox_import.rs`, `mbox.rs`): a message with an
/// escaped From line is imported whole; a stretch handed in again lands nothing twice; a message the service
/// already gave is not landed a second time.
#[test]
fn an_archive_is_imported_whole_and_a_resumed_import_does_not_duplicate() {
    use pack_mail::forms::{ImportArgs, ImportOutput};
    let mut vault = with_mail();
    let letter = "From MAILER-DAEMON Tue Dec  1 09:00:00 2026\nFrom: dora@example.org\nTo: ann@example.com\nSubject: Letter from the ferry\nMessage-ID: <a1@example.org>\nDate: Mon, 30 Nov 2026 08:00:00 +0000\n\nThe crossing was calm.\n>From the deck we saw porpoises.\n\n";
    let again = format!("From MAILER-DAEMON Tue Dec  1 10:00:00 2026\n{HERONS}\n");
    let archive = format!("{letter}{again}").replace('\n', "\r\n").into_bytes();
    let args = ImportArgs { account: Vault::account(), archive: "takeout-2026.mbox".into(), from: 0, bytes: archive.clone() };
    let first: ImportOutput = vault.owner(pack_mail::verbs::ARCHIVE_IMPORT, &args, home());
    assert_eq!((first.landed, first.already_here, first.next), (1, 1, archive.len() as u64), "the letter lands; the message the service already gave does not land twice");
    let found = vault.find("porpoises");
    assert_eq!(found.len(), 1);
    assert!(found[0].message.text.contains("From the deck we saw porpoises") && !found[0].message.text.contains(">From"), "the escaped From line is restored: {:?}", found[0].message.text);
    let resumed: ImportOutput = vault.owner(pack_mail::verbs::ARCHIVE_IMPORT, &args, home());
    assert_eq!((resumed.landed, resumed.already_here), (0, 2), "a stretch handed in again lands nothing");
    assert_eq!((vault.find("porpoises").len(), vault.find("herons").len()), (1, 1));
}

/// Who a reply goes to and what it carries (old `crates/oneiron/src/mail_pack/reply_recipients.rs`,
/// `reply_mime.rs`, `channel_identity_provider/gmail/send.rs`): a draft that answers a message and names no
/// recipient goes to its sender; the send carries In-Reply-To and References and names the service's thread.
#[test]
fn a_reply_goes_to_the_sender_of_the_message_it_answers_in_its_thread() {
    use core_gate::types::CallAnswer;
    use pack_mail::forms::{DraftArgs, DraftOutput, OutgoingRef, DraftView};
    use core_pack_api::{Recipient, RecipientRole};
    let mut vault = with_mail();
    let answered = vault.find("herons")[0].message.message;
    let put: DraftOutput = vault.owner(pack_mail::verbs::DRAFT_PUT, &DraftArgs { outgoing: None, account: Vault::account(), recipients: Vec::new(), subject: "Re: Heron count at the lake".into(), text: "Fourteen, agreed.".into(), answers: Some(answered) }, home());
    let draft: DraftView = vault.owner(pack_mail::verbs::DRAFT_READ, &OutgoingRef { outgoing: put.outgoing }, home());
    assert_eq!(draft.recipients, [Recipient { role: RecipientRole::To, address: "bob@example.org".into() }]);
    // The Owner's own send goes with no ask (Check-in's shipped table: owner, never ask).
    assert!(matches!(vault.send(None, &draft), CallAnswer::Done { .. }));
    vault.ticks(6);
    let raw = String::from_utf8(vault.far.lock().expect("the mailbox").sent[0].clone()).expect("text");
    assert!(raw.contains("In-Reply-To: <m1@example.org>") && raw.contains("References: <m1@example.org>"), "{raw}");
    let sent = vault.service.seen().into_iter().find(|seen| seen.method == "POST").expect("the send");
    assert!(holds(&sent.body, br#""threadId":"tm1""#), "the send names the thread it answers");
}
