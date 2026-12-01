//! Gate G2: the mail pack through the base host against a controlled, Gmail-shaped mail service on this machine's
//! loopback. One test per sentence of the gate, named as the sentence, and one test that runs the whole path in
//! one vault in order. Every act goes through `Host::open`, `call` and `tick`: no Grant is given by hand and no
//! hold is lifted by hand.

mod harness;

use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_secret::KeyHandle;
use core_secret::broker::{Destination, Placement};
use harness::*;
use pack_mail::forms::{AccountSeen, DraftView, OutgoingState};
use pack_mail::{JOB_FETCH, verbs};

const HERONS: &str = "From: Bob <bob@example.org>\nTo: ann@example.com\nSubject: Heron count at the lake\nMessage-ID: <m1@example.org>\nDate: Tue, 01 Dec 2026 10:00:00 +0000\n\nWe counted fourteen herons at the north shore this morning.\n";
const INVOICE: &str = "From: carol@example.org\nTo: ann@example.com\nSubject: Invoice for the boat repair\nMessage-ID: <m2@example.org>\nDate: Tue, 01 Dec 2026 11:00:00 +0000\n\nThe keel repair comes to 300. Pay by Friday.\n";
const LOTTERY: &str = "From: prize@example.net\nTo: ann@example.com\nSubject: You won\nMessage-ID: <m3@example.net>\nDate: Tue, 01 Dec 2026 12:00:00 +0000\n\nClaim your lottery jackpot now.\n";

/// A vault with the pack installed by the Owner's `pack.install` and one tick.
fn installed() -> Vault {
    let mut vault = Vault::open(Mailbox::with(&[("m1", "INBOX", HERONS), ("m2", "INBOX", INVOICE), ("m3", "TRASH", LOTTERY)]));
    vault.install();
    vault
}

/// The same vault with the account connected and one firing of the fetch job done.
fn with_the_mailbox_imported() -> Vault {
    let mut vault = installed();
    vault.connect(Placement::BearerHeader, KEPT);
    vault.fetch();
    vault
}

/// The same vault with a member of the home world, Mia, and her draft to Bob, read back. (By Check-in's shipped
/// table an Owner's own send goes with no ask, and a member's always asks: the one who drafts here is a member.)
fn with_a_draft() -> (Vault, KeyHandle, DraftView) {
    let mut vault = with_the_mailbox_imported();
    let mia = vault.let_in("Mia", Some(home()));
    let draft = vault.draft(Some(mia), None, "bob@example.org", "Sunday at the lake", "Fourteen it is. I bring the telescope on Sunday.");
    (vault, mia, draft)
}

/// The same vault with the draft's send asked for by Mia and confirmed by the Owner, and the ticks that follow.
fn with_the_send_confirmed() -> (Vault, DraftView) {
    let (mut vault, mia, draft) = with_a_draft();
    let answer = vault.send(Some(mia), &draft);
    assert!(matches!(answer, CallAnswer::Held { .. }), "a member's send asks every time: {answer:?}");
    assert_eq!(vault.sends_seen(), 0, "nothing leaves before the confirm");
    vault.confirm_the_one_open_ask();
    vault.ticks(6);
    (vault, draft)
}

#[test]
fn mail_is_installed() {
    let mut vault = Vault::open(Mailbox::with(&[]));
    let refusal = refused(vault.owner_answer(verbs::ACCOUNT_LIST, &(), home()));
    assert_eq!(refusal.word.as_str(), "gate.no_such_verb", "before the install the pack has no verb: {}", refusal.why);
    let report = vault.install();
    assert!(report.receipts.iter().any(|r| r.verb == JOB_FETCH && r.end == ReceiptEnd::Applied), "the fetch job is armed at install and fires as the pack: {:?}", report.receipts);
    let accounts: Vec<AccountSeen> = vault.owner(verbs::ACCOUNT_LIST, &(), home());
    assert!(accounts.is_empty(), "the pack's verbs answer after the install and one tick");
}

#[test]
fn it_imports_a_mailbox() {
    let mut vault = installed();
    vault.connect(Placement::BearerHeader, KEPT);
    let receipts = vault.fetch();
    assert!(receipts.iter().any(|r| r.verb == JOB_FETCH && r.end == ReceiptEnd::Applied), "the job's act landed the mail: {receipts:?}");
    let others: Vec<&str> = receipts.iter().map(|r| r.verb.as_str()).filter(|verb| *verb != JOB_FETCH.as_str() && !verb.starts_with("run.") && !verb.starts_with("gate.")).collect();
    assert!(others.is_empty(), "landed mail starts no act: beside the job there is only the core's own record of its run and of the tick: {others:?}");
    let paths: Vec<String> = vault.service.seen().iter().map(|seen| format!("{} {}", seen.method, seen.path.split('?').next().unwrap_or_default())).collect();
    assert_eq!(paths[0], "GET /gmail/v1/users/me/profile", "the service's anchor is taken before any listing: {paths:?}");
    assert_eq!(paths[1], "GET /gmail/v1/users/me/messages");
    assert!(vault.service.seen().iter().all(|seen| seen.header("authorization") == Some("Bearer stand-in-token-0001")), "every request carries the kept login, placed by the broker");
    assert_eq!(vault.find("herons").len(), 1);
    assert_eq!(vault.find("keel").len(), 1);
    assert!(vault.find("lottery").is_empty(), "Trash is not copied");
    assert!(vault.open_asks().is_empty(), "landed mail starts no act and asks nothing");
}

#[test]
fn it_finds_a_message() {
    let mut vault = with_the_mailbox_imported();
    let found = vault.find("herons");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].message.subject.as_str(), found[0].message.from.as_str()), ("Heron count at the lake", "Bob <bob@example.org>"));
    assert!(found[0].message.text.contains("fourteen herons"));
    assert!(vault.find("zeppelin").is_empty());
}

#[test]
fn it_drafts_and_confirms() {
    let (mut vault, mia, draft) = with_a_draft();
    assert_eq!((draft.revision, draft.state), (1, OutgoingState::Drafted));
    let answer = vault.send(Some(mia), &draft);
    assert!(matches!(answer, CallAnswer::Held { .. }), "the send waits for its confirm: {answer:?}");
    assert_eq!(vault.open_asks().len(), 1, "one ask, the send's");
    assert_eq!(vault.sends_seen(), 0, "nothing leaves before the confirm");
    let receipts = vault.confirm_the_one_open_ask();
    assert!(receipts.iter().any(|r| r.verb == verbs::MESSAGE_SEND && r.end == ReceiptEnd::IntentWritten), "the confirmed send is journalled: {receipts:?}");
}

#[test]
fn exactly_one_send_is_seen_at_the_provider_and_its_settlement_is_heard_in_mail() {
    let (mut vault, draft) = with_the_send_confirmed();
    assert_eq!(vault.sends_seen(), 1, "exactly one send at the provider");
    let sent = vault.sent(0);
    assert_eq!((sent.from.as_slice(), sent.to.as_slice(), sent.subject.as_str()), ([ADDRESS.to_string()].as_slice(), ["bob@example.org".to_string()].as_slice(), "Sunday at the lake"));
    assert!(sent.text.contains("I bring the telescope on Sunday."), "{:?}", sent.text);
    let settled = vault.read_draft(draft.outgoing);
    assert_eq!((settled.state, settled.provider_id.as_deref()), (OutgoingState::Sent, Some("sent1")), "the outcome reached mail's entry, which settled the outgoing row");
    assert_eq!(sent.message_id, settled.message_id, "the outgoing row keeps the Message-ID the send carried");
}

#[test]
fn after_close_reopen_and_tick_still_one_send() {
    let (mut vault, draft) = with_the_send_confirmed();
    assert_eq!((vault.sends_seen(), vault.read_draft(draft.outgoing).state), (1, OutgoingState::Sent), "one send, settled, before the close");
    vault.reopen();
    vault.ticks(4);
    vault.fetch();
    assert_eq!(vault.sends_seen(), 1, "still one send after a close, a reopen and ticks");
    assert_eq!(vault.read_draft(draft.outgoing).state, OutgoingState::Sent);
    let sent = vault.read_draft(draft.outgoing);
    let again = refused(vault.send(None, &sent));
    assert_eq!(again.word, pack_mail::words::WRONG_STATE, "a message that left is not sent again: {}", again.why);
}

#[test]
fn a_changed_envelope_is_not_sent_under_the_earlier_approval() {
    // After the ask was raised another act changes the outgoing message: first its words alone, then its recipient.
    // The send names the version of the outgoing row that was approved, and the pack refuses any other. (A change
    // AFTER the approval, when the send is journalled and has not left, is the erase of the draft's record: the
    // Gate's fence on the bound record, `an_erase_of_a_drafts_record_stops_a_send_that_has_not_left_and_drops_what_was_kept`
    // in `tests/real_vault.rs`.)
    for to in ["bob@example.org", "mallory@example.net"] {
        let word = pack_mail::words::DRAFT_CHANGED;
        let (mut vault, mia, draft) = with_a_draft();
        assert!(matches!(vault.send(Some(mia), &draft), CallAnswer::Held { .. }));
        let changed = vault.draft(Some(mia), Some(draft.outgoing), to, "Sunday at the lake", "Send the telescope to my new address instead.");
        assert_eq!(changed.revision, 2);
        vault.answer_the_one_open_ask();
        let (_, refused) = vault.ticks_and_refusals(8);
        assert_eq!(vault.sends_seen(), 0, "the approval covered revision 1: nothing leaves under it");
        assert!(refused.iter().any(|refusal| refusal.word == word), "the resumed send is refused with {word}: {refused:?}");
        assert_eq!(vault.read_draft(draft.outgoing).state, OutgoingState::Drafted, "the changed draft waits for an approval of its own");
        vault.reopen();
        vault.ticks(4);
        assert_eq!(vault.sends_seen(), 0, "and nothing leaves after a reopen");
    }
}

#[test]
fn a_forced_renewal_of_the_login_leaves_no_token_in_any_row() {
    let mut vault = installed();
    vault.far.lock().expect("the mailbox").refused_login = Some("Bearer stand-in-access-0001".to_string());
    let renewed = Placement::BearerRenewed { issuer: Destination { host: ISSUER.into(), subdomains: false }, path: "/token".into() };
    vault.connect(renewed, REFRESH);
    vault.fetch();
    let lines: Vec<String> = vault.service.seen().iter().map(|s| format!("{} {} {}", s.method, s.path.split('?').next().unwrap_or_default(), s.header("authorization").unwrap_or("-"))).collect();
    assert_eq!(lines[..4], ["POST /token -", "GET /gmail/v1/users/me/profile Bearer stand-in-access-0001", "POST /token -", "GET /gmail/v1/users/me/profile Bearer stand-in-access-0002"], "the first short-lived login is refused and one renewal is forced");
    assert_eq!(vault.find("herons").len(), 1, "the copy went on with the renewed login");
    for value in [REFRESH, SHORT_LIVED] {
        let holding = vault.tables_holding(value);
        assert!(holding.is_empty(), "rows that hold a value of the login: {holding:?}");
    }
}

#[test]
fn a_second_reader_does_not_see_hidden_mail() {
    let mut vault = with_the_mailbox_imported();
    // Ben is a member of another world: the role gives him mail's reads, and the mailbox is out of his reach.
    // Nia is a member of one facet of the mailbox's own world: a narrower reach in the SAME world. Gus was let
    // in with no role: in the mailbox's own place he holds no power of mail's.
    let ben = vault.let_in("Ben", Some(elsewhere()));
    let nia = vault.let_in("Nia", Some(a_facet_of_home()));
    let gus = vault.let_in("Gus", None);
    for (verb, args) in [(verbs::MESSAGE_FIND, postcard::to_allocvec(&pack_mail::forms::FindQuery { words: "herons".into(), count: None })), (verbs::THREAD_LIST, postcard::to_allocvec(&pack_mail::forms::ThreadQuery::default()))] {
        let args = RawArgs(args.expect("plain data"));
        for (reader, own) in [(&ben, elsewhere()), (&nia, a_facet_of_home())] {
            for place in [home(), own] {
                // At the mailbox's place the reader's Grant does not reach: refused. At the reader's own place the
                // power holds and the read runs: it gives nothing of the mailbox, which sits outside that place.
                match (vault.call_as(reader, verb.clone(), &args, place), place == home()) {
                    (CallAnswer::Refused { refusal, .. }, true) => assert_eq!(refusal.word, core_grant::words::MISSING_POWER, "{}", refusal.why),
                    (CallAnswer::Done { output, .. }, false) => assert_eq!(output, [0], "{verb} gives the second reader an empty list"),
                    other => panic!("{verb} by the second reader: {other:?}"),
                }
            }
        }
        assert_eq!(refused(vault.call_as(&gus, verb.clone(), &args, home())).word, core_grant::words::MISSING_POWER, "{verb} by a person with no role, in the mailbox's own place");
    }
    // The account and a draft of the mailbox's place are hidden from him as well: asked by their ids from his own
    // place, each is answered exactly as a thing that is not there, and he drafts nothing from Ann's account.
    let draft = vault.draft(None, None, "bob@example.org", "Sunday", "Until Sunday.");
    let read = refused(vault.call_as(&ben, verbs::DRAFT_READ, &pack_mail::forms::OutgoingRef { outgoing: draft.outgoing }, elsewhere()));
    let unknown = refused(vault.call_as(&ben, verbs::DRAFT_READ, &pack_mail::forms::OutgoingRef { outgoing: Vault::account() }, elsewhere()));
    assert_eq!((read.word.clone(), read.why), (pack_mail::words::NO_SUCH_OUTGOING, unknown.why), "a hidden draft is answered as one that is not there");
    let from_anns = pack_mail::forms::DraftArgs { outgoing: None, account: Vault::account(), recipients: Vec::new(), subject: "hello".into(), text: "from Ann's account".into(), answers: None };
    assert_eq!(refused(vault.call_as(&ben, verbs::DRAFT_PUT, &from_anns, elsewhere())).word, pack_mail::words::NO_SUCH_ACCOUNT, "he drafts nothing from an account out of his reach");
    // The verbs that reach the service or bring mail in name an account or a message by its id: each answers him
    // as for a thing that is not there, and nothing is asked of the service for him.
    let asked = vault.service.seen().len();
    let message = vault.find("herons")[0].message.message;
    let part = pack_mail::forms::AttachmentRef { message, part: "1".into() };
    assert_eq!(refused(vault.call_as(&ben, verbs::ATTACHMENT_READ, &part, elsewhere())).word, pack_mail::words::NO_SUCH_ATTACHMENT);
    let search = pack_mail::forms::SearchArgs { account: Vault::account(), query: "herons".into(), count: None };
    assert_eq!(refused(vault.call_as(&ben, verbs::MESSAGE_SEARCH, &search, elsewhere())).word, pack_mail::words::NO_SUCH_ACCOUNT);
    let import = pack_mail::forms::ImportArgs { account: Vault::account(), archive: "a.mbox".into(), from: 0, bytes: Vec::new() };
    assert_eq!(refused(vault.call_as(&ben, verbs::ARCHIVE_IMPORT, &import, elsewhere())).word, pack_mail::words::NO_SUCH_ACCOUNT);
    assert_eq!(vault.service.seen().len(), asked, "none of his calls reached the mail service");
    let accounts = vault.call_as(&ben, verbs::ACCOUNT_LIST, &(), elsewhere());
    assert!(matches!(accounts, CallAnswer::Done { ref output, .. } if output == &[0]), "and the list of accounts shows him none: {accounts:?}");
    assert_eq!(vault.find("herons").len(), 1, "the Owner still finds it");
}

/// Arguments that are already encoded.
struct RawArgs(Vec<u8>);

impl serde::Serialize for RawArgs {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeTuple;
        let mut tuple = serializer.serialize_tuple(self.0.len())?;
        for byte in &self.0 {
            tuple.serialize_element(byte)?;
        }
        tuple.end()
    }
}

#[test]
fn an_erase_leaves_no_message_content_in_intent_or_answer_rows() {
    // As a vault stands by default: after a read that showed the message and a send that settled, the Owner erases
    // the message that landed and the draft's revision, by the core's own verb. No row holds a word of either, the
    // recipient's address, or the bytes the send carried: not Memory's rows, not the kept answers of the acts, not
    // the send's intent, not a row of the pack's own.
    let (mut vault, draft) = with_the_send_confirmed();
    let found = vault.find("herons");
    let sent = pack_mail::parse::base64_url(&vault.far.lock().expect("the mailbox").sent[0]);
    assert_eq!(vault.tables_holding(b"fourteen herons"), ["memory.record (mail.message)"], "a read's kept answer holds no words of the message it showed");
    assert_eq!(vault.tables_holding(b"I bring the telescope"), ["memory.record (mail.draft)"]);
    vault.reopen();
    vault.erase(&record_key(RecordId(found[0].message.message)));
    vault.erase(&record_key(RecordId(draft.draft)));
    for content in [b"fourteen herons".as_slice(), b"I bring the telescope", b"bob@example.org", sent.as_bytes()] {
        let holding = vault.tables_holding(content);
        assert!(holding.is_empty(), "rows that still hold erased content: {holding:?}");
    }

    // The hardest case: the Owner's Setting "keep what was sent" is on, so the send's intent keeps its request (the
    // message's bytes) after the outcome is told. The send is bound to the draft's record: the erase of that record
    // alone drops what the intent kept. The outgoing row stays and holds no content.
    let (mut vault, mia, draft) = with_a_draft();
    vault.keep_what_was_sent();
    assert!(matches!(vault.send(Some(mia), &draft), CallAnswer::Held { .. }));
    vault.confirm_the_one_open_ask();
    vault.ticks(6);
    let sent = pack_mail::parse::base64_url(&vault.far.lock().expect("the mailbox").sent[0]);
    assert_eq!(vault.tables_holding(sent.as_bytes()), ["gate.intent (gate.intent)"], "the check below can see the send's bytes in its intent");
    vault.reopen();
    vault.erase(&record_key(RecordId(draft.draft)));
    for content in [b"I bring the telescope".as_slice(), sent.as_bytes()] {
        let holding = vault.tables_holding(content);
        assert!(holding.is_empty(), "rows that still hold erased content: {holding:?}");
    }
    assert_eq!(vault.tables_holding(b"bob@example.org"), ["memory.record (mail.message)"], "the recipient is named by nothing but the message he sent, which was not erased");
    assert_eq!(vault.rows_of::<pack_mail::forms::OutgoingRow>(&pack_mail::kinds::TABLE_OUTGOING).len(), 1, "the outgoing row stays: ids, a state and moments");
}

#[test]
fn the_whole_path_in_one_vault_in_order() {
    // Installed.
    let mut vault = installed();
    // Imports a mailbox.
    let account = vault.connect(Placement::BearerHeader, KEPT);
    assert!(account.connected && account.address == ADDRESS);
    vault.fetch();
    // Finds a message.
    let found = vault.find("herons");
    assert_eq!(found.len(), 1);
    // Drafts, confirms.
    let mia = vault.let_in("Mia", Some(home()));
    let draft = vault.draft(Some(mia), None, "bob@example.org", "Sunday at the lake", "Fourteen it is. I bring the telescope on Sunday.");
    assert!(matches!(vault.send(Some(mia), &draft), CallAnswer::Held { .. }));
    vault.confirm_the_one_open_ask();
    vault.ticks(6);
    // Exactly one send is seen at the provider and its settlement is heard in mail.
    assert_eq!(vault.sends_seen(), 1);
    assert_eq!(vault.read_draft(draft.outgoing).state, OutgoingState::Sent);
    // After close, reopen and tick, still one send.
    vault.reopen();
    vault.ticks(4);
    assert_eq!(vault.sends_seen(), 1);
    // New mail arrives and one is deleted at the service: the next firing lands the one and labels the other.
    {
        let mut far = vault.far.lock().expect("the mailbox");
        far.arrives("m4", "INBOX", "From: bob@example.org\nTo: ann@example.com\nSubject: Sunday\nMessage-ID: <m4@example.org>\nDate: Wed, 02 Dec 2026 09:00:00 +0000\n\nBring the thermos as well.\n");
        far.arrives("m5", "SPAM", LOTTERY);
        far.deletes("m2");
    }
    vault.fetch();
    assert_eq!(vault.find("thermos").len(), 1, "the change feed lands new mail");
    assert!(vault.find("lottery").is_empty(), "spam is not copied");
    assert_eq!(vault.find("keel").len(), 1, "a copy the service deleted is kept, labelled");
    // An erase leaves no message content behind, and the erased message stays erased when the account is copied again.
    let message = record_key(RecordId(found[0].message.message));
    vault.erase(&message);
    // The service forgets its history, so the copy starts again from a listing that names the erased message.
    vault.far.lock().expect("the mailbox").history_from = 1_000;
    vault.fetch();
    vault.far.lock().expect("the mailbox").history_from = 1;
    vault.fetch();
    vault.fetch();
    assert!(vault.find("herons").is_empty(), "the erased message does not land again");
    assert_eq!(vault.find("thermos").len(), 1, "and what was not erased is still here, once");
    assert_eq!(vault.service.seen().iter().filter(|seen| seen.path.contains("/messages/m1")).count(), 1, "the erased message is not even read again");
    let holding = vault.tables_holding(b"fourteen herons");
    assert!(holding.is_empty(), "rows that still hold the erased message's words: {holding:?}");
}

/// "IMAP and SMTP are reported as not passed until the seams carry an account-bound session": the pack carries no
/// wire for them and opens no socket of its own; an account of another service than the one wire built is refused
/// with the pack's word, and nothing is asked of any far side.
#[test]
fn imap_and_smtp_are_not_carried_and_an_account_of_another_service_is_refused() {
    use core_pack_api::base::register::Name;
    use pack_mail::forms::ConnectArgs;
    let mut vault = installed();
    let imap = ConnectArgs { address: ADDRESS.into(), service: Name::new("mail.imap"), login: Vault::account() };
    let refusal = refused(vault.owner_answer(verbs::ACCOUNT_CONNECT, &imap, home()));
    assert_eq!(refusal.word, pack_mail::words::WIRE_NOT_CARRIED, "{}", refusal.why);
    vault.fetch();
    assert!(vault.service.seen().is_empty(), "no account, no request");
}
