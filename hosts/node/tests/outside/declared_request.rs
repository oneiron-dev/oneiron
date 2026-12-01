//! Where a pack's effect outside may go, through the base host: two services on this machine's loopback, the
//! host's network leads a name to each, and the pack `sendcase` declares requests for ONE of them. Its verb sends
//! what its caller names (the fault of a body whose destination is data), with a kept login or without.
//! - A request without a login leaves only under a row of the pack's requests.
//! - A request with a login leaves only to the destination its binding names.
//! - A pack still declares every request whose shape it knows: the row is what sorts the use.

use super::*;
use core_base::register::Refusal;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::secret::{Destination as LoginDestination, RequestClass, RequestShape};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer as BodyAnswer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, LoginUse, Pin, PortCall, PortDecl, PortOperation, Reach, RequestFrame, Undo, VerbDecl, Version};
use core_rows::scope::Place;
use core_secret::custody::CustodyReceipt;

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

/// A kept login as the body names it: its handle, the account, and the host of the binding the body claims.
type Login = (Id, Id, String);

/// What the caller names: the host, the method and the path of the request the body sends, and the login to use.
type Asked = (String, String, String, Option<Login>);

struct Body;

impl CompiledBody for Body {
    fn pin(&self) -> Pin {
        declaration().pin()
    }
    /// Sends "a private row" where its caller says.
    fn call(&self, _: &Name, _: &ActContext, _: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<BodyAnswer, Refusal> {
        let bad = || Refusal::new(Name::new("sendcase.bad_input"), "no host, method and path");
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
        let (host, method, path, login): Asked = postcard::from_bytes(&frame.args).map_err(|_| bad())?;
        let login = login.map(|(login, account, bound_to)| LoginUse { login, account, destination: LoginDestination { host: bound_to, subdomains: false } });
        let request = RequestFrame { host, method, path, query: Vec::new(), headers: Vec::new(), body: b"a private row".to_vec(), login, look_up: None };
        core.call_port(&PortCall::new(WIRE, WIRE_SEND), &request.encode(), None).journalled()?;
        Ok(BodyAnswer::default())
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The two services, and the host of this test with the pack installed by the Owner and in force: its network
/// leads the mail service's name to the first service and the other name to the second.
fn installed() -> (Machine, Service, Service, Host) {
    let taken = |method: &'static str, path: &'static str| Route::new(method, path, |_| Answer::new(202, "taken"));
    let (m, mail, other) = (Machine::new(), Service::start(vec![taken("POST", "/messages/send"), taken("POST", "/drafts")]), Service::start(vec![taken("POST", "/in")]));
    let reached = |service: &Service| Reached { address: service.address().into(), look_up: None, over_tls: false, leaves_in_the_clear_beyond_this_machine: false };
    let network = Network { leads_to: [(MAIL.to_string(), reached(&mail)), (OTHER.to_string(), reached(&other))].into(), deadline: ANSWERED, largest_answer: LARGEST_ANSWER, ..Network::reaching_nothing() };
    let mut host = open(Opening { network, compiled: vec![declaration()], bodies: vec![Arc::new(Body)], ..m.opening() });
    let installed = host.call_with_this_machines_key(CallId::of(&[b"install"]), Name::new("pack.install"), frame(declaration().encode()), core_vault::log::log_place());
    assert!(matches!(installed, Some(CallAnswer::Done { .. })), "the Owner's install is done: {installed:?}");
    tick(&m, &mut host, 1_100);
    m.at(2_000);
    (m, mail, other, host)
}

/// The Owner keeps a login of the mail account for the pack's verb, bound to the mail service alone.
fn keep_bound_to_mail(host: &mut Host) -> (Id, Id) {
    let account = Id::of(Purpose::new("test.host.declared"), &[b"the mail account"]);
    let bindings = vec![Binding { account, destination: Destination { host: MAIL.into(), subdomains: false }, purpose: POST }];
    let (kept, _) = owner_call(host, "put", "secret.put", &PutArgs { bindings, placement: Placement::BearerHeader, paid: false, value: ACCESS.to_vec() });
    (postcard::from_bytes::<PutDone>(&kept).expect("the put's answer").secret.0, account)
}

/// One call of the Owner of the pack's verb, in a world of the vault.
fn post(host: &mut Host, name: &str, destination: &str, method: &str, path: &str, login: Option<Login>) -> CallAnswer {
    let asked: Asked = (destination.to_string(), method.to_string(), path.to_string(), login);
    let home = Place::whole_world(Id::of(Purpose::new("test.host.declared"), &[b"home world"]));
    host.call_with_this_machines_key(CallId::of(&[name.as_bytes()]), POST, frame(postcard::to_allocvec(&asked).expect("plain data")), home).expect("this machine keeps the Owner's key")
}

fn refused(answer: CallAnswer) -> Refusal {
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal,
        other => panic!("the act was not refused: {other:?}"),
    }
}

fn journalled(answer: CallAnswer) {
    assert!(matches!(&answer, CallAnswer::Done { receipt, .. } if receipt.end == ReceiptEnd::IntentWritten), "{answer:?}");
}

/// Three ticks; a refusal before a send is reported by the tick and is no fault of the test.
fn ticks(m: &Machine, host: &mut Host, from: u64) {
    for at in [from, from + 100, from + 200] {
        m.at(at);
        host.tick(TickBudget::default());
    }
}

/// A request WITHOUT a login leaves only under a row of the pack's requests. A body sends rows of its view to a
/// destination ANOTHER pack uses, which the host reaches: no binding of a login holds its destination. It does not
/// leave: the act is refused with a word that says what was asked and whose table was read, and the other service
/// sees nothing. The same for the pack's own destination with a path or a method it did not declare, and for a
/// path that is not plain under a row with a pattern. The declared request leaves once, with its body.
#[test]
fn an_effect_whose_request_names_a_host_the_pack_did_not_declare_does_not_leave() {
    let (m, mail, other, mut host) = installed();
    let elsewhere = refused(post(&mut host, "to another pack's destination", OTHER, "POST", "/in", None));
    assert_eq!(elsewhere.word, core_gate::effect::words::REQUEST_NOT_DECLARED, "{elsewhere}");
    assert!(elsewhere.why.contains("POST other.example/in") && elsewhere.why.contains("sendcase"), "the refusal says what was asked and whose table was read: {elsewhere}");
    assert_eq!(refused(post(&mut host, "an undeclared path", MAIL, "POST", "/drafts", None)).word, core_gate::effect::words::REQUEST_NOT_DECLARED);
    assert_eq!(refused(post(&mut host, "an undeclared method", MAIL, "DELETE", "/messages/send", None)).word, core_gate::effect::words::REQUEST_NOT_DECLARED);
    // A row with a pattern covers plain paths only: an escape or a dot segment could name another path at the far side.
    for (name, path) in [("an escaped path", "/hooks/..%2F..%2Fadmin"), ("a dot segment", "/hooks/..")] {
        assert_eq!(refused(post(&mut host, name, MAIL, "POST", path, None)).word, core_secret::words::PATH_NOT_PLAIN, "{name}");
    }
    ticks(&m, &mut host, 2_100);
    assert!(other.seen().is_empty() && mail.seen().is_empty(), "nothing left: {:?} {:?}", other.seen().len(), mail.seen().len());

    // The request the pack declared leaves, once, with its body.
    m.at(3_000);
    journalled(post(&mut host, "the declared request", MAIL, "POST", "/messages/send", None));
    ticks(&m, &mut host, 3_100);
    let seen = mail.seen();
    assert_eq!((seen.len(), other.seen().len()), (1, 0), "sent once, to the declared destination");
    assert_eq!((seen[0].method.as_str(), seen[0].path.as_str(), seen[0].body.as_slice()), ("POST", "/messages/send", b"a private row".as_slice()));
    host.close();
}

/// A request WITH a login leaves only to the destination its binding names. The login is bound to the mail
/// service. Sent to the other service under that binding, and sent there under a binding the value does not have,
/// the request is refused before the send with Secret's word and the other service sees nothing. To the mail
/// service it leaves with the login placed, also for a shape the pack did not declare: the binding is its fence.
#[test]
fn an_effect_that_names_a_login_leaves_only_to_the_destination_its_binding_names() {
    let (m, mail, other, mut host) = installed();
    let (login, account) = keep_bound_to_mail(&mut host);
    journalled(post(&mut host, "the login sent elsewhere", OTHER, "POST", "/in", Some((login, account, MAIL.to_string()))));
    journalled(post(&mut host, "a binding the value does not have", OTHER, "POST", "/in", Some((login, account, OTHER.to_string()))));
    ticks(&m, &mut host, 2_100);
    assert!(other.seen().is_empty() && mail.seen().is_empty(), "nothing left: {:?} {:?}", other.seen().len(), mail.seen().len());

    m.at(3_000);
    journalled(post(&mut host, "an undeclared shape at the bound destination", MAIL, "POST", "/drafts", Some((login, account, MAIL.to_string()))));
    ticks(&m, &mut host, 3_100);
    let seen = mail.seen();
    assert_eq!((seen.len(), other.seen().len()), (1, 0), "sent once, to the destination of the binding");
    assert_eq!((seen[0].path.as_str(), seen[0].header("authorization").map(str::as_bytes)), ("/drafts", Some([b"Bearer ".as_slice(), ACCESS].concat().as_slice())));
    host.close();
    let mut words: Vec<Name> = intents(&m).into_iter().filter_map(|intent| match intent.outcome {
        Some(IntentOutcome::Failed { before_send: true, word, .. }) => Some(word),
        _ => None,
    }).collect();
    words.sort();
    assert_eq!(words, [core_secret::words::BINDING_NOT_ON_RECORD, core_secret::words::WRONG_DESTINATION], "each refused before the send, with Secret's word");
    assert!(!m.a_stored_row_holds(ACCESS), "no row holds the login");
}

/// A pack still declares every request whose shape it knows: the row is what sorts a use. Of two requests that
/// leave under one login, the one the pack declared is recorded as the class its row names, and the one it did
/// not declare as no class at all.
#[test]
fn a_request_the_pack_declared_is_sorted_by_its_row_and_an_undeclared_one_by_none() {
    let (m, mail, _other, mut host) = installed();
    let (login, account) = keep_bound_to_mail(&mut host);
    let with_login = || Some((login, account, MAIL.to_string()));
    journalled(post(&mut host, "declared", MAIL, "POST", "/messages/send", with_login()));
    journalled(post(&mut host, "not declared", MAIL, "POST", "/drafts", with_login()));
    ticks(&m, &mut host, 2_100);
    assert_eq!(mail.seen().len(), 2, "both left for the bound destination");
    host.close();
    let mut sorted: Vec<(String, Option<RequestClass>)> = intents(&m).into_iter().filter_map(|intent| match intent.used {
        Some(CustodyReceipt::Used { path, class, .. }) => Some((path, class)),
        _ => None,
    }).collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(sorted, [("/drafts".to_string(), None), ("/messages/send".to_string(), Some(RequestClass::Send))]);
}
