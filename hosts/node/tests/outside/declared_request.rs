//! An effect outside leaves only under a row of its pack's own declared requests, through the base host: two
//! services on this machine's loopback, the host's network leads a name to each, and the pack `sendcase` declares
//! requests for ONE of them. Its verb sends what its caller names, with no kept login: the fault of a body whose
//! destination is data.

use super::*;
use core_base::register::Refusal;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::secret::{RequestClass, RequestShape};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer as BodyAnswer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, PortCall, PortDecl, PortOperation, Reach, RequestFrame, Undo, VerbDecl, Version};
use core_rows::scope::Place;

const PACK: Name = Name::new("sendcase");
const FORM: Name = Name::new("sendcase.form");
const KEEP: Name = Name::new("sendcase.keep");
const WIRE: Name = Name::new("sendcase.wire");
const WIRE_SEND: Name = Name::new("sendcase.wire.send");
const POST: Name = Name::new("sendcase.post");
/// The destination of ANOTHER pack: the host reaches it, and this pack declared no request for it.
const OTHER: &str = "other.example";

/// The pack: one effect outside, one verb that calls it, and two declared requests at the mail service alone:
/// `POST /messages/send`, and `POST /hooks/` with one more segment.
fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: KEEP, guarded: false }];
    d.ports_offered = vec![PortDecl::new(WIRE, FORM, FORM).with(PortOperation::new(WIRE_SEND, Reach::EffectOutside, FORM, FORM))];
    d.verbs = vec![VerbDecl::write(POST, FORM, FORM, REVERSIBLE_WORK, Undo::OneWay, &[KEEP]).calling(WIRE, WIRE_SEND)];
    let shape = |path: &str| RequestShape { host: MAIL.into(), method: "POST".into(), path: path.into(), class: RequestClass::Send };
    d.requests.shapes = vec![shape("/messages/send"), shape("/hooks/*")];
    d
}

/// What the caller names: the host, the method and the path of the request the body sends.
type Asked = (String, String, String);

struct Body;

impl CompiledBody for Body {
    fn pin(&self) -> Pin {
        declaration().pin()
    }
    /// Sends "a private row" where its caller says, with no kept login.
    fn call(&self, _: &Name, _: &ActContext, _: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<BodyAnswer, Refusal> {
        let bad = || Refusal::new(Name::new("sendcase.bad_input"), "no host, method and path");
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
        let (host, method, path): Asked = postcard::from_bytes(&frame.args).map_err(|_| bad())?;
        let request = RequestFrame { host, method, path, query: Vec::new(), headers: Vec::new(), body: b"a private row".to_vec(), login: None, look_up: None };
        core.call_port(&PortCall::new(WIRE, WIRE_SEND), &request.encode(), None).journalled()?;
        Ok(BodyAnswer::default())
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The host of this test: its network leads the mail service's name to `mail` and the other name to `other`.
fn open_reaching_both(m: &Machine, mail: &Service, other: &Service) -> Host {
    let reached = |service: &Service| Reached { address: service.address().into(), look_up: None, over_tls: false, leaves_in_the_clear_beyond_this_machine: false };
    let network = Network { leads_to: [(MAIL.to_string(), reached(mail)), (OTHER.to_string(), reached(other))].into(), deadline: ANSWERED, largest_answer: LARGEST_ANSWER, ..Network::reaching_nothing() };
    open(Opening { network, compiled: vec![declaration()], bodies: vec![Arc::new(Body)], ..m.opening() })
}

/// One call of the Owner of the pack's verb, in a world of the vault.
fn post(host: &mut Host, name: &str, destination: &str, method: &str, path: &str) -> CallAnswer {
    let asked: Asked = (destination.to_string(), method.to_string(), path.to_string());
    let home = Place::whole_world(Id::of(Purpose::new("test.host.declared"), &[b"home world"]));
    host.call_with_this_machines_key(CallId::of(&[name.as_bytes()]), POST, frame(postcard::to_allocvec(&asked).expect("plain data")), home).expect("this machine keeps the Owner's key")
}

/// A body sends rows of its view to a destination ANOTHER pack uses, which the host reaches: the request names no
/// kept login, so no binding of a login holds its destination. It does not leave: the act is refused with a word
/// that says what was asked and what was judged, and the other service sees nothing. The same for the pack's own
/// destination with a path or a method it did not declare. The declared request leaves once, with its body.
#[test]
fn an_effect_whose_request_names_a_host_the_pack_did_not_declare_does_not_leave() {
    let (m, mail, other) = (Machine::new(), Service::start(vec![Route::new("POST", "/messages/send", |_| Answer::new(202, "queued"))]), Service::start(vec![Route::new("POST", "/in", |_| Answer::new(200, "taken"))]));
    let mut host = open_reaching_both(&m, &mail, &other);
    let installed = host.call_with_this_machines_key(CallId::of(&[b"install"]), Name::new("pack.install"), frame(declaration().encode()), core_vault::log::log_place());
    assert!(matches!(installed, Some(CallAnswer::Done { .. })), "the Owner's install is done: {installed:?}");
    tick(&m, &mut host, 1_100);

    m.at(2_000);
    let refused = |answer: CallAnswer| match answer {
        CallAnswer::Refused { refusal, .. } => refusal,
        other => panic!("the act was not refused: {other:?}"),
    };
    let elsewhere = refused(post(&mut host, "to another pack's destination", OTHER, "POST", "/in"));
    assert_eq!(elsewhere.word, core_gate::effect::words::REQUEST_NOT_DECLARED, "{elsewhere}");
    assert!(elsewhere.why.contains("POST other.example/in") && elsewhere.why.contains("sendcase"), "the refusal says what was asked and whose table was read: {elsewhere}");
    assert_eq!(refused(post(&mut host, "an undeclared path", MAIL, "POST", "/drafts")).word, core_gate::effect::words::REQUEST_NOT_DECLARED);
    assert_eq!(refused(post(&mut host, "an undeclared method", MAIL, "DELETE", "/messages/send")).word, core_gate::effect::words::REQUEST_NOT_DECLARED);
    // A row with a pattern covers plain paths only: an escape or a dot segment could name another path at the far side.
    for (name, path) in [("an escaped path", "/hooks/..%2F..%2Fadmin"), ("a dot segment", "/hooks/..")] {
        assert_eq!(refused(post(&mut host, name, MAIL, "POST", path)).word, core_secret::words::PATH_NOT_PLAIN, "{name}");
    }
    for at in [2_100, 2_200, 2_300] {
        tick(&m, &mut host, at);
    }
    assert!(other.seen().is_empty() && mail.seen().is_empty(), "nothing left: {:?} {:?}", other.seen().len(), mail.seen().len());

    // The request the pack declared leaves, once, with its body.
    m.at(3_000);
    let declared = post(&mut host, "the declared request", MAIL, "POST", "/messages/send");
    assert!(matches!(&declared, CallAnswer::Done { receipt, .. } if receipt.end == ReceiptEnd::IntentWritten), "{declared:?}");
    for at in [3_100, 3_200] {
        tick(&m, &mut host, at);
    }
    let seen = mail.seen();
    assert_eq!((seen.len(), other.seen().len()), (1, 0), "sent once, to the declared destination");
    assert_eq!((seen[0].method.as_str(), seen[0].path.as_str(), seen[0].body.as_slice()), ("POST", "/messages/send", b"a private row".as_slice()));
    host.close();
}
