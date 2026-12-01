//! The rules of the old importer that the fetch step keeps (old `crates/oneiron/src/mail_pack/importer.rs`,
//! `landing.rs`, `provider_delete.rs`, `gmail.rs`; the open pull requests 7782, 7973 and 7974 of the old
//! repository): what makes two messages one, what a duplicate, a label change, a lost anchor and a delete leave in
//! the copy's state, whose accounts a call by hand reaches, what counts against the pace, and how the service's
//! refusals read. Every test goes through the real Gate against the Gmail-shaped service on this machine's loopback,
//! or reads the wire's pure readers.


use core_gate::core_body::part_b::secret::{PutArgs, PutDone};
use core_pack_api::FarAnswer;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value as Setting;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_secret::broker::{Binding, Destination, Placement};
use crate::harness::*;
use pack_mail::forms::{AttachmentRef, ConnectArgs, CopyState, CursorRow, FetchOutput, MessageStateRow, SearchArgs};
use pack_mail::wire::gmail;
use pack_mail::{JOB_FETCH, SERVICE_GMAIL, account_id, keys, kinds, verbs, words};
use proofs_host::{Answer, Route, Service};
use serde_json::{Value, json};

pub(crate) const HERONS: &str = "From: Bob <bob@example.org>\nTo: ann@example.com\nSubject: Heron count at the lake\nMessage-ID: <m1@example.org>\nDate: Tue, 01 Dec 2026 10:00:00 +0000\n\nWe counted fourteen herons at the north shore this morning.\n";
const INVOICE: &str = "From: carol@example.org\nTo: ann@example.com\nSubject: Invoice for the boat repair\nMessage-ID: <m2@example.org>\nDate: Tue, 01 Dec 2026 11:00:00 +0000\n\nThe keel repair comes to 300. Pay by Friday.\n";

/// A message with one attached part of the given bytes (base64), the same in every other byte.
fn with_sheet(attached: &str) -> String {
    format!("From: carol@example.org\nTo: ann@example.com\nSubject: The survey sheet\nMessage-ID: <s1@example.org>\nDate: Tue, 01 Dec 2026 12:00:00 +0000\nMIME-Version: 1.0\nContent-Type: multipart/mixed; boundary=\"b1\"\n\n--b1\nContent-Type: text/plain\n\nThe sheet is attached.\n--b1\nContent-Type: application/octet-stream; name=\"sheet.bin\"\nContent-Disposition: attachment; filename=\"sheet.bin\"\nContent-Transfer-Encoding: base64\n\n{attached}\n--b1--\n")
}

/// A vault with the pack installed, the account connected and the mailbox copied by one firing of the job.
fn copied(messages: &[(&str, &str, &str)]) -> Vault {
    let mut vault = Vault::open(Mailbox::with(messages));
    vault.install();
    vault.connect(Placement::BearerHeader, KEPT);
    vault.fetch();
    vault
}

/// The state row the vault keeps for the message its service names `id`, as it is stored.
fn state_of(vault: &mut Vault, id: &str) -> Option<MessageStateRow> {
    let fence = [&Vault::account().to_stored()[..], b"/p", id.as_bytes()].concat();
    let found = vault.stored_rows().into_iter().find(|(key, _)| key.table == kinds::TABLE_MESSAGE_STATE && key.key == fence).and_then(|(_, row)| row.read());
    vault.reopen();
    found
}

fn cursor_of(vault: &mut Vault) -> CursorRow {
    let cursor = vault.rows_of::<CursorRow>(&kinds::TABLE_CURSOR).pop().expect("the account's cursor");
    vault.reopen();
    cursor
}

/// The service changes a message's labels and its change feed says so.
fn relabels(vault: &Vault, id: &str, labels: &[&str]) {
    let mut far = vault.far.lock().expect("the mailbox");
    if let Some(kept) = far.messages.iter_mut().find(|m| m.id == id) {
        kept.labels = labels.iter().map(|label| label.to_string()).collect();
    }
    far.history_id += 1;
    let record = json!({ "id": far.history_id.to_string(), "labelsAdded": [{ "message": { "id": id }, "labelIds": labels }] });
    let at = far.history_id;
    far.history.push((at, record));
}

fn forget_when_the_service_deletes(vault: &mut Vault) {
    done(vault.set(None, keys::COPY_FORGET_WHEN_SERVICE_DELETES, Setting::Bool(true)), &keys::COPY_FORGET_WHEN_SERVICE_DELETES);
}

pub(crate) fn requests_of(vault: &Vault, part: &str) -> usize {
    vault.service.seen().iter().filter(|seen| seen.path.contains(part)).count()
}

/// Two messages are one only when nothing tells them apart (old `landing.rs`: the exact Message-ID and the hash of
/// the content, "without merging distinct messages"): the same words to other recipients, or with another
/// attachment's bytes, are two records.
#[test]
fn messages_that_differ_in_recipients_or_in_an_attachments_bytes_are_two() {
    let wider = HERONS.replace("To: ann@example.com", "To: ann@example.com, dan@example.org");
    let mut vault = copied(&[("r1", "INBOX", HERONS), ("r2", "INBOX", &wider), ("a1", "INBOX", &with_sheet("QUFBQQ==")), ("a2", "INBOX", &with_sheet("QkJCQg=="))]);
    let record = |vault: &mut Vault, id: &str| state_of(vault, id).unwrap_or_else(|| panic!("the message {id} has its state row")).record;
    assert_ne!(record(&mut vault, "r1"), record(&mut vault, "r2"), "other recipients: another message");
    assert_ne!(record(&mut vault, "a1"), record(&mut vault, "a2"), "another attachment: another message");
}

/// A second copy of one message on the same page lands no second record and still gets its own state row, so
/// that the service's later delete of it is seen.
#[test]
fn a_duplicate_on_the_same_page_keeps_its_own_state_row_and_its_delete_is_seen() {
    let mut vault = copied(&[("d1", "INBOX", HERONS), ("d2", "INBOX", HERONS)]);
    let (first, second) = (state_of(&mut vault, "d1").expect("the first copy's row"), state_of(&mut vault, "d2").expect("the duplicate's own row"));
    assert_eq!(first.record, second.record, "one record for the two");
    assert_eq!(vault.find("herons").len(), 1);
    vault.far.lock().expect("the mailbox").deletes("d2");
    vault.fetch();
    assert_eq!(state_of(&mut vault, "d2").map(|state| state.state), Some(CopyState::DeletedAtService), "the duplicate's delete is seen");
    assert_eq!(state_of(&mut vault, "d1").map(|state| state.state), Some(CopyState::Present));
}

/// With the forget on, the delete of one of two occurrences of a message leaves the record the other still points
/// to; the delete of the last one asks for the record's delete.
#[test]
fn forgetting_one_occurrence_keeps_a_record_another_live_occurrence_points_to() {
    let mut vault = copied(&[("d1", "INBOX", HERONS)]);
    vault.far.lock().expect("the mailbox").arrives("d2", "INBOX", HERONS);
    vault.fetch();
    forget_when_the_service_deletes(&mut vault);
    vault.far.lock().expect("the mailbox").deletes("d2");
    vault.fetch();
    assert!(vault.open_asks().is_empty(), "no delete of the record is asked while the other occurrence lives");
    assert_eq!(state_of(&mut vault, "d2").map(|state| state.state), Some(CopyState::DeletedAtService));
    assert_eq!(vault.find("herons").len(), 1, "the record stays");
    vault.far.lock().expect("the mailbox").deletes("d1");
    vault.fetch();
    assert_eq!(vault.open_asks().len(), 1, "the last occurrence's delete asks for the record's");
    assert_eq!(state_of(&mut vault, "d1").map(|state| state.state), Some(CopyState::ForgetAsked));
}

/// A message the vault holds is asked for again when its labels change (the old importer's rule): moved to Trash
/// its copy is labelled as deleted at the service; moved back it is present again.
#[test]
fn a_held_message_moved_to_trash_is_labelled_and_moved_back_is_present_again() {
    let mut vault = copied(&[("m1", "INBOX", HERONS), ("m2", "INBOX", INVOICE)]);
    relabels(&vault, "m1", &["TRASH"]);
    vault.fetch();
    assert_eq!(state_of(&mut vault, "m1").map(|state| state.state), Some(CopyState::DeletedAtService), "moved to Trash");
    assert_eq!(state_of(&mut vault, "m2").map(|state| state.state), Some(CopyState::Present));
    relabels(&vault, "m1", &["INBOX"]);
    vault.fetch();
    assert_eq!(state_of(&mut vault, "m1").map(|state| state.state), Some(CopyState::Present), "moved back");
    assert_eq!(requests_of(&vault, "/messages/m1?format=raw"), 1, "the message's bytes are read once; a label change asks for its labels");
}

/// The change feed lands no draft (the old importer's rule); once the draft is sent, the feed's label change
/// lands it.
#[test]
fn the_change_feed_lands_no_draft_until_it_is_sent() {
    let mut vault = copied(&[("m1", "INBOX", HERONS)]);
    vault.far.lock().expect("the mailbox").arrives("dr1", "DRAFT", INVOICE);
    vault.fetch();
    assert!(vault.find("keel").is_empty(), "a draft is not landed");
    relabels(&vault, "dr1", &["SENT"]);
    vault.fetch();
    assert_eq!(vault.find("keel").len(), 1, "sent, it lands");
}

/// A lost anchor starts a listing again and then settles what went while the history was lost (old
/// `importer.rs::settle_relist`): a copy the new listing does not name is asked for by its id, and only the
/// service's own answer labels it. A copy the listing names costs no request.
#[test]
fn a_lost_anchor_relists_and_settles_what_the_service_no_longer_holds() {
    let mut vault = copied(&[("m1", "INBOX", HERONS), ("m2", "INBOX", INVOICE)]);
    {
        let mut far = vault.far.lock().expect("the mailbox");
        far.messages.retain(|m| m.id != "m2");
        far.history_from = 1_000;
    }
    vault.fetch();
    vault.far.lock().expect("the mailbox").history_from = 1;
    for _ in 0..3 {
        vault.fetch();
    }
    assert_eq!(state_of(&mut vault, "m2").map(|state| state.state), Some(CopyState::DeletedAtService), "the service answered: gone");
    assert_eq!(state_of(&mut vault, "m1").map(|state| state.state), Some(CopyState::Present));
    assert_eq!((requests_of(&vault, "/messages/m1"), requests_of(&vault, "/messages/m2")), (1, 2), "the listed copy is not asked for; the missing one once more");
    let cursor = cursor_of(&mut vault);
    assert!(cursor.listed && cursor.page.is_none(), "the copy is back on the change feed: {cursor:?}");
}

/// The forget's delete is an act of its own beside the step's commit. The rule: the state row follows the
/// record. A copy whose record is already gone when the step learns of the service's delete (the delete landed
/// and the step's own commit did not) is "forgotten" with no second delete and no ask, and the cursor moves.
#[test]
fn a_delete_that_landed_before_the_state_row_did_is_settled_at_the_next_step() {
    let mut vault = copied(&[("m1", "INBOX", HERONS), ("m2", "INBOX", INVOICE)]);
    forget_when_the_service_deletes(&mut vault);
    let record = state_of(&mut vault, "m1").expect("the copy's row").record;
    vault.erase(&record_key(RecordId(record)));
    vault.far.lock().expect("the mailbox").deletes("m1");
    vault.fetch();
    assert!(vault.open_asks().is_empty(), "no delete is asked for a record that is gone");
    assert_eq!(state_of(&mut vault, "m1").map(|state| state.state), Some(CopyState::Forgotten));
    let cursor = cursor_of(&mut vault);
    assert!(cursor.refused_with.is_none() && cursor.anchor.as_deref() == Some("101"), "the step went through and the cursor moved: {cursor:?}");
}

/// A delete held for the Owner's word leaves the copy "asked"; once he gives it and the record is gone, the next
/// step writes "forgotten".
#[test]
fn a_held_delete_the_owner_approves_is_forgotten_at_the_next_step() {
    let mut vault = copied(&[("m1", "INBOX", HERONS), ("m2", "INBOX", INVOICE)]);
    forget_when_the_service_deletes(&mut vault);
    vault.far.lock().expect("the mailbox").deletes("m2");
    vault.fetch();
    assert_eq!(state_of(&mut vault, "m2").map(|state| state.state), Some(CopyState::ForgetAsked));
    vault.confirm_the_one_open_ask();
    assert!(vault.find("keel").is_empty(), "his word let the delete run");
    vault.fetch();
    assert_eq!(state_of(&mut vault, "m2").map(|state| state.state), Some(CopyState::Forgotten));
    assert_eq!(state_of(&mut vault, "m1").map(|state| state.state), Some(CopyState::Present));
}

/// A person who calls `mail.fetch` by hand copies the accounts inside the call's place: the login of an account
/// at another place is not used and its id is not answered. The pack's own job reaches both.
#[test]
fn a_call_by_hand_copies_only_the_accounts_inside_its_place() {
    let mut vault = Vault::open(Mailbox::with(&[("m1", "INBOX", HERONS)]));
    vault.install();
    vault.connect(Placement::BearerHeader, KEPT);
    let other = account_id(&SERVICE_GMAIL, "ben@example.com");
    let bindings = [JOB_FETCH].map(|purpose| Binding { account: other, destination: Destination { host: gmail::HOST.into(), subdomains: false }, purpose }).to_vec();
    let kept: PutDone = vault.owner(Name::new("secret.put"), &PutArgs { bindings, placement: Placement::BearerHeader, paid: false, value: b"stand-in-token-0002".to_vec() }, core_vault::log::log_place());
    let _: pack_mail::forms::AccountSeen = vault.owner(verbs::ACCOUNT_CONNECT, &ConnectArgs { address: "ben@example.com".into(), service: SERVICE_GMAIL, login: kept.secret.0 }, elsewhere());
    let out: FetchOutput = vault.owner(JOB_FETCH, &(), home());
    assert_eq!((out.accounts, out.refused.len()), (1, 0), "one account is inside the call's place, and no other is named: {out:?}");
    assert_eq!(requests_of(&vault, "/profile"), 1, "the other account's login asked the service nothing");
    vault.fetch();
    assert_eq!(vault.rows_of::<CursorRow>(&kinds::TABLE_CURSOR).len(), 2, "the pack's own job reaches both accounts");
}

/// Every request counts against the pace, the change feed's too: a minute that cannot pay for it asks nothing
/// and names the moment the copy rests until.
#[test]
fn a_minute_that_cannot_pay_for_the_change_feed_asks_nothing() {
    let mut vault = copied(&[("m1", "INBOX", HERONS)]);
    done(vault.set(None, keys::PACE_UNITS_A_MINUTE, Setting::Int(1)), &keys::PACE_UNITS_A_MINUTE);
    let before = requests_of(&vault, "/history");
    vault.fetch();
    assert_eq!(requests_of(&vault, "/history"), before, "a page of the feed costs 2 units and the minute has 1");
    assert!(cursor_of(&mut vault).rests_until.is_some(), "the copy says until when it rests");
}

/// Where `mail.pace.request_units` names no cost for a request, the step counts the service's own table as the old
/// pull request 7973 counts it: a whole message is 60 units, so a share of 70 lets one message through after the
/// profile (1) and the listing (5).
#[test]
fn a_whole_message_costs_sixty_units_where_the_key_names_no_cost() {
    let mut vault = Vault::open(Mailbox::with(&[("m1", "INBOX", HERONS), ("m2", "INBOX", INVOICE)]));
    vault.install();
    let named = Setting::Map([("profile", 1), ("list", 5), ("history", 2)].into_iter().map(|(entry, units)| (entry.to_string(), Setting::Int(units))).collect());
    done(vault.set(None, keys::PACE_REQUEST_UNITS, named), &keys::PACE_REQUEST_UNITS);
    done(vault.set(None, keys::PACE_COPY_UNITS_A_MINUTE, Setting::Int(70)), &keys::PACE_COPY_UNITS_A_MINUTE);
    vault.connect(Placement::BearerHeader, KEPT);
    vault.fetch();
    let cursor = cursor_of(&mut vault);
    assert!(cursor.minute_units == 66 && cursor.rests_until.is_some() && cursor.landed == 1, "one message fitted the share: {cursor:?}");
}

/// A search the service answers "too many requests" stores the account's rest, and a search inside the rest asks
/// the service nothing.
#[test]
fn a_search_answered_too_many_requests_stores_its_rest() {
    let mut vault = copied(&[("m1", "INBOX", HERONS)]);
    vault.far.lock().expect("the mailbox").rate_limited = 1;
    let args = SearchArgs { account: Vault::account(), query: "herons".into(), count: None };
    let told: pack_mail::forms::SearchOutput = vault.owner(verbs::MESSAGE_SEARCH, &args, home());
    let kept = cursor_of(&mut vault).rests_until;
    assert!(kept.is_some() && told.rests_until == kept, "the rest is kept in the account's cursor and told to the caller at once: {told:?}");
    let before = vault.service.seen().len();
    assert_eq!(refused(vault.owner_answer(verbs::MESSAGE_SEARCH, &args, home())).word, words::RATE_LIMITED);
    assert_eq!(vault.service.seen().len(), before, "inside the rest the service is asked nothing");
}

/// A person's search passes the copy's own budget (the old pull request 7782: new mail still reads while a big
/// mailbox copies): while the copy rests because its own share of the minute is spent, a search of the service
/// is not refused, asks the service and lands what it finds. Only a rest the service itself set refuses it.
#[test]
fn a_persons_search_is_not_held_by_the_copys_own_spent_minute() {
    let mut vault = Vault::open(Mailbox::with(&[("m1", "INBOX", HERONS), ("m2", "INBOX", INVOICE)]));
    vault.install();
    done(vault.set(None, keys::PACE_COPY_UNITS_A_MINUTE, Setting::Int(70)), &keys::PACE_COPY_UNITS_A_MINUTE);
    vault.connect(Placement::BearerHeader, KEPT);
    vault.fetch();
    let resting = cursor_of(&mut vault);
    assert!(resting.rests_until.is_some() && resting.landed == 1 && vault.find("keel").is_empty(), "the copy rests on its own spent minute: {resting:?}");
    let args = SearchArgs { account: Vault::account(), query: "keel".into(), count: None };
    let out: pack_mail::forms::SearchOutput = vault.owner(verbs::MESSAGE_SEARCH, &args, home());
    assert_eq!((out.found, out.landed, out.rests_until), (1, 1, None), "the search went through");
    assert_eq!(vault.find("keel").len(), 1);
    assert_eq!(cursor_of(&mut vault).rests_until, resting.rests_until, "and the copy's own rest stands as it was");
}

fn answered(status: u16, body: Value) -> FarAnswer {
    FarAnswer { status, body: body.to_string().into_bytes(), ..Default::default() }
}

/// Gmail answers a spent rate limit with 429 and also with 403 whose reason says so: that is a rest. Any other 403
/// is a refused login.
#[test]
fn a_403_whose_reason_is_a_rate_limit_reads_as_a_rest() {
    let refusal = |reason: &str| answered(403, json!({ "error": { "code": 403, "message": "Refused", "errors": [{ "domain": "usageLimits", "reason": reason, "message": "Refused" }] } }));
    for reason in ["userRateLimitExceeded", "rateLimitExceeded"] {
        assert_eq!(gmail::read_list(&refusal(reason)).expect_err("a refusal").word, words::RATE_LIMITED, "{reason}");
    }
    assert_eq!(gmail::read_list(&refusal("insufficientPermissions")).expect_err("a refusal").word, words::LOGIN_REFUSED);
    assert_eq!(gmail::read_list(&answered(403, json!("no error object"))).expect_err("a refusal").word, words::LOGIN_REFUSED);
}

/// A change feed whose list is present and is no list, or one of whose entries names no message, is refused, and
/// the cursor does not move past it: the page's newer history id is not taken.
#[test]
fn a_change_feed_whose_list_is_no_list_is_refused_and_the_cursor_stays() {
    let no_list = json!({ "history": { "id": "7" }, "historyId": "999" });
    let no_message = json!({ "history": [{ "id": "7", "labelsAdded": [{ "labelIds": ["TRASH"] }] }], "historyId": "999" });
    for page in [no_list, no_message] {
        assert_eq!(gmail::read_history(&answered(200, page.clone())).expect_err("a refusal").word, words::ANSWER_UNREADABLE);
        let mut vault = copied(&[("m1", "INBOX", HERONS)]);
        let mut routes = vec![Route::new("GET", "/gmail/v1/users/me/history", move |_| Answer::new(200, page.to_string()))];
        routes.extend(crate::harness::routes(&vault.far));
        vault.service = Service::start(routes);
        vault.reopen();
        vault.fetch();
        let cursor = cursor_of(&mut vault);
        assert_eq!((cursor.anchor.as_deref(), cursor.refused_with), (Some("100"), Some(words::ANSWER_UNREADABLE)), "the anchor stays and the account says why");
    }
}

/// An attachment is opened from an occurrence the service still holds, and only as a part the message's record
/// describes: with two occurrences of one message and the first deleted at the service, the open reads the second;
/// a part id that is no saved description (the text part, a container, a made-up id) is answered as "no such
/// attachment" and the service is asked nothing for it.
#[test]
fn an_attachment_is_opened_from_a_live_occurrence_and_only_as_a_part_its_record_describes() {
    let sheet = with_sheet("QUFBQQ==");
    let mut vault = copied(&[("d1", "INBOX", &sheet)]);
    vault.far.lock().expect("the mailbox").arrives("d2", "INBOX", &sheet);
    vault.fetch();
    vault.far.lock().expect("the mailbox").deletes("d1");
    vault.fetch();
    let found = vault.find("sheet").remove(0).message;
    let part = found.attachments[0].part.clone();
    let bytes: Vec<u8> = vault.owner(verbs::ATTACHMENT_READ, &AttachmentRef { message: found.message, part: part.clone() }, home());
    assert_eq!(bytes, b"AAAA", "read from the occurrence the service still holds");
    let before = vault.service.seen().len();
    for other in ["0", "1", "1.0", ""].into_iter().filter(|other| *other != part) {
        let refusal = refused(vault.owner_answer(verbs::ATTACHMENT_READ, &AttachmentRef { message: found.message, part: other.into() }, home()));
        assert_eq!(refusal.word, words::NO_SUCH_ATTACHMENT, "the part {other:?} is no saved description");
    }
    assert_eq!(vault.service.seen().len(), before, "a part the record does not describe is not asked for");
}

/// A search by hand that the minute's units cannot pay for says so: when the listing does not fit, the answer
/// carries the moment the account rests until, and the caller does not read it as "the service found nothing".
#[test]
fn a_search_the_minute_cannot_pay_for_tells_its_rest_and_asks_for_no_listing() {
    let mut vault = Vault::open(Mailbox::with(&[("m1", "INBOX", HERONS)]));
    vault.install();
    done(vault.set(None, keys::PACE_UNITS_A_MINUTE, Setting::Int(3)), &keys::PACE_UNITS_A_MINUTE);
    vault.connect(Placement::BearerHeader, KEPT);
    let args = SearchArgs { account: Vault::account(), query: "herons".into(), count: None };
    let told: pack_mail::forms::SearchOutput = vault.owner(verbs::MESSAGE_SEARCH, &args, home());
    assert!(told.rests_until.is_some() && told.found == 0, "a search that listed nothing for want of units tells its rest: {told:?}");
    assert_eq!(requests_of(&vault, "/messages"), 0, "the listing was not asked for");
}

/// What a reply is routed by is part of what makes two messages one: the same words with another Reply-To, or in
/// another reply chain, are two records, so a later reply reads its own message's routing.
#[test]
fn messages_that_differ_in_reply_to_or_in_the_reply_chain_are_two() {
    let elsewhere = HERONS.replace("Subject:", "Reply-To: list@example.org\nSubject:");
    let chained = HERONS.replace("Subject:", "In-Reply-To: <m0@example.org>\nReferences: <m0@example.org>\nSubject:");
    let mut vault = copied(&[("r1", "INBOX", HERONS), ("r2", "INBOX", &elsewhere), ("r3", "INBOX", &chained)]);
    let record = |vault: &mut Vault, id: &str| state_of(vault, id).unwrap_or_else(|| panic!("the message {id} has its state row")).record;
    let (plain, other_reply_to, other_chain) = (record(&mut vault, "r1"), record(&mut vault, "r2"), record(&mut vault, "r3"));
    assert!(plain != other_reply_to && plain != other_chain && other_reply_to != other_chain, "another Reply-To and another reply chain: three messages");
}

/// A copy labelled as deleted at the service comes back while the change feed's history is lost: the listing that
/// follows the lost anchor names it again, the service's own answer says it is held outside the skipped labels,
/// and the copy is present again.
#[test]
fn a_copy_labelled_deleted_that_a_relist_names_again_is_present_again() {
    let mut vault = copied(&[("m1", "INBOX", HERONS), ("m2", "INBOX", INVOICE)]);
    relabels(&vault, "m1", &["TRASH"]);
    vault.fetch();
    assert_eq!(state_of(&mut vault, "m1").map(|state| state.state), Some(CopyState::DeletedAtService), "moved to Trash");
    {
        let mut far = vault.far.lock().expect("the mailbox");
        far.messages.iter_mut().find(|m| m.id == "m1").expect("m1").labels = vec!["INBOX".to_string()];
        far.history_from = 1_000;
    }
    vault.fetch();
    vault.far.lock().expect("the mailbox").history_from = 1;
    for _ in 0..3 {
        vault.fetch();
    }
    assert_eq!(state_of(&mut vault, "m1").map(|state| state.state), Some(CopyState::Present), "the listing named it again");
    assert_eq!(requests_of(&vault, "/messages/m1?format=raw"), 1, "its bytes are not read again");
}

/// A record two occurrences share is not forgotten while one of them is restored on the same page of the change
/// feed that deletes the other: every restoration of a page is staged before any of its deletes.
#[test]
fn a_record_one_occurrence_came_back_to_is_not_forgotten_for_another_that_left_on_the_same_page() {
    let mut vault = copied(&[("d1", "INBOX", HERONS)]);
    vault.far.lock().expect("the mailbox").arrives("d2", "INBOX", HERONS);
    vault.fetch();
    forget_when_the_service_deletes(&mut vault);
    relabels(&vault, "d1", &["TRASH"]);
    vault.fetch();
    assert_eq!(state_of(&mut vault, "d1").map(|state| state.state), Some(CopyState::DeletedAtService));
    relabels(&vault, "d1", &["INBOX"]);
    vault.far.lock().expect("the mailbox").deletes("d2");
    vault.fetch();
    assert!(vault.open_asks().is_empty(), "no delete of the record is asked: the restored occurrence points to it");
    assert_eq!((state_of(&mut vault, "d1").map(|state| state.state), state_of(&mut vault, "d2").map(|state| state.state)), (Some(CopyState::Present), Some(CopyState::DeletedAtService)));
    assert_eq!(vault.find("herons").len(), 1, "the record stays");
}

/// A page of the change feed whose label changes cost more than one window of the pace pays for is worked through
/// across firings: the progress inside the page is committed with the changes it covers, so each firing goes on
/// where the last one stopped, no label change is asked for twice, and the anchor moves when the page ends.
#[test]
fn a_page_of_the_change_feed_larger_than_one_window_is_worked_through_and_nothing_is_asked_twice() {
    let mut vault = copied(&[("m1", "INBOX", HERONS), ("m2", "INBOX", INVOICE), ("m3", "INBOX", &with_sheet("QUFBQQ=="))]);
    // The profile costs 1 unit, a page of the feed 2, a message's labels 5: 9 units a minute pay for one label
    // change a window.
    done(vault.set(None, keys::PACE_UNITS_A_MINUTE, Setting::Int(9)), &keys::PACE_UNITS_A_MINUTE);
    for id in ["m1", "m2", "m3"] {
        relabels(&vault, id, &["INBOX", "STARRED"]);
    }
    for _ in 0..4 {
        vault.fetch();
    }
    let cursor = cursor_of(&mut vault);
    assert_eq!((cursor.anchor.as_deref(), cursor.feed_done), (Some("103"), (0, 0)), "the page was applied to its end and the anchor moved: {cursor:?}");
    assert_eq!(requests_of(&vault, "format=minimal"), 3, "each label change was asked for once");
}

/// A file name cannot forge a line of the record. The record describes its attachments one a line, the fields a
/// tab apart; a name whose encoded word decodes to a line break and then the fields of another part is written
/// with a space for each control character. So the record describes the one attachment, where the plain name's
/// is, and the part the name made up (here the message's text) is "no such attachment", with the service asked
/// nothing, as before the name existed.
#[test]
fn an_attachments_file_name_with_a_line_break_describes_no_second_part() {
    // The encoded word decodes to "sheet.bin\n0\tforged\ttext/plain\t4".
    let forged = with_sheet("QUFBQQ==").replace("\"sheet.bin\"", "\"=?utf-8?B?c2hlZXQuYmluCjAJZm9yZ2VkCXRleHQvcGxhaW4JNA==?=\"");
    let plain = copied(&[("p1", "INBOX", &with_sheet("QUFBQQ=="))]).find("sheet").remove(0).message.attachments.remove(0);
    let mut vault = copied(&[("f1", "INBOX", &forged)]);
    let found = vault.find("sheet").remove(0).message;
    let described: Vec<(&str, &str)> = found.attachments.iter().map(|a| (a.part.as_str(), a.name.as_str())).collect();
    assert_eq!(described, [(plain.part.as_str(), "sheet.bin 0 forged text/plain 4")], "one attachment, and each control character of its name is a space");
    let before = vault.service.seen().len();
    let made_up = AttachmentRef { message: found.message, part: "0".into() };
    assert_eq!(refused(vault.owner_answer(verbs::ATTACHMENT_READ, &made_up, home())).word, words::NO_SUCH_ATTACHMENT, "the part the name made up is no saved description");
    assert_eq!(vault.service.seen().len(), before, "and the service is asked nothing for it");
    let bytes: Vec<u8> = vault.owner(verbs::ATTACHMENT_READ, &AttachmentRef { message: found.message, part: plain.part }, home());
    assert_eq!(bytes, b"AAAA", "the attachment itself still opens");
}

/// A step the service refuses with a word that lasts until a person mends its cause (the login was rotated to
/// another mailbox; a page of the change feed has an entry that names no message) counts what its requests cost and
/// rests for `mail.pace.rest_after_rate_limit_ms`: the cursor stays where it was, a firing inside the rest asks the
/// service nothing, and the first firing after it asks again.
#[test]
fn a_step_refused_with_a_word_that_lasts_counts_its_requests_and_rests() {
    let rest_of_three_firings = |vault: &mut Vault| done(vault.set(None, keys::PACE_REST_AFTER_RATE_LIMIT_MS, Setting::Int(3 * FETCH_EVERY as i64)), &keys::PACE_REST_AFTER_RATE_LIMIT_MS);
    // What the refused step and the firing after it leave: the cursor of the first, the requests of both.
    let refused_then_fired = |vault: &mut Vault| {
        let asked = vault.service.seen().len();
        vault.fetch();
        let cursor = cursor_of(vault);
        vault.fetch();
        (cursor, vault.service.seen().len() - asked)
    };
    let mut rotated = copied(&[("m1", "INBOX", HERONS)]);
    rest_of_three_firings(&mut rotated);
    rotated.far.lock().expect("the mailbox").opens = Some("zoe@example.com".into());
    let (cursor, asked) = refused_then_fired(&mut rotated);
    assert_eq!((cursor.refused_with.clone(), cursor.minute_units, cursor.anchor.as_deref(), asked), (Some(words::WRONG_MAILBOX), 1, Some("100"), 1), "the profile is counted and asked for once: {cursor:?}");
    assert!(cursor.rests_until.is_some(), "the account rests: {cursor:?}");
    rotated.fetch();
    rotated.fetch();
    assert_eq!(requests_of(&rotated, "/profile"), 3, "after the rest the step asks again: the first copy's profile, the refused step's, this one's");

    let mut unreadable = copied(&[("m1", "INBOX", HERONS)]);
    let page = json!({ "history": [{ "id": "7", "labelsAdded": [{ "labelIds": ["TRASH"] }] }], "historyId": "999" });
    let mut routes = vec![Route::new("GET", "/gmail/v1/users/me/history", move |_| Answer::new(200, page.to_string()))];
    routes.extend(crate::harness::routes(&unreadable.far));
    unreadable.service = Service::start(routes);
    unreadable.reopen();
    rest_of_three_firings(&mut unreadable);
    let (cursor, asked) = refused_then_fired(&mut unreadable);
    assert_eq!((cursor.refused_with.clone(), cursor.minute_units, cursor.anchor.as_deref(), asked), (Some(words::ANSWER_UNREADABLE), 3, Some("100"), 2), "the profile and the page are counted and asked for once: {cursor:?}");
    assert!(cursor.rests_until.is_some(), "the account rests: {cursor:?}");
}

/// The messages a page of the change feed adds are counted as they land: at a pace that pays for one message a
/// window, each firing lands the next one, a message that arrives between two firings is at the page's end and
/// lands last, no message is read twice, and the anchor moves when the page ends.
#[test]
fn messages_added_on_a_page_of_the_change_feed_land_one_a_window_and_none_is_read_twice() {
    let bird = |n: u32| HERONS.replace("fourteen", &format!("count{n}")).replace("m1@", &format!("a{n}@"));
    let mut vault = copied(&[("m1", "INBOX", HERONS)]);
    // The profile costs 1 unit, a page of the feed 2, a whole message 60: 70 units a minute pay for one message.
    done(vault.set(None, keys::PACE_UNITS_A_MINUTE, Setting::Int(70)), &keys::PACE_UNITS_A_MINUTE);
    for n in 1..=3 {
        vault.far.lock().expect("the mailbox").arrives(&format!("a{n}"), "INBOX", &bird(n));
    }
    vault.fetch();
    let cursor = cursor_of(&mut vault);
    assert_eq!((cursor.anchor.as_deref(), cursor.feed_done, vault.find("count1").len(), vault.find("count2").len()), (Some("100"), (1, 0), 1, 0), "one message landed and the page keeps its place: {cursor:?}");
    vault.far.lock().expect("the mailbox").arrives("a4", "INBOX", &bird(4));
    for _ in 0..3 {
        vault.fetch();
    }
    let cursor = cursor_of(&mut vault);
    assert_eq!((cursor.anchor.as_deref(), cursor.feed_done), (Some("104"), (0, 0)), "the page was applied to its end and the anchor moved: {cursor:?}");
    assert_eq!((1..=4).map(|n| vault.find(&format!("count{n}")).len()).collect::<Vec<_>>(), [1, 1, 1, 1], "each landed once");
    assert_eq!(requests_of(&vault, "format=raw"), 5, "the first copy's message and each added one were read once");
}

/// The change feed restores a copy labelled as deleted only when its record is still there, as the listing after a
/// lost anchor does: after the erase of the record, a label change that brings the message back at the service
/// leaves the copy's label as it is, and the service is asked nothing for it.
#[test]
fn a_copy_labelled_deleted_whose_record_was_erased_is_not_restored_by_the_change_feed() {
    let mut vault = copied(&[("m1", "INBOX", HERONS), ("m2", "INBOX", INVOICE)]);
    relabels(&vault, "m1", &["TRASH"]);
    vault.fetch();
    let labelled = state_of(&mut vault, "m1").expect("the copy's row");
    assert_eq!(labelled.state, CopyState::DeletedAtService, "moved to Trash");
    vault.erase(&record_key(RecordId(labelled.record)));
    let asked = requests_of(&vault, "/messages/m1?format=minimal");
    relabels(&vault, "m1", &["INBOX"]);
    vault.fetch();
    assert_eq!(state_of(&mut vault, "m1").map(|state| state.state), Some(CopyState::DeletedAtService), "a copy whose record is gone is not present again");
    assert_eq!(requests_of(&vault, "/messages/m1?format=minimal"), asked, "and the service is asked nothing for it");
    let cursor = cursor_of(&mut vault);
    assert!(cursor.refused_with.is_none() && cursor.anchor.as_deref() == Some("102"), "the step went through and the cursor moved: {cursor:?}");
}

/// A server's passing error is no lasting refusal: a 503 on the profile is counted, the account keeps a word of
/// its own for it (not the word of an answer that does not read), and it does not rest, so the next firing asks
/// again.
#[test]
fn a_servers_error_on_the_profile_is_counted_and_the_account_does_not_rest() {
    let mut vault = copied(&[("m1", "INBOX", HERONS)]);
    let unavailable = json!({ "error": { "code": 503, "message": "The service is currently unavailable.", "status": "UNAVAILABLE" } });
    let mut routes = vec![Route::new("GET", "/gmail/v1/users/me/profile", move |_| Answer::new(503, unavailable.to_string()))];
    routes.extend(crate::harness::routes(&vault.far));
    vault.service = Service::start(routes);
    vault.reopen();
    let asked = vault.service.seen().len();
    vault.fetch();
    let cursor = cursor_of(&mut vault);
    assert_eq!((cursor.refused_with.clone(), cursor.rests_until, cursor.minute_units, cursor.anchor.as_deref()), (Some(words::SERVICE_ERROR), None, 1, Some("100")), "the profile is counted, the word is the server's error and the account does not rest: {cursor:?}");
    vault.fetch();
    assert_eq!(vault.service.seen().len() - asked, 2, "the next firing asks the service again");
}
