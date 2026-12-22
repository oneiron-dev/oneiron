//! The rules of the old importer that the fetch step keeps (old `crates/oneiron/src/mail_pack/importer.rs`,
//! `landing.rs`, `provider_delete.rs`, `gmail.rs`; the open pull requests 7782, 7973 and 7974 of the old
//! repository): what makes two messages one, what a duplicate, a label change, a lost anchor and a delete leave in
//! the copy's state, whose accounts a call by hand reaches, what counts against the pace, and how the service's
//! refusals read. Every test goes through the real Gate against the Gmail-shaped service on this machine's loopback,
//! or reads the wire's pure readers.


use core_gate::core_body::part_a::setting::{
    READ_AT_ROW, RowSlot, RowSlotValue, SET_AT_ROW, ValueInForce,
};
use core_gate::core_body::part_b::secret::{PutArgs, PutDone};
use core_memory::{Held, lineage_held};
use core_pack_api::FarAnswer;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value as Setting;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::store::RowKey;
use core_secret::broker::{Binding, Destination, Placement};
use crate::harness::*;
use pack_mail::forms::{ConnectArgs, CopyState, CursorRow, FetchOutput, MessageStateRow};
use pack_mail::wire::gmail;
use pack_mail::{JOB_FETCH, SERVICE_GMAIL, account_id, keys, kinds, verbs, words};
use serde_json::{Value, json};

pub(crate) const HERONS: &str = "From: Bob <bob@example.org>\nTo: ann@example.com\nSubject: Heron count at the lake\nMessage-ID: <m1@example.org>\nDate: Tue, 01 Dec 2026 10:00:00 +0000\n\nWe counted fourteen herons at the north shore this morning.\n";
const INVOICE: &str = "From: carol@example.org\nTo: ann@example.com\nSubject: Invoice for the boat repair\nMessage-ID: <m2@example.org>\nDate: Tue, 01 Dec 2026 11:00:00 +0000\n\nThe keel repair comes to 300. Pay by Friday.\n";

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

/// The account's own service is the source of what it gave: such a message is written from the account's row and from
/// nothing else. A message of an archive names no account, though its headers name the same address: a person handed
/// the file in. So a member of the place finds both, each once, also through a disconnect and a new connect, which leave
/// the level set at the row; and the erase of the account's row takes what its service gave and leaves the archive's.
#[test]
fn fetched_mail_names_its_account_and_archive_mail_names_none_through_a_disconnect_and_an_erase() {
    use pack_mail::forms::{
        AccountRef, AccountSeen, FindQuery, ImportArgs, ImportOutput, MessageFound,
    };
    let mut vault = copied(&[("m1", "INBOX", HERONS)]);
    let bytes = format!("From MAILER-DAEMON Tue Dec  1 12:00:00 2026\n{INVOICE}\n");
    let archive = ImportArgs {
        account: Vault::account(),
        archive: "old.mbox".into(),
        from: 0,
        bytes: bytes.replace('\n', "\r\n").into_bytes(),
    };
    let imported: ImportOutput = vault.owner(verbs::ARCHIVE_IMPORT, &archive, home());
    assert_eq!(imported.landed, 1);

    let account = RowKey::by_id(kinds::TABLE_ACCOUNT, Vault::account());
    for (words, sources) in [("herons", vec![account.clone()]), ("keel", Vec::new())] {
        let record = record_key(RecordId(vault.find(words)[0].message.message));
        let named = match lineage_held(&vault.host().gate().store_snapshot(), &record) {
            Held::Ground => Vec::new(),
            Held::Lineage(lineage) => lineage.written_from.into_iter().collect(),
            Held::Unreadable => panic!("the sources of {words} do not read"),
        };
        assert_eq!(named, sources, "{words}");
    }

    let at = RowSlot {
        key: keys::SOURCE_LEVEL,
        kind: kinds::ACCOUNT,
        row: account.clone(),
        person: None,
    };
    let trusted = Setting::Name(Name::new("trusted"));
    let set = RowSlotValue {
        at: at.clone(),
        value: trusted.clone(),
    };
    done(vault.owner_answer(SET_AT_ROW, &set, home()), &SET_AT_ROW);
    let member = vault.let_in("a member of the place", Some(home()));
    let off = AccountRef {
        account: Vault::account(),
    };
    let off: AccountSeen = vault.owner(verbs::ACCOUNT_DISCONNECT, &off, home());
    assert!(!off.connected);
    vault.connect(Placement::BearerHeader, KEPT);
    vault.fetch();
    let level: ValueInForce = vault.owner(READ_AT_ROW, &at, home());
    assert_eq!(level.value, trusted);
    for words in ["herons", "keel"] {
        let query = FindQuery {
            words: words.into(),
            count: None,
        };
        let found: Vec<MessageFound> =
            vault.done_by(Some(member), verbs::MESSAGE_FIND, &query, home());
        assert_eq!(found.len(), 1, "{words}");
    }

    vault.erase(&account);
    assert_eq!(
        (vault.find("herons").len(), vault.find("keel").len()),
        (0, 1)
    );
}
