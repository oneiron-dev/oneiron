//! Gate G2: the mail pack through the base host against a controlled, Gmail-shaped mail service on this machine's
//! loopback. One test per sentence of the gate, named as the sentence, and one test that runs the whole path in
//! one vault in order. Every act goes through `Host::open`, `call` and `tick`: no Grant is given by hand and no
//! hold is lifted by hand.


use core_gate::types::{CallAnswer};
use core_secret::broker::{Destination, Placement};
use crate::harness::*;
use pack_mail::{verbs};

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

/// The copy leaves Trash out. A person who asks the service for it by name gets it: the search lands what it finds.
#[test]
fn a_search_that_names_the_trash_lands_what_the_copy_left_out() {
    let mut vault = with_the_mailbox_imported();
    assert!(
        vault.find("jackpot").is_empty(),
        "the copy does not bring the trash"
    );
    let search = pack_mail::forms::SearchArgs {
        account: Vault::account(),
        query: "in:trash jackpot".into(),
        count: None,
    };
    let found: pack_mail::forms::SearchOutput = vault.owner(verbs::MESSAGE_SEARCH, &search, home());
    assert_eq!((found.found, found.landed), (1, 1));
    assert_eq!(vault.find("jackpot").len(), 1);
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
