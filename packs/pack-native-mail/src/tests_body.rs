//! The entries as values (what the gate doors do not reach: answers the stand-in does not give, G27): a scripted core answers each read as the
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

/// The server's kept login as `nativemail.login` holds it: the hex of a made-up id's stored form.
fn login_text() -> String {
    core_pack_api::base::hex::encode(&id("server-login").to_stored())
}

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
    /// Every call of the offerer's `make_told`: the filler named and the request's bytes.
    told: RefCell<Vec<(Option<Name>, Vec<u8>)>>,
    /// The offerer refuses `make_told` with this word.
    told_refused: Option<Name>,
}

fn scripted(account: Option<&str>) -> Scripted {
    Scripted { account: account.map(str::to_string), account_id: "a1", second_domain: false, member: true, page_at_most: None, sent: RefCell::default(), told: RefCell::default(), told_refused: None }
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
        if call.port == port::PROVIDER {
            self.told.borrow_mut().push((call.filler.clone(), request.to_vec()));
            return self.told_refused.clone().map_or(PortAnswer::Answered(Vec::new()), |word| PortAnswer::Refused(Refusal::new(word, "the offerer refuses")));
        }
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
    let settings: SettingsInForce = [(keys::SERVER, Value::Text(server.into())), (keys::LOGIN, Value::Text(login_text()))].into_iter().chain(more.iter().map(|(k, v)| (k.clone(), Value::Text(v.to_string())))).collect();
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
/// status: `created` with an id made the account; an HTTP 200 whose `notCreated` holds the creation, and a call the
/// server refused as a whole, are read with the server's word; a creation of another wire, a partial failure, a
/// status that is no success or an answer not read are read with the fault's word. With no row of the make the
/// entry changes no row and calls nothing.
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
        (reply("error", json!({ "type": "forbidden" })), MakeRead::NotCreated { reason: "forbidden".into() }),
        (reply("error", json!({ "type": "serverPartialFail" })), MakeRead::NotCreated { reason: "refused".into() }),
        (FarAnswer { status: 503, ..FarAnswer::default() }, MakeRead::NotCreated { reason: "unavailable".into() }),
    ];
    let core = scripted(None);
    for (far, want) in cases {
        let read: MakeRead = run(&core, entries::MAKE_OUTCOME, &told(far));
        assert_eq!(read, want);
    }
    let unconfirmed = core_pack_api::OutcomeTold { outcome: core_pack_api::OutsideOutcome::NotConfirmed, ..told(FarAnswer::default()) };
    assert_eq!(run::<_, MakeRead>(&core, entries::MAKE_OUTCOME, &unconfirmed), MakeRead::NoAnswer);
    assert!(core.sent.borrow().is_empty() && core.told.borrow().is_empty(), "with no row of the make nothing is sent and nothing is told");
    let d = crate::declaration();
    let provision = d.verbs.iter().find(|v| v.name == entries::PROVISION).unwrap();
    let entry = d.verbs.iter().find(|v| v.name == entries::MAKE_OUTCOME).unwrap();
    assert_eq!(provision.on_outcome, Some(entries::MAKE_OUTCOME));
    assert_eq!(entry.callers, core_pack_api::Callers::CoreOnly, "only the core calls it");
    assert!(entry.ports.iter().any(|c| c.port == port::PROVIDER && c.operation == port::MAKE_TOLD), "it declares the call of the offerer's `make_told`");
}

/// A view that keeps the rows the entries' batches put (the Gate's commit, as values).
#[derive(Default)]
struct Kept(RefCell<std::collections::BTreeMap<Vec<u8>, (RowKey, Row)>>);
impl Kept {
    fn apply(&self, batch: &core_pack_api::rows::store::Batch) {
        let stamp = core_pack_api::rows::store::Stamp { who: id("pack"), when: Moment(1), basis: id("act"), machine: id("machine") };
        for want in &batch.wants {
            match want {
                core_pack_api::rows::store::Want::Put(draft) => {
                    let (key, row) = draft.clone().stamped(&stamp);
                    self.0.borrow_mut().insert([key.table.as_str().as_bytes(), &key.key].concat(), (key, row));
                }
                core_pack_api::rows::store::Want::Delete(key) => {
                    self.0.borrow_mut().remove(&[key.table.as_str().as_bytes(), &key.key].concat());
                }
                _ => {}
            }
        }
    }
}
impl View for Kept {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.borrow().get(&[key.table.as_str().as_bytes(), &key.key].concat()).map(|(_, row)| row.clone())
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.0.borrow().values().filter(|(key, _)| &key.table == table && key.key.starts_with(prefix)).map(|(key, row)| (key.key.clone(), row.clone())).collect()
    }
    fn seq(&self) -> u64 {
        0
    }
}

/// The entry with rows kept between calls.
fn call_kept<T: serde::Serialize>(core: &Scripted, view: &Kept, entry: Name, request: &T) -> core_pack_api::Answer {
    try_kept(core, view, entry, request).expect("the entry answers")
}

/// The entry with rows kept between calls: its answer (its batch applied) or its refusal.
fn try_kept<T: serde::Serialize>(core: &Scripted, view: &Kept, entry: Name, request: &T) -> Result<core_pack_api::Answer, Refusal> {
    let owner = Holder { kind: HolderKind::Person, id: id("owner") };
    let settings: SettingsInForce = [(keys::SERVER, Value::Text(SERVER.into())), (keys::LOGIN, Value::Text(login_text()))].into_iter().collect();
    let cx = ActContext { actor: owner, for_whom: owner, place: Place::whole_world(id("home")), settings, at: Moment(1), act: id("act"), scope: ScopeValue::nothing(owner.id, Moment(1)) };
    let input = ActInput { args: postcard::to_allocvec(request).unwrap(), ..ActInput::default() };
    let answer = body().call(&entry, &cx, view, &postcard::to_allocvec(&input).unwrap(), core)?;
    view.apply(&answer.batch);
    Ok(answer)
}

/// The core's telling of the make's outcome: the request the scripted core journalled (act `act`, number 0).
fn outcome(result: Json) -> core_pack_api::OutcomeTold {
    core_pack_api::OutcomeTold { act: id("act"), request: 0, port: server_port::PORT, outcome: core_pack_api::OutsideOutcome::Sent { answer: reply("x:Account/set", result).encode() } }
}

/// What the offerer was told, read with the REAL offerer's form (`pack_channel_identity::forms::MakeTold`).
fn told_to_offerer(core: &Scripted) -> Vec<pack_channel_identity::forms::MakeTold> {
    core.told.borrow().iter().map(|(filler, bytes)| {
        assert_eq!(filler.as_ref(), Some(&pack_channel_identity::PACK), "the offerer fills `make_told`");
        postcard::from_bytes(bytes).expect("the offerer's form")
    }).collect()
}

/// Line 1 of mend run 8 (the lead's ruling on the row no erase reaches): the server's `created` for this wire's
/// creation is told to the offerer as made, under the make key; the read is the entry's answer, and the make's row,
/// which names no account (the server of now only), is DELETED in that same commit. A `provision` asked again under
/// the key then reads the server back, as `prove` does.
#[test]
fn a_made_make_is_told_and_its_row_naming_no_account_is_deleted_in_that_commit() {
    let (core, view) = (scripted(None), Kept::default());
    let first: Provisioned = postcard::from_bytes(&call_kept(&core, &view, entries::PROVISION, &provision(&derived())).output).unwrap();
    assert_eq!(first, Provisioned::Unknown { reference: reference(SERVER, "") });
    let row_key = crate::make_row_key(id("request-1"));
    let kept: MakeRow = view.get(&row_key).unwrap().read().unwrap();
    assert_eq!(kept.reference, reference(SERVER, ""), "the row names the server and no account");
    let creation = crate::wire::creation_id(id("request-1"));
    let read: MakeRead = postcard::from_bytes(&call_kept(&core, &view, entries::MAKE_OUTCOME, &outcome(json!({ "accountId": MANAGER, "created": { &creation: { "id": "a9" } } }))).output).unwrap();
    assert_eq!(read, MakeRead::Created { account: "a9".into() }, "the read is kept as the entry's answer");
    assert_eq!(told_to_offerer(&core), vec![pack_channel_identity::forms::MakeTold { key: id("request-1"), made: true, reason: String::new() }]);
    assert!(view.get(&row_key).is_none(), "the row is deleted in the commit that tells");
    let held = scripted(Some(&derived()));
    let again: Provisioned = postcard::from_bytes(&call_kept(&held, &view, entries::PROVISION, &provision(&derived())).output).unwrap();
    assert_eq!(again, Provisioned::Held { login: None, reference: reference(SERVER, "a1") }, "asked again: read back from the server");
}

/// Item 2: a `provision` asked again under one key before the outcome is told sends NO request (no second make for the
/// server's unique key to refuse) and answers the first's `Unknown` from the make's row.
#[test]
fn a_provision_asked_again_under_one_key_sends_nothing_and_answers_from_the_makes_row() {
    let (core, view) = (scripted(None), Kept::default());
    let first: Provisioned = postcard::from_bytes(&call_kept(&core, &view, entries::PROVISION, &provision(&derived())).output).unwrap();
    let makes = || methods(&core).iter().filter(|(op, _)| op == &server_port::MAKE).count();
    let (sent, made) = (core.sent.borrow().len(), makes());
    let again: Provisioned = postcard::from_bytes(&call_kept(&core, &view, entries::PROVISION, &provision(&derived())).output).unwrap();
    assert_eq!((again, made), (first, 1));
    assert_eq!((core.sent.borrow().len(), makes()), (sent, 1), "nothing left for the second provision");
}

/// Item 1 (not made, doubt): the server's `notCreated` for this wire's creation is told as NOT made with its word,
/// and the row goes in that commit. No answer, a failure and an answer naming no creation of this wire tell nothing,
/// and the row goes all the same (a told doubt never leaves it for good); an answer for another request of the
/// core's tells nothing and keeps this request's row.
#[test]
fn a_refused_make_is_told_not_made_and_a_doubt_tells_nothing_and_the_row_goes() {
    let creation = crate::wire::creation_id(id("request-1"));
    let row_key = crate::make_row_key(id("request-1"));
    let provisioned = || {
        let (core, view) = (scripted(None), Kept::default());
        call_kept(&core, &view, entries::PROVISION, &provision(&derived()));
        assert!(view.get(&row_key).is_some(), "the make's row stands until an outcome is told");
        (core, view)
    };
    let doubts = [
        core_pack_api::OutcomeTold { outcome: core_pack_api::OutsideOutcome::NotConfirmed, ..outcome(json!({})) },
        core_pack_api::OutcomeTold { outcome: core_pack_api::OutsideOutcome::Failed { word: Name::new("gate.outside_failed") }, ..outcome(json!({})) },
        outcome(json!({ "accountId": MANAGER, "created": { "mailbox": { "id": "a9" } } })),
    ];
    for doubt in doubts {
        let (core, view) = provisioned();
        call_kept(&core, &view, entries::MAKE_OUTCOME, &doubt);
        assert!(core.told.borrow().is_empty(), "a doubt tells nothing: {doubt:?}");
        assert!(view.get(&row_key).is_none(), "a told doubt leaves no row: {doubt:?}");
    }
    let (core, view) = provisioned();
    let first = view.get(&row_key).map(|was| was.read::<MakeRow>().unwrap());
    call_kept(&core, &view, entries::MAKE_OUTCOME, &core_pack_api::OutcomeTold { request: 1, ..outcome(json!({ "accountId": MANAGER, "notCreated": { &creation: { "type": "forbidden" } } })) });
    assert!(core.told.borrow().is_empty() && view.get(&row_key).map(|was| was.read::<MakeRow>().unwrap()) == first, "another request's outcome leaves this row as it was");
    call_kept(&core, &view, entries::MAKE_OUTCOME, &outcome(json!({ "accountId": MANAGER, "notCreated": { &creation: { "type": "invalidProperties" } } })));
    assert_eq!(told_to_offerer(&core), vec![pack_channel_identity::forms::MakeTold { key: id("request-1"), made: false, reason: "invalidProperties".into() }]);
    assert!(view.get(&row_key).is_none(), "the row is deleted in the commit that tells");
    assert_eq!(methods(&core).iter().filter(|(op, _)| op == &server_port::MAKE).count(), 1);
}

/// Line 2 of mend run 8: the server refused the WHOLE make with a method-level error for this wire's call (RFC 8620
/// 3.6.2: with the one exception of `serverPartialFail`, a method that answers an error changed nothing). The answer
/// names no creation; the make this call carried is found by the act and number its row keeps and told NOT made with
/// the server's word, and the row goes. A partial failure or a status that is no success is a doubt: nothing told,
/// the row goes; an error for another request tells nothing and keeps this request's row.
#[test]
fn a_make_refused_as_a_whole_call_is_told_not_made_and_a_partial_failure_tells_nothing() {
    let row_key = crate::make_row_key(id("request-1"));
    let provisioned = || {
        let (core, view) = (scripted(None), Kept::default());
        call_kept(&core, &view, entries::PROVISION, &provision(&derived()));
        (core, view)
    };
    let error = |kind: &str| core_pack_api::OutcomeTold { outcome: core_pack_api::OutsideOutcome::Sent { answer: reply("error", json!({ "type": kind })).encode() }, ..outcome(json!({})) };
    let doubts = [error("serverPartialFail"), core_pack_api::OutcomeTold { outcome: core_pack_api::OutsideOutcome::Sent { answer: FarAnswer { status: 503, ..FarAnswer::default() }.encode() }, ..outcome(json!({})) }];
    for doubt in doubts {
        let (core, view) = provisioned();
        call_kept(&core, &view, entries::MAKE_OUTCOME, &doubt);
        assert!(core.told.borrow().is_empty() && view.get(&row_key).is_none(), "a doubt tells nothing and its row goes: {doubt:?}");
    }
    let (core, view) = provisioned();
    call_kept(&core, &view, entries::MAKE_OUTCOME, &core_pack_api::OutcomeTold { request: 1, ..error("forbidden") });
    assert!(core.told.borrow().is_empty() && view.get(&row_key).is_some(), "another request's error leaves this row");
    let read: MakeRead = postcard::from_bytes(&call_kept(&core, &view, entries::MAKE_OUTCOME, &error("forbidden")).output).unwrap();
    assert_eq!(read, MakeRead::NotCreated { reason: "forbidden".into() });
    assert_eq!(told_to_offerer(&core), vec![pack_channel_identity::forms::MakeTold { key: id("request-1"), made: false, reason: "forbidden".into() }]);
    assert!(view.get(&row_key).is_none(), "the row is deleted in the commit that tells");
}

/// Line 3 of mend run 8: the offerer refuses `make_told` with `identity.no_such_address` once its own settle has
/// proved the address held (it no longer asks under the key: it already knows). The entry keeps the read as its
/// answer, deletes the row and ends done; another word of the offerer's stays the entry's refusal, the row kept.
#[test]
fn an_offerer_that_already_settled_the_address_ends_the_told_outcome_done_and_the_row_goes() {
    let creation = crate::wire::creation_id(id("request-1"));
    let made = outcome(json!({ "accountId": MANAGER, "created": { &creation: { "id": "a9" } } }));
    let row_key = crate::make_row_key(id("request-1"));
    let (other, view) = (Scripted { told_refused: Some(port::NOT_OFFERED), ..scripted(None) }, Kept::default());
    call_kept(&other, &view, entries::PROVISION, &provision(&derived()));
    assert_eq!(try_kept(&other, &view, entries::MAKE_OUTCOME, &made).unwrap_err().word, port::NOT_OFFERED);
    assert!(view.get(&row_key).is_some(), "another word of the offerer's keeps the row");
    let (settled, view) = (Scripted { told_refused: Some(port::NO_SUCH_ADDRESS), ..scripted(None) }, Kept::default());
    call_kept(&settled, &view, entries::PROVISION, &provision(&derived()));
    let read: MakeRead = postcard::from_bytes(&try_kept(&settled, &view, entries::MAKE_OUTCOME, &made).expect("done: the offerer already knows").output).unwrap();
    assert_eq!(read, MakeRead::Created { account: "a9".into() }, "the read is kept as the entry's answer");
    assert!(view.get(&row_key).is_none(), "the row is deleted");
}

/// Line 4 of mend run 8: a `notCreated` of type `primaryKeyViolation` means an account of the derived name EXISTS
/// (two makes raced, or the read-back missed it): it is never told as not made (the offerer would end the address
/// NotMade while the account stands). Nothing is told; the outcome is known, so the row goes, and the offerer's
/// `prove` reads the account back.
#[test]
fn a_make_refused_because_the_account_exists_tells_nothing_and_the_row_goes() {
    let creation = crate::wire::creation_id(id("request-1"));
    let (core, view) = (scripted(None), Kept::default());
    call_kept(&core, &view, entries::PROVISION, &provision(&derived()));
    let read: MakeRead = postcard::from_bytes(&call_kept(&core, &view, entries::MAKE_OUTCOME, &outcome(json!({ "accountId": MANAGER, "notCreated": { &creation: { "type": "primaryKeyViolation" } } }))).output).unwrap();
    assert_eq!(read, MakeRead::NotCreated { reason: "primaryKeyViolation".into() });
    assert!(core.told.borrow().is_empty(), "an account that exists is never told as not made");
    assert!(view.get(&crate::make_row_key(id("request-1"))).is_none(), "the outcome is known: the row goes");
}

/// The names and the form of `make_told` are the REAL offerer's, byte for byte.
#[test]
fn make_told_is_the_offerers_operation_and_form_byte_for_byte() {
    assert_eq!((port::PROVIDER, port::MAKE_TOLD, port::OFFERER), (pack_channel_identity::port::PROVIDER, pack_channel_identity::port::MAKE_TOLD, pack_channel_identity::PACK));
    assert_eq!(port::NO_SUCH_ADDRESS, pack_channel_identity::words::NO_SUCH_ADDRESS);
    let ours = MakeTold { key: id("request-1"), made: false, reason: "invalidProperties".into() };
    let theirs = pack_channel_identity::forms::MakeTold { key: id("request-1"), made: false, reason: "invalidProperties".into() };
    assert_eq!(postcard::to_allocvec(&ours).unwrap(), postcard::to_allocvec(&theirs).unwrap());
}
