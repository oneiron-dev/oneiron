//! The mail pack in a real vault through the Gate: what every pack owes that gate G2's sentences do not already
//! say (`tests/mail/gate_g2.rs` holds the install with no step by hand, the reopen, the second reader and the erase).
//! Here: with the pack's body switched off, the core alone still finds a message and erases it with every row
//! that depends on it; and the copy's own rules through a second and a third firing of the fetch job.


use core_pack_api::rows::memory::{RecordId, record_key};
use core_secret::broker::Placement;
use crate::harness::*;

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
    let asked: Vec<String> = vault.service.seen()[requests..].iter().map(|seen| seen.path.split('?').next().unwrap_or_default().rsplit('/').next().unwrap_or_default().to_string()).collect();
    assert_eq!(asked, ["profile", "history"], "with nothing new, two requests: the mailbox check, then the change feed");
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
    // The profile costs 1 unit, the listing 5, a whole message 60: 70 units a minute let one message through.
    done(vault.set(None, pack_mail::keys::PACE_COPY_UNITS_A_MINUTE, Value::Int(70)), &pack_mail::keys::PACE_COPY_UNITS_A_MINUTE);
    vault.connect(Placement::BearerHeader, KEPT);
    vault.fetch();
    assert_eq!((vault.find("herons").len(), vault.find("keel").len()), (1, 0), "what fitted landed and is kept");
    let cursor = vault.rows_of::<CursorRow>(&pack_mail::kinds::TABLE_CURSOR).pop().expect("the account's cursor");
    assert!(cursor.rests_until.is_some() && !cursor.listed && cursor.minute_units == 66, "the copy rests until its window reopens, on the same page: {cursor:?}");
    vault.reopen();
    // The estimate of the copy's time (the old pull request 7973): the mailbox holds 2, 1 landed, 60 units a
    // message at 70 units a minute.
    let accounts: Vec<pack_mail::forms::AccountSeen> = vault.owner(pack_mail::verbs::ACCOUNT_LIST, &(), home());
    assert_eq!((accounts[0].landed, accounts[0].copy_minutes_left), (1, Some(1)));
    vault.fetch();
    assert_eq!((vault.find("herons").len(), vault.find("keel").len()), (1, 1), "the next firing lands the rest");
    let accounts: Vec<pack_mail::forms::AccountSeen> = vault.owner(pack_mail::verbs::ACCOUNT_LIST, &(), home());
    assert_eq!((accounts[0].landed, accounts[0].copy_minutes_left), (2, Some(0)), "the listing is done: nothing is left to copy");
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
    // A delete is one-way: the pack's own act of it is held for the Owner's word, and the job does not wait.
    let asks = vault.open_asks();
    assert_eq!(asks.iter().map(|ask| ask.class.as_str()).collect::<Vec<_>>(), ["checkin.class.delete_items"], "the Owner is asked once for the delete");
    assert_eq!(vault.find("keel").len(), 1, "until he says, the copy stays, labelled");
    let states = vault.rows_of::<MessageStateRow>(&pack_mail::kinds::TABLE_MESSAGE_STATE);
    assert_eq!(states.iter().filter(|state| state.state == CopyState::ForgetAsked).count(), 1, "and its state row says the delete is asked: {states:?}");
    vault.reopen();
    let receipts = vault.confirm_the_one_open_ask();
    assert!(receipts.iter().any(|r| r.verb.as_str() == "memory.delete" && r.end == core_gate::types::ReceiptEnd::Applied), "his word lets Memory's own delete run: {receipts:?}");
    assert!(vault.find("keel").is_empty(), "the copy is forgotten with its message");
    assert_eq!(vault.find("herons").len(), 1, "a copy labelled before the key was on stays");
}

/// The rest after "too many requests" (the open pull request 7782 of the old repository): the copy stops where it
/// is, keeps what landed, rests for `mail.pace.rest_after_rate_limit_ms` (60 s) as a moment in its cursor, and the
/// next firing goes on.
#[test]
fn a_copy_the_service_answers_too_many_requests_rests_and_goes_on() {
    use pack_mail::forms::CursorRow;
    let mut vault = Vault::open(Mailbox::with(&[("m1", "INBOX", HERONS), ("m2", "INBOX", INVOICE)]));
    vault.install();
    vault.connect(Placement::BearerHeader, KEPT);
    // The profile and the listing are answered, the first message is, the second meets the limit.
    vault.fetch();
    vault.far.lock().expect("the mailbox").arrives("m3", "INBOX", &HERONS.replace("fourteen herons", "sixteen swans").replace("m1@", "m3@"));
    vault.far.lock().expect("the mailbox").rate_limited = 1;
    let before = vault.now();
    vault.fetch();
    assert!(vault.find("sixteen").is_empty(), "the limited step lands nothing more");
    let cursor = vault.rows_of::<CursorRow>(&pack_mail::kinds::TABLE_CURSOR).pop().expect("the account's cursor");
    let rests = cursor.rests_until.expect("the copy rests").0;
    assert!(rests > before && rests - before <= 300_000 + 60_000 + 5_000, "it rests about 60 s from the limited step: {cursor:?}");
    vault.reopen();
    vault.fetch();
    assert_eq!((vault.find("sixteen").len(), vault.find("fourteen").len()), (1, 1), "the next firing goes on, and what landed stayed");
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
    assert_eq!(vault.tables_holding(b"porpoises"), ["memory.record (mail.message)"], "the archive's bytes, handed in as the import's arguments, are kept in no row but the message's record");
}

/// A message of an archive that is larger than the bound of `mail.import.bounds` does not land as an empty
/// message and is not passed over in silence: the import's answer counts it as too large, and the Setting names
/// the bound that would let it in.
#[test]
fn a_message_of_an_archive_past_the_size_bound_is_counted_as_too_large_and_does_not_land() {
    use core_pack_api::decls::setting::Value;
    use pack_mail::forms::{ImportArgs, ImportOutput};
    let mut vault = with_mail();
    let bounds = Value::Map([("message".to_string(), Value::Int(120)), ("line".to_string(), Value::Int(1_048_576))].into());
    done(vault.set(None, pack_mail::keys::IMPORT_BOUNDS, bounds), &pack_mail::keys::IMPORT_BOUNDS);
    let long = format!("From MAILER-DAEMON Tue Dec  1 09:00:00 2026\nFrom: dora@example.org\nSubject: The long letter\nMessage-ID: <b1@example.org>\n\n{}\n\n", "Cormorants on every post. ".repeat(20));
    let short = "From MAILER-DAEMON Tue Dec  1 09:30:00 2026\nFrom: dora@example.org\nSubject: Short\nMessage-ID: <b2@example.org>\n\nOne gannet.\n\n";
    let args = ImportArgs { account: Vault::account(), archive: "takeout-2026.mbox".into(), from: 0, bytes: format!("{long}{short}").into_bytes() };
    let out: ImportOutput = vault.owner(pack_mail::verbs::ARCHIVE_IMPORT, &args, home());
    assert_eq!((out.landed, out.already_here, out.too_large, out.unreadable), (1, 0, 1, 0));
    assert_eq!((vault.find("gannet").len(), vault.find("cormorants").len()), (1, 0));
    assert!(vault.find("letter").is_empty(), "nothing of the large message lands, not its subject as an empty message");
}

/// A message of an archive that does not read as mail (it has no header field) lands nothing and is not passed
/// over in silence: the import's answer counts it as unreadable, apart from what the vault already holds.
#[test]
fn a_message_of_an_archive_that_does_not_read_as_mail_is_counted_as_unreadable() {
    use pack_mail::forms::{ImportArgs, ImportOutput};
    let mut vault = with_mail();
    let no_mail = "From MAILER-DAEMON Tue Dec  1 09:00:00 2026\n\nNo header field, only words about a skua.\n\n";
    let short = "From MAILER-DAEMON Tue Dec  1 09:30:00 2026\nFrom: dora@example.org\nSubject: Short\nMessage-ID: <c2@example.org>\n\nOne gannet.\n\n";
    let args = ImportArgs { account: Vault::account(), archive: "takeout-2026.mbox".into(), from: 0, bytes: format!("{no_mail}{short}").into_bytes() };
    let out: ImportOutput = vault.owner(pack_mail::verbs::ARCHIVE_IMPORT, &args, home());
    assert_eq!((out.landed, out.already_here, out.too_large, out.unreadable), (1, 0, 0, 1));
    assert_eq!((vault.find("gannet").len(), vault.find("skua").len()), (1, 0), "nothing of the unreadable message lands");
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
    let reply = vault.sent(0);
    assert_eq!((reply.in_reply_to, reply.references), (vec!["m1@example.org".to_string()], vec!["m1@example.org".to_string()]));
    let sent = vault.service.seen().into_iter().find(|seen| seen.method == "POST").expect("the send");
    assert!(holds(&sent.body, br#""threadId":"tm1""#), "the send names the thread it answers");
}

/// A draft of the Owner's to Bob whose send is journalled, on a vault whose requests give up after a second and
/// a half; the far side treats the next request (the send) as `lost` says.
fn a_send_whose_answer_never_arrives(lost: proofs_outside_service::Mode) -> (Vault, pack_mail::forms::DraftView) {
    let mut vault = with_mail();
    // One deadline bounds the send, which is meant to run out, and the look-up, which is answered.
    vault.deadline = std::time::Duration::from_millis(1_500);
    vault.reopen();
    let draft = vault.draft(None, None, "bob@example.org", "Sunday", "Until Sunday.");
    assert!(matches!(vault.send(None, &draft), core_gate::types::CallAnswer::Done { .. }), "the Owner's own send is journalled");
    vault.service.set_for_next(lost);
    (vault, draft)
}

/// The look-ups the far side saw: each query of a search of the sent mail by Message-ID.
fn look_ups_seen(vault: &Vault) -> Vec<String> {
    vault.service.seen().iter().filter(|seen| seen.method == "GET" && seen.path.contains("labelIds=SENT")).map(|seen| seen.path.clone()).collect()
}

/// "An unknown outcome is looked up, never sent again by the pack": the far side takes the send and its answer is
/// lost on the way. The Gate asks the far side the pack's own question (the search of the sent mail by the
/// Message-ID the send carried, as the old wire asked it), the far side answers as Gmail does (200 with the
/// message), the pack reads "taken", and the outgoing row settles once from what was found: one message at the far
/// side and NO second request to the send's route. The same after a close and a reopen.
#[test]
fn a_send_whose_answer_is_lost_is_looked_up_and_settles_once() {
    use pack_mail::forms::{OutgoingRow, OutgoingState};
    let (mut vault, draft) = a_send_whose_answer_never_arrives(proofs_outside_service::Mode::AnswerTooLate);
    vault.ticks(6);
    assert_eq!((vault.far.lock().expect("the mailbox").sent.len(), vault.sends_seen()), (1, 1), "one send; the look-up is a read");
    let row = vault.rows_of::<OutgoingRow>(&pack_mail::kinds::TABLE_OUTGOING).remove(0);
    assert_eq!((row.state, row.provider_id.as_deref(), row.provider_thread.as_deref()), (OutgoingState::Sent, Some("sent1"), Some("tsent1")), "settled from what the look-up found");
    let asked = look_ups_seen(&vault);
    let message_id = row.message_id.expect("the send's Message-ID").replace('@', "%40");
    assert!(asked.len() == 1 && asked[0].contains(&format!("q=rfc822msgid%3A{message_id}")) && asked[0].contains("maxResults=1"), "one search of the sent mail by the Message-ID the send carried: {asked:?}");
    vault.reopen();
    vault.ticks(4);
    let state = vault.read_draft(draft.outgoing).state;
    assert_eq!((vault.far.lock().expect("the mailbox").sent.len(), vault.sends_seen(), state), (1, 1, OutgoingState::Sent), "and nothing is sent after a reopen");
}

/// The door of that look-up: a miss is no proof. The far side took the send, its answer was lost, and its search of
/// the sent mail answers as Gmail does for a Message-ID it does not find, 200 with no list (a search reads an
/// index, which can be behind the mailbox). The pack reads "cannot tell", never "not there": there is NO second
/// request to the send's route, the outgoing row is not recorded as sent, and the Owner has one ask. The same after
/// a close and a reopen.
#[test]
fn a_send_whose_look_up_finds_nothing_is_not_recorded_as_sent() {
    use pack_mail::forms::OutgoingState;
    let (mut vault, draft) = a_send_whose_answer_never_arrives(proofs_outside_service::Mode::AnswerTooLate);
    vault.far.lock().expect("the mailbox").sent_search_finds_nothing = true;
    vault.ticks_and_refusals(6);
    assert_eq!((vault.sends_seen(), look_ups_seen(&vault).len(), vault.far.lock().expect("the mailbox").sent.len()), (1, 1, 1), "the far side took the one send; a look-up that finds nothing sends nothing again");
    let waiting = vault.read_draft(draft.outgoing);
    assert_eq!((waiting.state, waiting.provider_id), (OutgoingState::Sending, None), "200 with no list is not the send's answer");
    assert_eq!(vault.open_asks().len(), 1, "the Owner is asked what became of the send");
    vault.reopen();
    vault.ticks_and_refusals(4);
    assert_eq!((vault.sends_seen(), vault.far.lock().expect("the mailbox").sent.len()), (1, 1), "and nothing is sent after a reopen");
    assert_eq!((vault.read_draft(draft.outgoing).state, vault.open_asks().len()), (OutgoingState::Sending, 1), "the send still waits and the Owner still has the one ask");
}

/// The third answer a look-up can get: the far side took the send, its answer was lost, and its search of the
/// sent mail is out of service (503). Nobody can tell: the send is not recorded as sent and not sent again; the
/// Owner is asked what became of it.
#[test]
fn a_send_whose_look_up_cannot_tell_is_neither_recorded_as_sent_nor_sent_again() {
    use pack_mail::forms::OutgoingState;
    let (mut vault, draft) = a_send_whose_answer_never_arrives(proofs_outside_service::Mode::AnswerTooLate);
    vault.far.lock().expect("the mailbox").sent_search_unavailable = true;
    vault.ticks_and_refusals(6);
    assert_eq!((vault.sends_seen(), look_ups_seen(&vault).len()), (1, 1), "one send, one look-up, no second send");
    assert_eq!(vault.read_draft(draft.outgoing).state, OutgoingState::Sending, "an answer that does not say is not the send's answer");
    assert_eq!(vault.open_asks().len(), 1, "the Owner is asked about the send nobody can tell of");
    vault.reopen();
    vault.ticks_and_refusals(4);
    assert_eq!(vault.sends_seen(), 1, "and nothing is sent after a reopen");
}

/// Who may use mail is the role table's word, and mail's presets are rows of it: a person let in with no role
/// is refused; a member, given the role and no power by name, holds what mail's preset for a member lists and
/// nothing an admin's preset adds.
#[test]
fn a_person_with_no_role_is_refused_and_a_member_holds_what_mails_preset_gives() {
    use pack_mail::forms::{AccountSeen, ConnectArgs};
    let mut vault = with_mail();
    let gus = vault.let_in("Gus", None);
    let none = refused(vault.call_as(&gus, pack_mail::verbs::ACCOUNT_LIST, &(), home()));
    assert_eq!(none.word, core_grant::words::MISSING_POWER, "no role, no power of mail's: {}", none.why);
    let mia = vault.let_in("Mia", Some(home()));
    let seen: Vec<AccountSeen> = vault.done_by(Some(mia), pack_mail::verbs::ACCOUNT_LIST, &(), home());
    assert_eq!(seen.len(), 1, "a member lists the accounts of her place by the preset alone");
    let connect = ConnectArgs { service: pack_mail::SERVICE_GMAIL, address: "mia@example.com".into(), login: seen[0].account };
    assert_eq!(refused(vault.call_as(&mia, pack_mail::verbs::ACCOUNT_CONNECT, &connect, home())).word, core_grant::words::MISSING_POWER, "connecting an account is the admin's preset");
}

/// "Sent" is written only when the answer proves it: a success of the far side that names no message (no
/// provider answers a send so; a broken one might) settles the outgoing row as not confirmed, with its word, and
/// the pack does not send it again.
#[test]
fn a_send_answered_with_a_success_that_names_no_message_settles_as_not_confirmed() {
    use core_gate::types::CallAnswer;
    use pack_mail::forms::{OutgoingRow, OutgoingState};
    let mut vault = with_mail();
    vault.far.lock().expect("the mailbox").names_no_sent_message = true;
    let draft = vault.draft(None, None, "bob@example.org", "Sunday", "Until Sunday.");
    assert!(matches!(vault.send(None, &draft), CallAnswer::Done { .. }));
    vault.ticks(6);
    let row = vault.rows_of::<OutgoingRow>(&pack_mail::kinds::TABLE_OUTGOING).remove(0);
    assert_eq!((row.state, row.provider_id, row.failed_with), (OutgoingState::NotConfirmed, None, Some(pack_mail::words::SENT_NOT_PROVED)));
    vault.reopen();
    vault.ticks(4);
    assert_eq!(vault.sends_seen(), 1, "a send nobody could confirm is not sent again by the pack");
}

/// The first request body the far side saw on the send's route: the JSON whose `raw` is the message.
fn raw_of_the_first_send(vault: &Vault) -> String {
    let seen = vault.service.seen().into_iter().find(|seen| seen.method == "POST").expect("a send was asked for");
    serde_json::from_slice::<serde_json::Value>(&seen.body).expect("JSON")["raw"].as_str().expect("the message").to_string()
}

/// An erase of a draft's record reaches its send. The send is journalled and has not left (its request was lost
/// and the look-up found nothing, so nobody can tell and the Owner is asked), and the Owner keeps what was sent, so
/// the intent holds the message's bytes. He erases the draft's record alone, and then answers the ask with "send
/// again". The send is bound to that record: nothing leaves after the erase, and no row holds the words or the
/// bytes of the message.
#[test]
fn an_erase_of_a_drafts_record_stops_a_send_that_has_not_left_and_drops_what_was_kept() {
    use core_gate::types::CallAnswer;
    use pack_mail::forms::{OutgoingRow, OutgoingState};
    use proofs_outside_service::Mode;
    let mut vault = with_mail();
    vault.deadline = std::time::Duration::from_millis(400);
    vault.reopen();
    vault.keep_what_was_sent();
    let draft = vault.draft(None, None, "bob@example.org", "Sunday", "Until Sunday at the weir.");
    assert!(matches!(vault.send(None, &draft), CallAnswer::Done { .. }), "the Owner's own send is journalled");
    vault.service.set_for_next(Mode::NeverAnswer);
    vault.tick_after(1_000);
    assert_eq!((vault.sends_seen(), vault.far.lock().expect("the mailbox").sent.len()), (1, 0), "the request was lost; nothing was taken");
    let raw = raw_of_the_first_send(&vault);
    assert_eq!(vault.tables_holding(raw.as_bytes()), ["gate.intent (gate.intent)"], "the check below can see the message's bytes in the send's intent");
    assert_eq!(vault.tables_holding(b"Until Sunday at the weir"), ["memory.record (mail.draft)"]);
    vault.reopen();
    vault.ticks_and_refusals(2);
    assert_eq!(vault.open_asks().len(), 1, "a look-up that finds nothing cannot tell: the Owner is asked about the send");
    vault.erase_confirmed(&record_key(RecordId(draft.draft)));
    vault.ticks_and_refusals(6);
    // The erase is taken on; the ask about the send is the one still open, and the Owner says "send again".
    vault.service.set_for_next(Mode::Answer);
    vault.answer_the_one_open_ask();
    vault.ticks_and_refusals(6);
    assert_eq!((vault.sends_seen(), vault.far.lock().expect("the mailbox").sent.len()), (1, 0), "nothing leaves after the erase of the draft's record");
    for content in [b"Until Sunday at the weir".as_slice(), raw.as_bytes()] {
        let holding = vault.tables_holding(content);
        assert!(holding.is_empty(), "rows that still hold erased content: {holding:?}");
    }
    let row = vault.rows_of::<OutgoingRow>(&pack_mail::kinds::TABLE_OUTGOING).remove(0);
    assert_eq!((row.state, row.failed_with), (OutgoingState::Failed, Some(core_gate::effect::words::ENVELOPE_CHANGED)), "mail hears that the send did not leave");
}

/// The same erase while the send is held for the Owner's word: he erases the draft's record, then confirms the
/// send all the same. Nothing leaves and no row holds the words.
#[test]
fn an_erase_of_a_drafts_record_while_its_send_is_held_lets_nothing_leave() {
    use core_gate::types::CallAnswer;
    let mut vault = with_mail();
    let mia = vault.let_in("Mia", Some(home()));
    let draft = vault.draft(Some(mia), None, "bob@example.org", "Sunday", "Until Sunday at the weir.");
    assert!(matches!(vault.send(Some(mia), &draft), CallAnswer::Held { .. }), "a member's send asks");
    vault.erase_confirmed(&record_key(RecordId(draft.draft)));
    vault.ticks_and_refusals(8);
    if !vault.open_asks().is_empty() {
        vault.answer_the_one_open_ask();
    }
    vault.ticks_and_refusals(8);
    assert_eq!(vault.sends_seen(), 0, "the approval covered words that are gone: nothing leaves");
    let holding = vault.tables_holding(b"Until Sunday at the weir");
    assert!(holding.is_empty(), "rows that still hold erased content: {holding:?}");
}

/// What was approved includes the account as it was. A member's send waits for the Owner's word; meanwhile the
/// account is disconnected (the resumed send is refused, nothing leaves), or connected again with another login
/// (the resumed send is refused with the word that says so: the draft was approved to leave under the login the
/// account had).
#[test]
fn a_send_resumed_after_its_account_changed_is_refused() {
    use core_gate::types::CallAnswer;
    use pack_mail::forms::{AccountRef, AccountSeen};
    for (another_login, word) in [(false, pack_mail::words::NOT_CONNECTED), (true, pack_mail::words::ACCOUNT_CHANGED)] {
        let mut vault = with_mail();
        let mia = vault.let_in("Mia", Some(home()));
        let draft = vault.draft(Some(mia), None, "bob@example.org", "Sunday", "Until Sunday.");
        assert!(matches!(vault.send(Some(mia), &draft), CallAnswer::Held { .. }), "a member's send asks");
        let _: AccountSeen = vault.owner(pack_mail::verbs::ACCOUNT_DISCONNECT, &AccountRef { account: Vault::account() }, home());
        if another_login {
            vault.connect(Placement::BearerHeader, b"stand-in-token-0002");
        }
        vault.answer_the_one_open_ask();
        let (_, refused) = vault.ticks_and_refusals(8);
        assert!(refused.iter().any(|refusal| refusal.word == word), "the resumed send is refused with {word}: {refused:?}");
        assert_eq!(vault.sends_seen(), 0, "nothing leaves from an account that is not the approved one");
    }
}

/// What was approved includes the message a reply answers. The answered message is erased while the reply's send
/// waits for the Owner's word: the resumed send is refused with its word, and is not sent as a new thread without
/// the headers that tie it to what it answers.
#[test]
fn a_reply_resumed_after_the_message_it_answers_is_gone_is_refused() {
    use core_gate::types::CallAnswer;
    use pack_mail::forms::{DraftArgs, DraftOutput};
    let mut vault = with_mail();
    let mia = vault.let_in("Mia", Some(home()));
    let answered = vault.find("herons")[0].message.message;
    let put: DraftOutput = vault.done_by(Some(mia), pack_mail::verbs::DRAFT_PUT, &DraftArgs { outgoing: None, account: Vault::account(), recipients: Vec::new(), subject: "Re: Heron count at the lake".into(), text: "Fourteen, agreed.".into(), answers: Some(answered) }, home());
    let draft = vault.read_draft(put.outgoing);
    assert!(matches!(vault.send(Some(mia), &draft), CallAnswer::Held { .. }), "a member's send asks");
    vault.erase_confirmed(&record_key(RecordId(answered)));
    vault.ticks_and_refusals(8);
    vault.answer_the_one_open_ask();
    let (_, refused) = vault.ticks_and_refusals(8);
    assert!(refused.iter().any(|refusal| refusal.word == pack_mail::words::ANSWERED_MESSAGE_GONE), "{refused:?}");
    assert_eq!(vault.sends_seen(), 0, "the reply does not leave without the message it answers");
}

/// What stops a send that is journalled and has not left, beside the erase of its words: the Owner takes the
/// kept login back. The broker judges every use of a login when the request is about to leave, so nothing reaches
/// the service, and mail hears that the send failed. (A disconnect of the account does not stop such a send: it
/// was approved and journalled while the account was connected.)
#[test]
fn a_login_taken_back_between_the_journal_and_the_tick_stops_the_send() {
    use core_gate::types::CallAnswer;
    use pack_mail::forms::{OutgoingRow, OutgoingState};
    let mut vault = with_mail();
    let draft = vault.draft(None, None, "bob@example.org", "Sunday", "Until Sunday.");
    assert!(matches!(vault.send(None, &draft), CallAnswer::Done { .. }), "the Owner's own send is journalled");
    vault.take_the_login_back();
    vault.ticks_and_refusals(6);
    assert_eq!((vault.sends_seen(), vault.far.lock().expect("the mailbox").sent.len()), (0, 0), "nothing reaches the service");
    let row = vault.rows_of::<OutgoingRow>(&pack_mail::kinds::TABLE_OUTGOING).remove(0);
    assert!(row.state == OutgoingState::Failed && row.failed_with.is_some(), "mail hears that the send failed: {row:?}");
}

/// A send the far side refuses did not happen: mail hears "failed" with the Gate's word, the outgoing row says
/// so, and it is not sent again by itself. A new revision makes it a draft again; its send is a new act.
#[test]
fn a_send_the_service_refuses_settles_as_failed_and_is_sent_again_only_as_a_new_act() {
    use core_gate::types::CallAnswer;
    use pack_mail::forms::{OutgoingRow, OutgoingState};
    let mut vault = with_mail();
    vault.far.lock().expect("the mailbox").refuses_sends = true;
    let draft = vault.draft(None, None, "bob@example.org", "Sunday", "Until Sunday.");
    assert!(matches!(vault.send(None, &draft), CallAnswer::Done { .. }));
    vault.ticks_and_refusals(6);
    assert_eq!((vault.read_draft(draft.outgoing).state, vault.sends_seen()), (OutgoingState::Failed, 1));
    vault.ticks_and_refusals(4);
    assert_eq!(vault.sends_seen(), 1, "a failed send is not sent again by itself");
    let rows = vault.rows_of::<OutgoingRow>(&pack_mail::kinds::TABLE_OUTGOING);
    assert!(rows[0].failed_with.is_some(), "the row keeps the word the send failed with: {rows:?}");
    vault.reopen();
    vault.far.lock().expect("the mailbox").refuses_sends = false;
    let again = vault.draft(None, Some(draft.outgoing), "bob@example.org", "Sunday", "Until Sunday, then.");
    assert_eq!((again.revision, again.state), (2, OutgoingState::Drafted));
    assert!(matches!(vault.send(None, &again), CallAnswer::Done { .. }));
    vault.ticks(6);
    assert_eq!((vault.read_draft(draft.outgoing).state, vault.far.lock().expect("the mailbox").sent.len()), (OutgoingState::Sent, 1));
}

/// The cursor is committed with the changes it covers: a step that the service breaks in the middle of a page
/// lands nothing and moves no cursor, and the next firing lands the whole page once.
#[test]
fn a_step_interrupted_in_the_middle_of_a_page_lands_nothing_and_the_next_one_lands_the_page_once() {
    let mut vault = Vault::open(Mailbox::with(&[("m1", "INBOX", HERONS), ("m2", "INBOX", INVOICE)]));
    vault.install();
    vault.connect(Placement::BearerHeader, KEPT);
    vault.far.lock().expect("the mailbox").broken = Some("m2".to_string());
    vault.fetch();
    assert_eq!((vault.find("herons").len(), vault.find("keel").len()), (0, 0), "nothing of the broken step landed");
    let accounts: Vec<pack_mail::forms::AccountSeen> = vault.owner(pack_mail::verbs::ACCOUNT_LIST, &(), home());
    assert_eq!(accounts[0].refused_with, Some(pack_mail::words::SERVICE_ERROR), "the account's person sees the word its step was refused with: the far side answered 500, a server's error");
    let cursor = vault.rows_of::<pack_mail::forms::CursorRow>(&pack_mail::kinds::TABLE_CURSOR).pop().expect("the account's cursor");
    assert!(cursor.anchor.is_none() && !cursor.listed, "and the cursor did not move: {cursor:?}");
    vault.reopen();
    vault.far.lock().expect("the mailbox").broken = None;
    vault.fetch();
    assert_eq!((vault.find("herons").len(), vault.find("keel").len()), (1, 1), "the next firing lands the page");
    let accounts: Vec<pack_mail::forms::AccountSeen> = vault.owner(pack_mail::verbs::ACCOUNT_LIST, &(), home());
    assert_eq!(accounts[0].refused_with, None, "a step that went through clears the word");
}

/// The account's life and the copy policy: a disconnected account is not copied and is listed as such; connected
/// again it is copied on. With `mail.copy.keep` at "recent" the listing asks only for mail after the cut; at
/// "search_only" the job asks the service for nothing.
#[test]
fn a_disconnected_account_is_not_copied_and_the_copy_policy_cuts_what_is_asked_for() {
    use core_pack_api::decls::setting::Value;
    use pack_mail::forms::{AccountRef, AccountSeen};
    let mut vault = Vault::open(Mailbox::with(&[("m1", "INBOX", HERONS)]));
    vault.install();
    done(vault.set(None, pack_mail::keys::COPY_KEEP, Value::Text("search_only".into())), &pack_mail::keys::COPY_KEEP);
    let account = vault.connect(Placement::BearerHeader, KEPT);
    vault.fetch();
    assert!(vault.service.seen().is_empty(), "search only: the job asks the service for nothing");
    done(vault.set(None, pack_mail::keys::COPY_KEEP, Value::Text("recent".into())), &pack_mail::keys::COPY_KEEP);
    let off: AccountSeen = vault.owner(pack_mail::verbs::ACCOUNT_DISCONNECT, &AccountRef { account: account.account }, home());
    assert!(!off.connected);
    vault.fetch();
    assert!(vault.service.seen().is_empty(), "a disconnected account is not copied");
    let listed: Vec<AccountSeen> = vault.owner(pack_mail::verbs::ACCOUNT_LIST, &(), home());
    assert_eq!(listed, [off]);
    vault.connect(Placement::BearerHeader, KEPT);
    vault.fetch();
    let listing = vault.service.seen().into_iter().find(|seen| seen.path.starts_with("/gmail/v1/users/me/messages?")).expect("the listing");
    assert!(listing.path.contains("after"), "recent: the listing asks for mail after the cut: {}", listing.path);
    assert_eq!(vault.find("herons").len(), 1);
}

/// Landing does not merge distinct messages: two messages with one RFC Message-ID and different words are two
/// records; the same message twice is one.
#[test]
fn two_messages_with_one_message_id_and_different_words_stay_two() {
    let other = HERONS.replace("fourteen herons", "fifteen egrets");
    let mut vault = Vault::open(Mailbox::with(&[("m1", "INBOX", HERONS), ("m6", "INBOX", &other), ("m7", "INBOX", HERONS)]));
    vault.install();
    vault.connect(Placement::BearerHeader, KEPT);
    vault.fetch();
    // (The search folds words: "herons" also finds the subject's "Heron", so the counts are asked by the numbers.)
    assert_eq!((vault.find("fourteen").len(), vault.find("fifteen").len()), (1, 1), "the same message under two ids is one record; a different one is its own");
    assert_eq!(vault.service.seen().iter().filter(|seen| seen.path.contains("/messages/m")).count(), 3, "each was read once");
}

/// The attachment description: a message with an attached file is found with the file's name, type and length,
/// and no row holds a byte of the file; the description is a field of the message's record, so the erase of the
/// message leaves no row that names the file.
#[test]
fn an_attachment_lands_as_a_description_and_is_erased_with_its_message() {
    let mut vault = Vault::open(Mailbox::with(&[("m8", "INBOX", WITH_FILE)]));
    vault.install();
    vault.connect(Placement::BearerHeader, KEPT);
    vault.fetch();
    let found = vault.find("reedbed").remove(0).message;
    assert_eq!(found.attachments.iter().map(|a| (a.name.as_str(), a.content_type.as_str(), a.len)).collect::<Vec<_>>(), [("survey.pdf", "application/pdf", 23)], "{:?}", found.attachments);
    assert!(vault.tables_holding(b"stand-in bytes").is_empty() && vault.tables_holding(b"JVBERi0xLjQgc3RhbmQtaW4gYnl0ZXM").is_empty(), "no row holds the file's bytes");
    assert_eq!(vault.tables_holding(b"survey.pdf"), ["memory.record (mail.message)"], "the file is named in the message's record alone");
    // Opened, its bytes are read from the service now and handed over; no row keeps them, the answer's included.
    vault.reopen();
    let part = pack_mail::forms::AttachmentRef { message: found.message, part: found.attachments[0].part.clone() };
    let bytes: Vec<u8> = vault.owner(pack_mail::verbs::ATTACHMENT_READ, &part, home());
    assert_eq!(bytes, b"%PDF-1.4 stand-in bytes");
    assert_eq!(vault.service.seen().iter().filter(|seen| seen.path.contains("/messages/m8")).count(), 2, "one read when it landed, one when it was opened");
    let missing = pack_mail::forms::AttachmentRef { message: found.message, part: "no such part".into() };
    assert_eq!(refused(vault.owner_answer(pack_mail::verbs::ATTACHMENT_READ, &missing, home())).word, pack_mail::words::NO_SUCH_ATTACHMENT);
    assert!(vault.tables_holding(b"stand-in bytes").is_empty() && vault.tables_holding(b"JVBERi0xLjQgc3RhbmQtaW4gYnl0ZXM").is_empty(), "after the open no row holds the file's bytes");
    // It is opened only from a connected account whose login was shown to open the account's own mailbox: not
    // after a disconnect, and not with another login that opens another person's mailbox.
    vault.reopen();
    let read_so_far = vault.service.seen().iter().filter(|seen| seen.path.contains("/messages/m8")).count();
    let _: pack_mail::forms::AccountSeen = vault.owner(pack_mail::verbs::ACCOUNT_DISCONNECT, &pack_mail::forms::AccountRef { account: Vault::account() }, home());
    assert_eq!(refused(vault.owner_answer(pack_mail::verbs::ATTACHMENT_READ, &part, home())).word, pack_mail::words::NOT_CONNECTED);
    vault.far.lock().expect("the mailbox").opens = Some("zoe@example.com".into());
    vault.connect(Placement::BearerHeader, b"stand-in-token-0002");
    assert_eq!(refused(vault.owner_answer(pack_mail::verbs::ATTACHMENT_READ, &part, home())).word, pack_mail::words::WRONG_MAILBOX);
    assert_eq!(vault.service.seen().iter().filter(|seen| seen.path.contains("/messages/m8")).count(), read_so_far, "nothing more was read of the message");
    vault.reopen();
    vault.erase(&record_key(RecordId(found.message)));
    assert!(vault.tables_holding(b"survey.pdf").is_empty(), "after the erase no row names the file");
}

/// The reads of threads, and a draft set aside: two messages the service puts in one thread are one thread, read
/// oldest first; a discarded draft is not sent, and a new revision takes it up again.
#[test]
fn a_thread_is_listed_and_read_and_a_discarded_draft_is_not_sent() {
    use pack_mail::forms::{DraftOutput, MessageSeen, OutgoingRef, OutgoingState, ThreadQuery, ThreadRef, ThreadSeen};
    let reply = "From: ann@example.com\nTo: bob@example.org\nSubject: Re: Heron count at the lake\nMessage-ID: <m9@example.com>\nIn-Reply-To: <m1@example.org>\nDate: Tue, 01 Dec 2026 10:30:00 +0000\n\nFourteen, agreed.\n";
    let far = Mailbox::with(&[("m1", "INBOX", HERONS), ("m9", "SENT", reply), ("m2", "INBOX", INVOICE)]);
    far.lock().expect("the mailbox").messages[1].thread = "tm1".to_string();
    let mut vault = Vault::open(far);
    vault.install();
    vault.connect(Placement::BearerHeader, KEPT);
    vault.fetch();
    let threads: Vec<ThreadSeen> = vault.owner(pack_mail::verbs::THREAD_LIST, &ThreadQuery::default(), home());
    assert_eq!(threads.iter().map(|thread| (thread.thread.as_str(), thread.messages)).collect::<Vec<_>>(), [("service:tm2", 1), ("service:tm1", 2)], "the newest thread first");
    let thread: Vec<MessageSeen> = vault.owner(pack_mail::verbs::THREAD_READ, &ThreadRef { thread: "service:tm1".into() }, home());
    assert_eq!(thread.iter().map(|message| message.subject.as_str()).collect::<Vec<_>>(), ["Heron count at the lake", "Re: Heron count at the lake"], "the oldest first");
    let draft = vault.draft(None, None, "bob@example.org", "Sunday", "Until Sunday.");
    let discarded: DraftOutput = vault.owner(pack_mail::verbs::DRAFT_DISCARD, &OutgoingRef { outgoing: draft.outgoing }, home());
    assert_eq!(discarded.outgoing, draft.outgoing);
    let current = vault.read_draft(draft.outgoing);
    assert_eq!(current.state, OutgoingState::Discarded);
    assert_eq!(refused(vault.send(None, &current)).word, pack_mail::words::WRONG_STATE, "a discarded draft is not sent");
    assert_eq!(vault.draft(None, Some(draft.outgoing), "bob@example.org", "Sunday", "Until Sunday, after all.").state, OutgoingState::Drafted, "a new revision takes it up again");
    assert_eq!(vault.sends_seen(), 0);
    let holding = vault.tables_holding(b"Until Sunday");
    assert!(holding.iter().all(|table| table == "memory.record (mail.draft)"), "the kept answers of the draft's writes hold no word of it: {holding:?}");
}

/// The copy policy "search only": the job copies nothing, and mail comes in by a search of the service in its own
/// language (old `crates/oneiron/src/mail_pack/search.rs`), which lands what it finds once; the local find then
/// reads it. A query that would close the wire's group is refused before anything is asked.
#[test]
fn with_search_only_mail_comes_in_by_a_search_of_the_service_and_lands_once() {
    use core_pack_api::decls::setting::Value;
    use pack_mail::forms::{SearchArgs, SearchOutput};
    let mut vault = Vault::open(Mailbox::with(&[("m1", "INBOX", HERONS), ("m2", "INBOX", INVOICE)]));
    vault.install();
    done(vault.set(None, pack_mail::keys::COPY_KEEP, Value::Text("search_only".into())), &pack_mail::keys::COPY_KEEP);
    vault.connect(Placement::BearerHeader, KEPT);
    vault.fetch();
    assert!(vault.find("fourteen").is_empty() && vault.service.seen().is_empty(), "search only: the job copies nothing");
    let search = |query: &str| SearchArgs { account: Vault::account(), query: query.into(), count: None };
    let first: SearchOutput = vault.owner(pack_mail::verbs::MESSAGE_SEARCH, &search("fourteen"), home());
    assert_eq!((first.found, first.landed, first.already_here), (1, 1, 0));
    assert_eq!((vault.find("fourteen").len(), vault.find("keel").len()), (1, 0), "what the search found is here; the rest is not");
    let again: SearchOutput = vault.owner(pack_mail::verbs::MESSAGE_SEARCH, &search("fourteen"), home());
    assert_eq!((again.found, again.landed, again.already_here), (1, 0, 1), "a second search lands nothing twice");
    let requests = vault.service.seen().len();
    let refusal = refused(vault.owner_answer(pack_mail::verbs::MESSAGE_SEARCH, &search("fourteen) OR (in:trash"), home()));
    assert_eq!((refusal.word, vault.service.seen().len()), (pack_mail::words::BAD_QUERY, requests), "an unbalanced query is refused and nothing is asked");
}

/// The search across every mailbox: off by default, and its refusal names the Setting that lets it through; a
/// member does not hold its power; switched on by the Owner it finds mail in another place than the call's, which
/// the plain find does not, and each use leaves a log row that says who, when and how many hits, and no word of
/// the query.
#[test]
fn the_search_across_every_mailbox_is_off_until_the_owner_opens_it_and_each_use_is_logged() {
    use core_gate::types::CallAnswer;
    use core_pack_api::decls::setting::Value;
    use pack_mail::forms::{FindQuery, MessageFound, SearchLogRow};
    let mut vault = with_mail();
    let query = FindQuery { words: "fourteen".into(), count: None };
    let off = refused(vault.owner_answer(pack_mail::verbs::SEARCH_ORGANISATION, &query, elsewhere()));
    assert!(off.word == pack_mail::words::ORGANISATION_SEARCH_OFF && off.why.contains("mail.search.organisation_wide"), "{}", off.why);
    let mia = vault.let_in("Mia", Some(home()));
    assert_eq!(refused(vault.call_as(&mia, pack_mail::verbs::SEARCH_ORGANISATION, &query, home())).word, core_grant::words::MISSING_POWER, "a member's preset does not hold it");
    match vault.set(None, pack_mail::keys::SEARCH_ORGANISATION_WIDE, Value::Bool(true)) {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { .. } => drop(vault.confirm_the_one_open_ask()),
        other => panic!("the Owner changes the risky Setting: {other:?}"),
    }
    let here: Vec<MessageFound> = vault.owner(pack_mail::verbs::MESSAGE_FIND, &query, elsewhere());
    let across: Vec<MessageFound> = vault.owner(pack_mail::verbs::SEARCH_ORGANISATION, &query, elsewhere());
    assert_eq!((here.len(), across.len()), (0, 1), "the plain find is cut to the call's place; the search across is not");
    let log = vault.rows_of::<SearchLogRow>(&pack_mail::kinds::TABLE_SEARCH_LOG);
    assert_eq!(log.iter().map(|row| row.hits).collect::<Vec<_>>(), [1], "one use, one log row: {log:?}");
    assert!(vault.stored_rows().iter().filter(|(key, _)| key.table == pack_mail::kinds::TABLE_SEARCH_LOG).all(|(_, row)| !holds(&row.body, b"fourteen")), "the log holds no word of the query");
    assert_eq!(vault.tables_holding(b"fourteen herons"), ["memory.record (mail.message)"], "the search's kept answer holds no word of what it showed");
}

/// The envelope of a send names every recipient with its role, Bcc included: the frame, the envelope the Gate
/// compares and the bytes that leave agree. A frame that leaves the Bcc out is refused by the Gate, and nothing
/// leaves.
#[test]
fn a_send_names_every_recipient_with_its_role_and_a_frame_that_leaves_one_out_is_refused() {
    use core_gate::types::CallAnswer;
    use core_pack_api::{Recipient, RecipientRole};
    use pack_mail::forms::{DraftArgs, DraftOutput, DraftView, OutgoingRef};
    let mut vault = with_mail();
    let named = |role, address: &str| Recipient { role, address: address.into() };
    let recipients = vec![named(RecipientRole::To, "bob@example.org"), named(RecipientRole::Cc, "carol@example.org"), named(RecipientRole::Bcc, "dora@example.org")];
    let put: DraftOutput = vault.owner(pack_mail::verbs::DRAFT_PUT, &DraftArgs { outgoing: None, account: Vault::account(), recipients: recipients.clone(), subject: "Sunday".into(), text: "Until Sunday.".into(), answers: None }, home());
    let draft: DraftView = vault.owner(pack_mail::verbs::DRAFT_READ, &OutgoingRef { outgoing: put.outgoing }, home());
    assert_eq!(draft.recipients, recipients, "the draft's revision keeps each recipient under its role");
    let without_bcc = DraftView { recipients: recipients[..2].to_vec(), ..draft.clone() };
    let refusal = refused(vault.send(None, &without_bcc));
    assert_eq!(refusal.word, core_gate::effect::words::ENVELOPE_RECIPIENTS_DIFFER, "{}", refusal.why);
    assert!(matches!(vault.send(None, &draft), CallAnswer::Done { .. }));
    vault.ticks(6);
    assert_eq!(vault.sends_seen(), 1);
    let sent = vault.sent(0);
    assert_eq!((sent.to, sent.cc), (vec!["bob@example.org".to_string()], vec!["carol@example.org".to_string()]));
    assert!(holds(&vault.far.lock().expect("the mailbox").sent[0], b"dora@example.org"), "the Bcc reaches the service in the bytes it reads its envelope from");
}

/// A reconnect with another login does not inherit the trust of the old one. The account was copied under its
/// first login; it is disconnected and connected again with a login that opens another person's mailbox. The
/// mailbox check runs again before anything else: nothing of the other mailbox is copied, searched or sent from,
/// and the old cursor is not continued. Connected once more with a login that opens the right mailbox, the copy
/// starts again from a listing and lands no message twice.
#[test]
fn a_reconnect_with_another_login_is_checked_again_before_anything_is_copied_or_sent() {
    use pack_mail::forms::{AccountRef, AccountSeen};
    let mut vault = with_mail();
    let account = AccountRef { account: Vault::account() };
    let _: AccountSeen = vault.owner(pack_mail::verbs::ACCOUNT_DISCONNECT, &account, home());
    {
        let mut far = vault.far.lock().expect("the mailbox");
        far.opens = Some("zoe@example.com".into());
        far.arrives("m9", "INBOX", "From: dora@example.org\nTo: zoe@example.com\nSubject: Kingfisher\nMessage-ID: <m9@example.org>\n\nA kingfisher at the weir.\n");
    }
    let asked = vault.service.seen().len();
    vault.connect(Placement::BearerHeader, b"stand-in-token-0002");
    vault.fetch();
    assert!(vault.find("kingfisher").is_empty(), "nothing of the other mailbox landed");
    let after: Vec<String> = vault.service.seen()[asked..].iter().map(|seen| seen.path.clone()).collect();
    assert!(!after.is_empty() && after.iter().all(|path| path.ends_with("/profile")), "the mailbox is checked first and nothing else is asked for: {after:?}");
    let accounts: Vec<AccountSeen> = vault.owner(pack_mail::verbs::ACCOUNT_LIST, &(), home());
    assert_eq!(accounts[0].refused_with, Some(pack_mail::words::WRONG_MAILBOX));
    let draft = vault.draft(None, None, "bob@example.org", "Sunday", "Until Sunday.");
    assert_eq!(refused(vault.send(None, &draft)).word, pack_mail::words::WRONG_MAILBOX);
    assert_eq!(vault.sends_seen(), 0, "nothing leaves under the account's name from the other mailbox");
    // A login that opens the account's own mailbox again: the copy starts from a listing; what is here is not doubled.
    let _: AccountSeen = vault.owner(pack_mail::verbs::ACCOUNT_DISCONNECT, &account, home());
    vault.far.lock().expect("the mailbox").opens = None;
    vault.connect(Placement::BearerHeader, b"stand-in-token-0003");
    vault.fetch();
    assert_eq!((vault.find("kingfisher").len(), vault.find("herons").len()), (1, 1));
}

/// An account keeps its identity (old `crates/oneiron/src/mail_pack/gmail.rs`, `reads_mailbox`): when the kept
/// login opens another mailbox than the one the account names, nothing of that mailbox is copied under this
/// account, and the account's person sees why.
#[test]
fn a_login_that_opens_another_mailbox_than_the_accounts_is_not_copied() {
    let mut vault = Vault::open(Mailbox::with(&[("m1", "INBOX", HERONS)]));
    vault.install();
    // The far side's mailbox is ann@example.com; the account names someone else.
    let account = vault.connect_as("zoe@example.com", Placement::BearerHeader, KEPT);
    vault.fetch();
    assert!(vault.find("fourteen").is_empty(), "nothing of the other mailbox landed");
    assert_eq!(vault.service.seen().len(), 1, "one request, the profile: no listing and no message was asked for");
    let accounts: Vec<pack_mail::forms::AccountSeen> = vault.owner(pack_mail::verbs::ACCOUNT_LIST, &(), home());
    assert_eq!((accounts[0].account, accounts[0].refused_with.clone()), (account.account, Some(pack_mail::words::WRONG_MAILBOX)));
    // A search of the service is held to the same: it asks for the profile first and lists nothing.
    let search = pack_mail::forms::SearchArgs { account: account.account, query: "fourteen".into(), count: None };
    assert_eq!(refused(vault.owner_answer(pack_mail::verbs::MESSAGE_SEARCH, &search, home())).word, pack_mail::words::WRONG_MAILBOX);
    assert!(vault.service.seen().iter().all(|seen| seen.path.ends_with("/profile")), "only the profile was ever asked for");
    // And a send: nothing leaves under this account's name from the other mailbox.
    let recipients = vec![core_pack_api::Recipient { role: core_pack_api::RecipientRole::To, address: "bob@example.org".into() }];
    let put: pack_mail::forms::DraftOutput = vault.owner(pack_mail::verbs::DRAFT_PUT, &pack_mail::forms::DraftArgs { outgoing: None, account: account.account, recipients, subject: "Sunday".into(), text: "Until Sunday.".into(), answers: None }, home());
    let draft = vault.read_draft(put.outgoing);
    assert_eq!(refused(vault.send(None, &draft)).word, pack_mail::words::WRONG_MAILBOX);
    assert_eq!(vault.sends_seen(), 0, "nothing was sent");
}

/// A message with one attached file.
const WITH_FILE: &str = "From: carol@example.org\nTo: ann@example.com\nSubject: The survey sheet\nMessage-ID: <m8@example.org>\nDate: Tue, 01 Dec 2026 12:30:00 +0000\nMIME-Version: 1.0\nContent-Type: multipart/mixed; boundary=\"cut\"\n\n--cut\nContent-Type: text/plain; charset=utf-8\n\nThe sheet for the reedbed survey is attached.\n--cut\nContent-Type: application/pdf; name=\"survey.pdf\"\nContent-Disposition: attachment; filename=\"survey.pdf\"\nContent-Transfer-Encoding: base64\n\nJVBERi0xLjQgc3RhbmQtaW4gYnl0ZXM=\n--cut--\n";
const KINGFISHER: &str = "From: dora@example.org\nTo: zoe@example.com\nSubject: Kingfisher\nMessage-ID: <m9@example.org>\n\nA kingfisher at the weir.\n";

/// The mailbox is checked at every use. A kept login can be rotated under the same handle to a token of another
/// mailbox, and no row of mail's changes then. So between two steps of a copy that already holds its anchor: the
/// next step reads the profile first, is refused `mail.wrong_mailbox`, and copies nothing more; a search of the
/// service and the open of an attachment are held to the same, and nothing but the profile is asked for.
#[test]
fn a_login_rotated_to_another_mailbox_between_two_steps_copies_nothing_more() {
    use pack_mail::forms::{AccountSeen, AttachmentRef, SearchArgs};
    let mut vault = with_mail();
    vault.far.lock().expect("the mailbox").arrives("m8", "INBOX", WITH_FILE);
    vault.fetch();
    let with_file = vault.find("reedbed").remove(0).message;
    let part = AttachmentRef { message: with_file.message, part: with_file.attachments[0].part.clone() };
    {
        let mut far = vault.far.lock().expect("the mailbox");
        far.opens = Some("zoe@example.com".into());
        far.arrives("m9", "INBOX", KINGFISHER);
    }
    let asked = vault.service.seen().len();
    vault.fetch();
    assert!(vault.find("kingfisher").is_empty(), "nothing of the other mailbox landed");
    let accounts: Vec<AccountSeen> = vault.owner(pack_mail::verbs::ACCOUNT_LIST, &(), home());
    assert_eq!(accounts[0].refused_with, Some(pack_mail::words::WRONG_MAILBOX), "the account's person sees why");
    let search = SearchArgs { account: Vault::account(), query: "kingfisher".into(), count: None };
    assert_eq!(refused(vault.owner_answer(pack_mail::verbs::MESSAGE_SEARCH, &search, home())).word, pack_mail::words::WRONG_MAILBOX);
    assert_eq!(refused(vault.owner_answer(pack_mail::verbs::ATTACHMENT_READ, &part, home())).word, pack_mail::words::WRONG_MAILBOX, "the open of an attachment that landed before the rotation");
    let after: Vec<String> = vault.service.seen()[asked..].iter().map(|seen| seen.path.clone()).collect();
    assert!(after.len() >= 3 && after.iter().all(|path| path.ends_with("/profile")), "each use asked for the profile and nothing else: {after:?}");
    assert!(vault.find("kingfisher").is_empty(), "and the search landed nothing");
}

/// The same check for a send, at the call and again when an approved send is taken up: the login is rotated to
/// another mailbox between the ask and the Owner's approval, the resumed send is refused `mail.wrong_mailbox`, and
/// nothing leaves under the account's name. The Owner's own send, which waits for no ask, is refused at the call.
#[test]
fn a_login_rotated_to_another_mailbox_between_the_approval_and_the_send_sends_nothing() {
    use core_gate::types::CallAnswer;
    use pack_mail::forms::OutgoingState;
    let mut vault = with_mail();
    let mia = vault.let_in("Mia", Some(home()));
    let draft = vault.draft(Some(mia), None, "bob@example.org", "Sunday", "Until Sunday.");
    assert!(matches!(vault.send(Some(mia), &draft), CallAnswer::Held { .. }), "a member's send waits for its approval");
    vault.far.lock().expect("the mailbox").opens = Some("zoe@example.com".into());
    vault.answer_the_one_open_ask();
    let (_, refusals) = vault.ticks_and_refusals(8);
    assert!(refusals.iter().any(|refusal| refusal.word == pack_mail::words::WRONG_MAILBOX), "the approved send is refused when it is taken up: {refusals:?}");
    assert_eq!((vault.sends_seen(), vault.read_draft(draft.outgoing).state), (0, OutgoingState::Drafted), "nothing left and the draft is a draft");
    let own = vault.draft(None, None, "bob@example.org", "Monday", "Until Monday.");
    assert_eq!(refused(vault.send(None, &own)).word, pack_mail::words::WRONG_MAILBOX);
    assert_eq!(vault.sends_seen(), 0, "nothing leaves under the account's name from the other mailbox");
}
