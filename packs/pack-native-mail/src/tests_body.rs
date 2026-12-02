//! The entries as values (what the Gate cannot carry yet, G19 and G27): a scripted core answers each read as the
//! server's interface does and records every request the body hands it. It proves the order of the old driver
//! (session, domain, account, make), the no-blind-retry rule (a make only when the server holds no account; its
//! answer is `unknown`; `prove` never reads an empty query as "not held"), the adoption of the derived mailbox only,
//! the reference checked at `prove`, and a `release` that sends nothing. No sentence of the gate is PASSED here.

use crate::forms::*;
use crate::{body, entries, keys, server_port};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, HolderKind};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{BlobHash, ByteRange, Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, CompiledBody, CoreCalls, FarAnswer, InnerCall, PortAnswer, PortCall, RequestFrame, RequestKey, SettingsInForce};
use serde_json::{Value as Json, json};
use std::cell::RefCell;

const SERVER: &str = "mail.example.test";
/// The management account of the signed-in login, as the server's session names it: not `0`.
const MANAGER: &str = "c7";

fn id(text: &str) -> Id {
    Id::of(Purpose::new("nativemail.test"), &[text.as_bytes()])
}

/// The server's state the scripted core answers from: the name of its one standing account (id `a1`), if any.
struct Scripted {
    account: Option<String>,
    /// The server's id of that account (`a1`; another: the account was replaced since).
    account_id: &'static str,
    /// The server lists a second eligible domain beside `example.test`.
    second_domain: bool,
    /// The login's key opens the session but it is no member of the management account the session names.
    member: bool,
    /// The server clamps every query page to this many ids and names the effective `limit` (MED 5).
    page_at_most: Option<usize>,
    sent: RefCell<Vec<(Name, RequestFrame)>>,
}

fn scripted(account: Option<&str>) -> Scripted {
    Scripted { account: account.map(str::to_string), account_id: "a1", second_domain: false, member: true, page_at_most: None, sent: RefCell::default() }
}

fn reply(method: &str, result: Json) -> FarAnswer {
    let body = serde_json::to_vec(&json!({ "methodResponses": [[method, result, "mail"]], "sessionState": "0" })).unwrap();
    FarAnswer { status: 200, body, ..FarAnswer::default() }
}

impl Scripted {
    /// The answers of the server's 0.16 JMAP interface, in the shapes the old driver read.
    fn answer(&self, frame: &RequestFrame) -> FarAnswer {
        if frame.method == "GET" && frame.path != crate::wire::SESSION_PATH {
            // The server's `/.well-known/jmap` redirects (release 0.16.0, `crates/http/src/request.rs`).
            return FarAnswer { status: 307, ..FarAnswer::default() };
        }
        if frame.method == "GET" {
            // The server's session shape (HIGH 1 of the third reading, by the second reader's citation of release
            // 0.16.0 `crates/jmap/src/api/session.rs` 31-58, 92-115, not read by this run): the management capability
            // is on the signed-in account (`c7`, not `0`) and in `primaryAccounts`, never at the top level.
            let caps = json!({ "urn:ietf:params:jmap:core": {}, "urn:ietf:params:jmap:mail": {}, "urn:ietf:params:jmap:submission": {} });
            let account = json!({ "name": "admin", "isPersonal": true, "isReadOnly": false, "accountCapabilities": { "urn:ietf:params:jmap:mail": {}, "urn:stalwart:jmap": {} } });
            let primary = json!({ "urn:ietf:params:jmap:mail": MANAGER, "urn:stalwart:jmap": MANAGER });
            let body = serde_json::to_vec(&json!({ "capabilities": caps, "accounts": { MANAGER: account }, "primaryAccounts": primary, "apiUrl": format!("https://{SERVER}/jmap/"), "downloadUrl": "/d" })).unwrap();
            return FarAnswer { status: 200, body, ..FarAnswer::default() };
        }
        let asked: Json = serde_json::from_slice(&frame.body).unwrap();
        let method = asked["methodCalls"][0][0].as_str().unwrap().to_string();
        // A registry call on an account the login is no member of (no impersonation): `forbidden` (by the second
        // reader's citation of release 0.16.0 `crates/jmap/src/api/auth.rs` 31-39, not read by this run).
        if !self.member || asked["methodCalls"][0][1]["accountId"] != MANAGER {
            return reply("error", json!({ "type": "forbidden" }));
        }
        // A page clamped below the asked limit names its effective `limit` (by the second reader's citation of release
        // 0.16.0 `crates/jmap/src/api/query.rs` 33-65, not read by this run).
        let page = |ids: Vec<&str>| match self.page_at_most {
            Some(most) => json!({ "ids": ids.into_iter().take(most).collect::<Vec<_>>(), "limit": most }),
            None => json!({ "ids": ids }),
        };
        match method.as_str() {
            "x:Domain/query" => reply(&method, page(if self.second_domain { vec!["d1", "d2"] } else { vec!["d1"] })),
            "x:Domain/get" => {
                let mut list = vec![json!({ "id": "d1", "name": "example.test", "isEnabled": true, "catchAllAddress": null, "memberTenantId": null })];
                if self.second_domain {
                    list.push(json!({ "id": "d2", "name": "other.example.test", "isEnabled": true, "catchAllAddress": null, "memberTenantId": null }));
                }
                reply(&method, json!({ "list": list }))
            }
            "x:Account/query" => reply(&method, json!({ "ids": if self.account.as_ref() == asked["methodCalls"][0][1]["filter"]["name"].as_str().map(str::to_string).as_ref() { json!([self.account_id]) } else { json!([]) } })),
            "x:Account/get" => reply(&method, json!({ "list": [{ "id": self.account_id, "name": self.account, "domainId": "d1", "@type": "User", "memberTenantId": null }] })),
            _ => reply("error", json!({ "type": "unknownMethod" })),
        }
    }
}

struct NoRows;
impl View for NoRows {
    fn get(&self, _: &RowKey) -> Option<Row> {
        None
    }
    fn scan(&self, _: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
        Vec::new()
    }
    fn seq(&self) -> u64 {
        0
    }
}

impl CoreCalls for Scripted {
    fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
        InnerCall::Refused(Refusal::new(Name::new("identity.no_such_entry"), format!("no verb {verb} here")))
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    fn call_port(&self, call: &PortCall, request: &[u8], _: Option<&core_pack_api::BoundEnvelope>) -> PortAnswer {
        let frame = RequestFrame::read(request).expect("the body hands the core a request frame");
        self.sent.borrow_mut().push((call.operation.clone(), frame.clone()));
        if call.operation == server_port::READ { PortAnswer::Answered(self.answer(&frame).encode()) } else { PortAnswer::Journalled(RequestKey { act: id("act"), number: 0 }) }
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        Err(Refusal::new(Name::new("identity.no_such_entry"), "no bytes here"))
    }
    fn read_blob(&self, _: &dyn View, _: &RowKey, _: &BlobHash, _: ByteRange) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(Name::new("identity.no_such_entry"), "no bytes here"))
    }
    fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
        &core_memory::narrowed::NarrowedMemory
    }
}

fn call<T: serde::Serialize>(core: &Scripted, entry: Name, request: &T) -> Result<core_pack_api::Answer, Refusal> {
    call_at(SERVER, core, entry, request)
}

/// The entry called with `nativemail.server` naming `server`.
fn call_at<T: serde::Serialize>(server: &str, core: &Scripted, entry: Name, request: &T) -> Result<core_pack_api::Answer, Refusal> {
    call_set(server, core, entry, request, &[])
}

/// The entry answered with more keys set beside `nativemail.server`.
fn run_with<T: serde::Serialize, A: serde::de::DeserializeOwned>(core: &Scripted, entry: Name, request: &T, more: &[(Name, &str)]) -> A {
    postcard::from_bytes(&call_set(SERVER, core, entry, request, more).expect("the entry answers").output).expect("the port's form")
}

fn call_set<T: serde::Serialize>(server: &str, core: &Scripted, entry: Name, request: &T, more: &[(Name, &str)]) -> Result<core_pack_api::Answer, Refusal> {
    let owner = Holder { kind: HolderKind::Person, id: id("owner") };
    let settings: SettingsInForce = [(keys::SERVER, Value::Text(server.into()))].into_iter().chain(more.iter().map(|(k, v)| (k.clone(), Value::Text(v.to_string())))).collect();
    let place = Place::whole_world(id("home"));
    let cx = ActContext { actor: owner, for_whom: owner, place, settings, at: Moment(1), act: id("act"), scope: ScopeValue::nothing(owner.id, Moment(1)) };
    let input = ActInput { args: postcard::to_allocvec(request).unwrap(), ..ActInput::default() };
    body().call(&entry, &cx, &NoRows, &postcard::to_allocvec(&input).unwrap(), core)
}

fn run<T: serde::Serialize, A: serde::de::DeserializeOwned>(core: &Scripted, entry: Name, request: &T) -> A {
    let answer = call(core, entry, request).expect("the entry answers the port's form");
    postcard::from_bytes(&answer.output).expect("the port's form")
}

fn methods(core: &Scripted) -> Vec<(Name, String)> {
    let method = |f: &RequestFrame| if f.body.is_empty() { f.path.clone() } else { serde_json::from_slice::<Json>(&f.body).unwrap()["methodCalls"][0][0].as_str().unwrap().to_string() };
    core.sent.borrow().iter().map(|(op, f)| (op.clone(), method(f))).collect()
}

fn derived() -> String {
    crate::wire::derived_local_part(id("identity-1"))
}

fn provision(local: &str) -> ProvisionRequest {
    ProvisionRequest { key: id("request-1"), identity: id("identity-1"), platform: PLATFORM_EMAIL, address: format!("{local}@example.test"), shape: AddressShape::OwnAddress, speaks_for: id("agent-1") }
}

fn prove(local: &str, reference: Vec<u8>) -> ProveRequest {
    ProveRequest { key: id("request-1"), identity: id("identity-1"), platform: PLATFORM_EMAIL, address: format!("{local}@example.test"), reference }
}

fn reference(server: &str, account: &str) -> Vec<u8> {
    postcard::to_allocvec(&MailboxReference { server: server.into(), account: account.into() }).unwrap()
}

/// HIGH 1 of the reading: the session is read at the server's own session path (no redirecting path is asked), the
/// make's answer is `Unknown` with the binding known before it left (the server; the account not yet read).
#[test]
fn the_provision_reads_session_domain_and_account_then_journals_one_make() {
    let core = scripted(None);
    let answered: Provisioned = run(&core, entries::PROVISION, &provision(&derived()));
    assert_eq!(answered, Provisioned::Unknown { reference: reference(SERVER, "") }, "the make's outcome is asked through prove");
    let order = [(server_port::READ, "/jmap/session"), (server_port::READ, "x:Domain/query"), (server_port::READ, "x:Domain/get"), (server_port::READ, "x:Account/query"), (server_port::MAKE, "x:Account/set")];
    assert_eq!(methods(&core), order.map(|(op, m)| (op, m.to_string())).to_vec());
    // Every request goes to the server the key names, on the path its own session answered, with its kept login.
    assert!(core.sent.borrow().iter().all(|(_, f)| f.host == SERVER && f.login.as_ref().map(|l| l.destination.host.as_str()) == Some(SERVER)));
    assert!(core.sent.borrow().iter().skip(1).all(|(_, f)| f.path == "/jmap"));
    assert!(core.sent.borrow().iter().all(|(_, f)| f.path != "/.well-known/jmap"), "the redirecting path is asked nowhere");
}

/// HIGH 2 of the third reading: the signed-in login's management account is `c7` (no impersonation): every read and
/// the one make name it, and the make's creation id is the request key's.
#[test]
fn every_registry_call_names_the_management_account_the_session_gave() {
    let core = scripted(None);
    let _: Provisioned = run(&core, entries::PROVISION, &provision(&derived()));
    let posts: Vec<Json> = core.sent.borrow().iter().skip(1).map(|(_, f)| serde_json::from_slice(&f.body).unwrap()).collect();
    assert_eq!(posts.len(), 4, "domain query, domain get, account query, make");
    assert!(posts.iter().all(|p| p["methodCalls"][0][1]["accountId"] == MANAGER), "{posts:?}");
    assert!(posts[3]["methodCalls"][0][1]["create"].get(crate::wire::creation_id(id("request-1"))).is_some());
}

/// HIGH 2: a key that opens the session but is no member of the management account ends in the pack's word: the
/// login cannot manage accounts on this server (`not_manager`); nothing is made.
#[test]
fn a_login_that_is_no_member_of_the_management_account_makes_nothing() {
    let core = Scripted { member: false, ..scripted(None) };
    let answered: Provisioned = run(&core, entries::PROVISION, &provision(&derived()));
    assert_eq!(answered, Provisioned::Failed { reason: "not_manager".into() });
    assert!(core.sent.borrow().iter().all(|(op, _)| *op == server_port::READ), "nothing is made");
}

/// The make landed and its answer was lost: the server holds the derived account. A provision asked again finds it,
/// journals no make and hands back the server and the account; prove with the `Unknown` reference proves it.
#[test]
fn a_provision_asked_again_finds_the_derived_account_and_journals_no_make() {
    let core = scripted(Some(&derived()));
    let again: Provisioned = run(&core, entries::PROVISION, &provision(&derived()));
    assert_eq!(again, Provisioned::Held { login: None, reference: reference(SERVER, "a1") });
    let proved: Proved = run(&core, entries::PROVE, &prove(&derived(), reference(SERVER, "")));
    assert_eq!(proved, Proved::Held { login: None, reference: reference(SERVER, "a1") }, "Held hands back the account checked");
    assert!(core.sent.borrow().iter().all(|(op, _)| *op == server_port::READ), "no second make leaves");
    // The make never landed: an empty query is no proof the server holds nothing, so prove cannot tell.
    let unproved: Proved = run(&scripted(None), entries::PROVE, &prove(&derived(), reference(SERVER, "")));
    assert_eq!(unproved, Proved::CannotTell);
}

/// HIGH 3 of the third reading: `prove` of an `Unknown` make hands back the reference of the account it checked; the
/// offerer keeps it, and a later `prove` with it REFUSES another account found at the same derived address (the
/// first was replaced): the pack's word, nothing held.
#[test]
fn prove_hands_back_the_checked_account_and_refuses_its_replacement_later() {
    let core = scripted(Some(&derived()));
    let Proved::Held { reference: kept, .. } = run(&core, entries::PROVE, &prove(&derived(), reference(SERVER, ""))) else { panic!("the derived account stands") };
    assert_eq!(postcard::from_bytes::<MailboxReference>(&kept).unwrap(), MailboxReference { server: SERVER.into(), account: "a1".into() });
    let replaced = Scripted { account_id: "a9", ..scripted(Some(&derived())) };
    let refusal = call(&replaced, entries::PROVE, &prove(&derived(), kept)).unwrap_err();
    assert_eq!(refusal.word, crate::body::OTHER_MAILBOX);
    assert!(refusal.why.contains("not the one that was made"), "{}", refusal.why);
}

/// HIGH 2 of the reading: a local part that is not the one derived for the identity is refused with the pack's word
/// before anything is read, and no make is journalled; a standing account of that name is never adopted.
#[test]
fn a_provision_of_a_name_that_is_not_derived_is_refused_before_any_make() {
    let core = scripted(None);
    let refusal = call(&core, entries::PROVISION, &provision("agent")).unwrap_err();
    assert_eq!(refusal.word, crate::body::NAME_NOT_DERIVED);
    assert!(core.sent.borrow().is_empty(), "nothing is read and no make is journalled");
    let standing = scripted(Some("agent"));
    assert_eq!(call(&standing, entries::PROVISION, &provision("agent")).unwrap_err().word, crate::body::NAME_NOT_DERIVED);
    assert!(standing.sent.borrow().is_empty());
}

/// HIGH 3 of the reading: `prove` with an EMPTY reference never answers `Held` (nothing binds the mailbox to a
/// server) and reads nothing; after `nativemail.server` changed between the provision and the prove, the `Unknown`
/// reference names the old server and is refused before any read, though the new server holds a matching mailbox.
#[test]
fn prove_never_holds_with_no_reference_nor_on_a_server_changed_since_the_make() {
    let core = scripted(Some(&derived()));
    let empty: Proved = run(&core, entries::PROVE, &prove(&derived(), Vec::new()));
    assert_eq!(empty, Proved::CannotTell);
    assert!(core.sent.borrow().is_empty(), "nothing is read for an empty reference");
    let made: Provisioned = run(&scripted(None), entries::PROVISION, &provision(&derived()));
    let Provisioned::Unknown { reference: kept } = made else { panic!("a make whose outcome is not read: {made:?}") };
    let moved = call_at("mail.new.example.test", &core, entries::PROVE, &prove(&derived(), kept)).unwrap_err();
    assert_eq!(moved.word, crate::body::OTHER_MAILBOX);
    assert!(core.sent.borrow().is_empty(), "nothing is read on the new server");
}

/// MED 5 of the reading: a server whose list holds a second eligible domain gives no domain; nothing is made.
#[test]
fn a_server_with_two_eligible_domains_makes_nothing() {
    let core = Scripted { second_domain: true, ..scripted(None) };
    let answered: Provisioned = run(&core, entries::PROVISION, &provision(&derived()));
    assert_eq!(answered, Provisioned::Failed { reason: "domain_unfit".into() });
    assert!(core.sent.borrow().iter().all(|(op, _)| *op == server_port::READ), "nothing is made");
}

/// MED 5 of the third reading: a server that clamps its query page to one id while it holds two eligible domains
/// answers a page that may be cut short: no domain is taken and nothing is made; with `nativemail.domain` bound and
/// a whole page the bound domain is taken beside another eligible one.
#[test]
fn a_server_that_clamps_its_query_page_makes_nothing() {
    let clamped = Scripted { second_domain: true, page_at_most: Some(1), ..scripted(None) };
    let answered: Provisioned = run(&clamped, entries::PROVISION, &provision(&derived()));
    assert_eq!(answered, Provisioned::Failed { reason: "domain_unfit".into() });
    assert!(clamped.sent.borrow().iter().all(|(op, _)| *op == server_port::READ), "nothing is made");
    let bound = Scripted { second_domain: true, ..scripted(None) };
    let made: Provisioned = run_with(&bound, entries::PROVISION, &provision(&derived()), &[(keys::DOMAIN, "example.test")]);
    assert!(matches!(made, Provisioned::Unknown { .. }), "{made:?}");
    let other: Provisioned = run_with(&scripted(None), entries::PROVISION, &provision(&derived()), &[(keys::DOMAIN, "other.example.test")]);
    assert_eq!(other, Provisioned::Failed { reason: "domain_unfit".into() }, "the asked domain is not the bound one");
}

/// Old `stalwart.rs` (`mailbox`, `provision`): a mailbox outside the configured instance is refused. A reference of
/// another server is refused before anything is sent; another account of the name is refused after the read-back.
#[test]
fn prove_refuses_a_mailbox_of_another_server_or_account_with_the_packs_word() {
    let core = scripted(Some(&derived()));
    let other_server = call(&core, entries::PROVE, &prove(&derived(), reference("mail.other.test", "a1"))).unwrap_err();
    assert_eq!(other_server.word, crate::body::OTHER_MAILBOX);
    assert!(core.sent.borrow().is_empty(), "nothing is sent for another server");
    let other_account = call(&core, entries::PROVE, &prove(&derived(), reference(SERVER, "a7"))).unwrap_err();
    assert_eq!(other_account.word, crate::body::OTHER_MAILBOX);
    assert!(core.sent.borrow().iter().all(|(op, _)| *op == server_port::READ));
}

/// HIGH 1 of the reading: no close that keeps the mailbox is known, so `release` sends nothing and answers the
/// port's word for a step not given.
#[test]
fn release_sends_nothing_and_answers_not_offered() {
    let core = scripted(Some(&derived()));
    let asked = ReleaseRequest { key: id("request-2"), identity: id("identity-1"), platform: PLATFORM_EMAIL, address: format!("{}@example.test", derived()), hold_until: None, reference: reference(SERVER, "a1") };
    assert_eq!(call(&core, entries::RELEASE, &asked).unwrap_err().word, port::NOT_OFFERED);
    assert!(core.sent.borrow().is_empty());
}

/// MED 7 of the third reading: the far side's answer to the make is read at the outcome entry, never taken by its
/// status: an HTTP 200 whose `notCreated` holds the creation (the name and domain taken) made nothing; `created` with
/// an id made the account; a set error, a status that is no success, or an answer not read made nothing. The entry
/// keeps no row and calls nothing.
#[test]
fn the_makes_answer_is_read_and_a_200_with_not_created_made_nothing() {
    let creation = crate::wire::creation_id(id("request-1"));
    let told = |far: FarAnswer| core_pack_api::OutcomeTold { act: id("act"), request: 0, port: server_port::PORT, outcome: core_pack_api::OutsideOutcome::Sent { answer: far.encode() } };
    let set = |result: Json| reply("x:Account/set", result);
    let cases = [
        (set(json!({ "accountId": MANAGER, "created": { &creation: { "id": "a1" } } })), MakeRead::Created { account: "a1".into() }),
        (set(json!({ "accountId": MANAGER, "notCreated": { &creation: { "type": "primaryKeyViolation" } } })), MakeRead::NotCreated { reason: "primaryKeyViolation".into() }),
        (set(json!({ "accountId": MANAGER, "created": { "mailbox": { "id": "a1" } } })), MakeRead::NotCreated { reason: "unreadable".into() }),
        (set(json!({ "accountId": MANAGER, "created": { &creation: {} } })), MakeRead::NotCreated { reason: "unreadable".into() }),
        (reply("error", json!({ "type": "forbidden" })), MakeRead::NotCreated { reason: "not_manager".into() }),
        (FarAnswer { status: 503, ..FarAnswer::default() }, MakeRead::NotCreated { reason: "unavailable".into() }),
    ];
    let core = scripted(None);
    for (far, want) in cases {
        let read: MakeRead = run(&core, entries::MAKE_OUTCOME, &told(far));
        assert_eq!(read, want);
    }
    let unconfirmed = core_pack_api::OutcomeTold { outcome: core_pack_api::OutsideOutcome::NotConfirmed, ..told(FarAnswer::default()) };
    assert_eq!(run::<_, MakeRead>(&core, entries::MAKE_OUTCOME, &unconfirmed), MakeRead::NoAnswer);
    assert!(core.sent.borrow().is_empty(), "the outcome entry sends nothing");
    let d = crate::declaration();
    let provision = d.verbs.iter().find(|v| v.name == entries::PROVISION).unwrap();
    let entry = d.verbs.iter().find(|v| v.name == entries::MAKE_OUTCOME).unwrap();
    assert_eq!(provision.on_outcome, Some(entries::MAKE_OUTCOME));
    assert!(entry.callers == core_pack_api::Callers::CoreOnly && matches!(entry.access, core_pack_api::Access::Read), "only the core calls it; it writes nothing");
}
