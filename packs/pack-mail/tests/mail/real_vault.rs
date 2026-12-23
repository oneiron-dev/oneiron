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

// Loss guarded: a send nobody proved is believed delivered and never sent again.
#[test]
fn a_send_answered_with_a_success_that_names_no_message_settles_as_not_confirmed() {
    use core_gate::types::CallAnswer;
    use pack_mail::forms::{OutgoingRow, OutgoingState};
    let mut vault = with_mail();
    vault.far.lock().expect("the mailbox").names_no_sent_message = true;
    let draft = vault.draft(None, None, "bob@example.org", "Sunday", "Until Sunday.");
    assert!(matches!(vault.send(None, &draft), CallAnswer::Done { .. }), "the Owner's send is journalled");
    vault.ticks(6);
    let row = vault.rows_of::<OutgoingRow>(&pack_mail::kinds::TABLE_OUTGOING).remove(0);
    assert_eq!((row.state, row.provider_id, row.failed_with), (OutgoingState::NotConfirmed, None, Some(pack_mail::words::SENT_NOT_PROVED)), "a success naming no message proves nothing");
}

// Loss guarded: a reply leaves as a new thread after its answered message is erased.
#[test]
fn a_reply_sent_after_the_message_it_answers_is_gone_is_refused_and_nothing_leaves() {
    use pack_mail::forms::{DraftArgs, DraftOutput};
    let mut vault = with_mail();
    let answered = vault.find("herons")[0].message.message;
    let put: DraftOutput = vault.owner(pack_mail::verbs::DRAFT_PUT, &DraftArgs { outgoing: None, account: Vault::account(), recipients: Vec::new(), subject: "Re: Heron count at the lake".into(), text: "Fourteen, agreed.".into(), answers: Some(answered) }, home());
    let draft = vault.read_draft(put.outgoing);
    vault.erase(&record_key(RecordId(answered)));
    assert_eq!(refused(vault.send(None, &draft)).word, pack_mail::words::ANSWERED_MESSAGE_GONE, "the reply is refused, never sent as a new thread");
    vault.ticks(3);
    assert_eq!(vault.sends_seen(), 0, "nothing leaves without the message it answers");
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
    use proofs_host::Mode;
    let mut vault = with_mail();
    vault.build.network.deadline = std::time::Duration::from_millis(400);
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

// Guards against an approved draft leaving from a reconnected account's new login.
#[test]
fn a_send_after_the_account_login_changed_is_refused_account_changed() {
    use pack_mail::forms::{AccountRef, AccountSeen};
    let mut vault = with_mail();
    let draft = vault.draft(None, None, "bob@example.org", "Sunday", "Until Sunday.");
    let _: AccountSeen = vault.owner(pack_mail::verbs::ACCOUNT_DISCONNECT, &AccountRef { account: Vault::account() }, home());
    vault.connect(Placement::BearerHeader, b"stand-in-token-0002");
    // The new login opens the same mailbox, so nothing but the kept login can refuse this send.
    let denial = refused(vault.send(None, &draft));
    assert_eq!(denial.word, pack_mail::words::ACCOUNT_CHANGED, "{denial:?}");
    assert_eq!(vault.sends_seen(), 0, "nothing leaves from the new login's mailbox");
    assert_eq!(vault.read_draft(draft.outgoing).state, pack_mail::forms::OutgoingState::Drafted, "the draft waits to be drafted again");
}
