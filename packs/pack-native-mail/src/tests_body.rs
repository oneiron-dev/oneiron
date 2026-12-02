//! The entries as values (the part of sentences 1, 2 and 4 the Gate cannot carry yet, G19): a scripted core
//! answers each read as the server's interface does and records every request the body hands it. It proves the
//! order of the old driver (session, domain, account, make), FIX 4747 (a make only when the server holds no
//! account; its answer is `unknown` and `prove` never reads an empty query as "not held") and the close.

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

fn id(text: &str) -> Id {
    Id::of(Purpose::new("nativemail.test"), &[text.as_bytes()])
}

/// The server's state the scripted core answers from: whether the account exists.
struct Scripted {
    account_exists: bool,
    sent: RefCell<Vec<(Name, RequestFrame)>>,
}

fn reply(method: &str, result: Json) -> FarAnswer {
    let body = serde_json::to_vec(&json!({ "methodResponses": [[method, result, "mail"]], "sessionState": "0" })).unwrap();
    FarAnswer { status: 200, body, ..FarAnswer::default() }
}

impl Scripted {
    /// The answers of the server's 0.16 JMAP interface, in the shapes the old driver read.
    fn answer(&self, frame: &RequestFrame) -> FarAnswer {
        if frame.method == "GET" {
            let caps: serde_json::Map<String, Json> = crate::wire::USING.iter().map(|c| (c.to_string(), json!({}))).collect();
            let body = serde_json::to_vec(&json!({ "capabilities": caps, "apiUrl": format!("https://{SERVER}/jmap/"), "downloadUrl": "/d" })).unwrap();
            return FarAnswer { status: 200, body, ..FarAnswer::default() };
        }
        let asked: Json = serde_json::from_slice(&frame.body).unwrap();
        let method = asked["methodCalls"][0][0].as_str().unwrap().to_string();
        match method.as_str() {
            "x:Domain/query" => reply(&method, json!({ "ids": ["d1"] })),
            "x:Domain/get" => reply(&method, json!({ "list": [{ "id": "d1", "name": "example.test", "isEnabled": true, "catchAllAddress": null, "memberTenantId": null }] })),
            "x:Account/query" => reply(&method, json!({ "ids": if self.account_exists { json!(["a1"]) } else { json!([]) } })),
            "x:Account/get" => reply(&method, json!({ "list": [{ "id": "a1", "name": "agent", "domainId": "d1", "@type": "User", "memberTenantId": null }] })),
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

fn run<T: serde::Serialize, A: serde::de::DeserializeOwned>(core: &Scripted, entry: Name, request: &T) -> A {
    let owner = Holder { kind: HolderKind::Person, id: id("owner") };
    let settings: SettingsInForce = [(keys::SERVER, Value::Text(SERVER.into()))].into_iter().collect();
    let place = Place::whole_world(id("home"));
    let cx = ActContext { actor: owner, for_whom: owner, place, settings, at: Moment(1), act: id("act"), scope: ScopeValue::nothing(owner.id, Moment(1)) };
    let input = ActInput { args: postcard::to_allocvec(request).unwrap(), ..ActInput::default() };
    let answer = body().call(&entry, &cx, &NoRows, &postcard::to_allocvec(&input).unwrap(), core).expect("the entry answers the port's form");
    postcard::from_bytes(&answer.output).expect("the port's form")
}

fn methods(core: &Scripted) -> Vec<(Name, String)> {
    let method = |f: &RequestFrame| if f.body.is_empty() { f.path.clone() } else { serde_json::from_slice::<Json>(&f.body).unwrap()["methodCalls"][0][0].as_str().unwrap().to_string() };
    core.sent.borrow().iter().map(|(op, f)| (op.clone(), method(f))).collect()
}

fn provision() -> ProvisionRequest {
    ProvisionRequest { key: id("request-1"), identity: id("identity-1"), platform: PLATFORM_EMAIL, address: "agent@example.test".into(), shape: AddressShape::OwnAddress, speaks_for: id("agent-1") }
}

#[test]
fn sentence_1_as_values_the_domain_is_found_then_the_account_is_made_once_and_its_answer_is_unknown() {
    let core = Scripted { account_exists: false, sent: RefCell::default() };
    let answered: Provisioned = run(&core, entries::PROVISION, &provision());
    assert_eq!(answered, Provisioned::Unknown, "the make's outcome is asked through prove");
    let order = [(server_port::READ, "/.well-known/jmap"), (server_port::READ, "x:Domain/query"), (server_port::READ, "x:Domain/get"), (server_port::READ, "x:Account/query"), (server_port::MAKE, "x:Account/set")];
    assert_eq!(methods(&core), order.map(|(op, m)| (op, m.to_string())).to_vec());
    // Every request goes to the server the key names, on the path its own session answered, with its kept login.
    assert!(core.sent.borrow().iter().all(|(_, f)| f.host == SERVER && f.login.as_ref().map(|l| l.destination.host.as_str()) == Some(SERVER)));
    assert!(core.sent.borrow().iter().skip(1).all(|(_, f)| f.path == "/jmap/"));
}

#[test]
fn sentence_2_as_values_a_make_whose_answer_was_lost_is_settled_by_prove_and_never_made_twice() {
    // The make landed and its answer was lost: the server holds the account. `identity` asks prove: held.
    let core = Scripted { account_exists: true, sent: RefCell::default() };
    let proved: Proved = run(&core, entries::PROVE, &ProveRequest { key: id("request-1"), identity: id("identity-1"), platform: PLATFORM_EMAIL, address: "agent@example.test".into() });
    assert_eq!(proved, Proved::Held { login: None });
    // Provision called again under the same key: the account is read back and nothing is made (FIX 4747).
    let again: Provisioned = run(&core, entries::PROVISION, &provision());
    assert_eq!(again, Provisioned::Held { login: None });
    assert!(core.sent.borrow().iter().all(|(op, _)| *op == server_port::READ), "no second make leaves");
    // The make never landed: an empty query is no proof the server holds nothing, so prove cannot tell.
    let empty = Scripted { account_exists: false, sent: RefCell::default() };
    let unproved: Proved = run(&empty, entries::PROVE, &ProveRequest { key: id("request-1"), identity: id("identity-1"), platform: PLATFORM_EMAIL, address: "agent@example.test".into() });
    assert_eq!(unproved, Proved::CannotTell);
}

#[test]
fn sentence_4_as_values_release_closes_the_account_and_no_request_destroys() {
    let core = Scripted { account_exists: true, sent: RefCell::default() };
    let released: Released = run(&core, entries::RELEASE, &ReleaseRequest { key: id("request-2"), identity: id("identity-1"), platform: PLATFORM_EMAIL, address: "agent@example.test".into(), hold_until: None });
    assert_eq!(released, Released::Leaving);
    let sent = core.sent.borrow();
    let (op, close) = sent.last().expect("the close");
    assert_eq!(*op, server_port::CLOSE);
    let body: Json = serde_json::from_slice(&close.body).unwrap();
    assert_eq!(body["methodCalls"][0][1], json!({ "accountId": "0", "update": { "a1": { "isEnabled": false } } }));
    assert!(sent.iter().all(|(_, f)| !String::from_utf8_lossy(&f.body).contains("destroy")), "no request of the class destructive");
}
