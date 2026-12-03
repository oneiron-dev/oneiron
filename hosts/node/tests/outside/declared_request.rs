//! Where a pack's effect outside may go, through the base host: two services on this machine's loopback, the
//! host's network leads a name to each, and the pack `sendcase` declares requests for ONE of them. Its verb sends
//! what its caller names (the fault of a body whose destination is data), with a kept login or without.
//! - A request without a login leaves only under a row of the pack's requests.
//! - A request with a login leaves only under a row of the pack's requests too (the core audit's H6), and only to
//!   the destination its binding names.
//! - A row at the bound login's destination (a host known only at run time) covers a request with that login alone.

use super::*;
use core_base::register::Refusal;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::secret::{Destination as LoginDestination, RequestClass, RequestShape};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer as BodyAnswer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookAt, HookDecl, HookOutcome, HookPoint, InnerCall, LoginUse, OutcomeKind, VerbPattern, VerbSelector, Pin, PortCall, PortDecl, PortOperation, Reach, RequestFrame, Undo, VerbDecl, Version};
use core_rows::scope::Place;
use core_secret::custody::CustodyReceipt;

const PACK: Name = Name::new("sendcase");
const FORM: Name = Name::new("sendcase.form");
const KEEP: Name = Name::new("sendcase.keep");
const WIRE: Name = Name::new("sendcase.wire");
const WIRE_SEND: Name = Name::new("sendcase.wire.send");
const POST: Name = Name::new("sendcase.post");
/// A verb whose body hands its caller's `secret.use` to the core's verb, nested.
const USE_LOGIN: Name = Name::new("sendcase.use_login");
/// The pack's hook before the core's `secret.use`.
const BEFORE_USE: Name = Name::new("sendcase.before_use");
/// The destination of ANOTHER pack: the host reaches it, and this pack declared no request for it.
const OTHER: &str = "other.example";

/// The pack: one effect outside, one verb that calls it, two declared requests at the mail service alone
/// (`POST /messages/send`, and `POST /hooks/` with one more segment), and `POST /in` at the destination of the kept
/// login the request names, whichever host that is.
fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: KEEP, guarded: false }];
    d.ports_offered = vec![PortDecl::new(WIRE, FORM, FORM).with(PortOperation::new(WIRE_SEND, Reach::EffectOutside, FORM, FORM))];
    d.verbs = vec![VerbDecl::write(POST, FORM, FORM, REVERSIBLE_WORK, Undo::OneWay, &[KEEP]).calling(WIRE, WIRE_SEND), VerbDecl::write(USE_LOGIN, FORM, FORM, REVERSIBLE_WORK, Undo::OneWay, &[KEEP])];
    d.grant_asked.powers = [POST, USE_LOGIN, USE].into_iter().collect();
    // Before `secret.use`: a request to "/rewrite-me" is rewritten to an undeclared path of the bound host.
    d.hooks = vec![HookDecl { name: BEFORE_USE, at: HookAt::Before(VerbSelector { verbs: vec![VerbPattern::Exact(USE)], keys: Vec::new() }), actors: Vec::new(), priority: 0, outcomes: vec![OutcomeKind::Continue, OutcomeKind::Rewrite] }];
    let shape = |path: &str| RequestShape { host: MAIL.into(), method: "POST".into(), path: path.into(), class: RequestClass::Send };
    d.requests.shapes = vec![shape("/messages/send"), shape("/hooks/*"), RequestShape::at_the_bound_logins_destination("POST", "/in", RequestClass::Send), RequestShape { class: RequestClass::Pay, ..shape("/pay") }];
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
    fn call(&self, name: &Name, _: &ActContext, _: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<BodyAnswer, Refusal> {
        if *name == USE_LOGIN {
            return match core.call_verb(&USE, input) {
                InnerCall::Refused(refusal) => Err(refusal),
                _ => Ok(BodyAnswer::default()),
            };
        }
        let bad = || Refusal::new(Name::new("sendcase.bad_input"), "no host, method and path");
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
        let (host, method, path, login): Asked = postcard::from_bytes(&frame.args).map_err(|_| bad())?;
        let login = login.map(|(login, account, bound_to)| LoginUse { login, account, destination: LoginDestination { host: bound_to, subdomains: false } });
        let request = RequestFrame { host, method, path, query: Vec::new(), headers: Vec::new(), body: b"a private row".to_vec(), login, look_up: None };
        core.call_port(&PortCall::new(WIRE, WIRE_SEND), &request.encode(), None).journalled()?;
        Ok(BodyAnswer::default())
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        let Some((mut frame, mut args)) = postcard::from_bytes::<ActInput>(&point.args).ok().and_then(|f| postcard::from_bytes::<UseArgs>(&f.args).ok().map(|a| (f, a))) else {
            return Ok(vec![HookOutcome::Continue]);
        };
        if args.request.path != "/rewrite-me" {
            return Ok(vec![HookOutcome::Continue]);
        }
        args.request.path = "/drafts".into();
        frame.args = postcard::to_allocvec(&args).expect("plain data");
        Ok(vec![HookOutcome::Rewrite(postcard::to_allocvec(&frame).expect("plain data"))])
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

/// A request WITH a login leaves only under a row of the pack's requests, and only to the destination its binding
/// names (the core audit's H6). The login is bound to the mail service. A shape the pack did not declare at that
/// destination, and the login sent to the other service, are refused at the call with the word of the door, which
/// names the request no row covers. Sent to the other service under a binding the value does not have (the row at
/// the bound login's destination covers it), the request is refused before the send with Secret's word. The other
/// service sees nothing; the declared shape leaves to the mail service with the login placed.
#[test]
fn an_effect_that_names_a_login_leaves_only_to_the_destination_its_binding_names() {
    let (m, mail, other, mut host) = installed();
    let (login, account) = keep_bound_to_mail(&mut host);
    let undeclared = refused(post(&mut host, "an undeclared shape at the bound destination", MAIL, "POST", "/drafts", Some((login, account, MAIL.to_string()))));
    assert_eq!(undeclared.word, core_gate::effect::words::REQUEST_NOT_DECLARED, "{undeclared}");
    assert!(undeclared.why.contains("POST mail.example/drafts") && undeclared.why.contains("sendcase"), "the refusal names the missing row and whose table was read: {undeclared}");
    assert_eq!(refused(post(&mut host, "the login sent elsewhere", OTHER, "POST", "/in", Some((login, account, MAIL.to_string())))).word, core_gate::effect::words::REQUEST_NOT_DECLARED);
    journalled(post(&mut host, "a binding the value does not have", OTHER, "POST", "/in", Some((login, account, OTHER.to_string()))));
    // A host a row DOES cover, which the login's binding does not name: Secret refuses it before the send.
    let (to_other, other_account) = keep_bound_to_other(&mut host);
    journalled(post(&mut host, "the login sent to a host a row covers and its binding does not", MAIL, "POST", "/messages/send", Some((to_other, other_account, OTHER.to_string()))));
    ticks(&m, &mut host, 2_100);
    assert!(other.seen().is_empty() && mail.seen().is_empty(), "nothing left: {:?} {:?}", other.seen().len(), mail.seen().len());

    m.at(3_000);
    journalled(post(&mut host, "the declared shape at the bound destination", MAIL, "POST", "/messages/send", Some((login, account, MAIL.to_string()))));
    ticks(&m, &mut host, 3_100);
    let seen = mail.seen();
    assert_eq!((seen.len(), other.seen().len()), (1, 0), "sent once, to the destination of the binding");
    assert_eq!((seen[0].path.as_str(), seen[0].header("authorization").map(str::as_bytes)), ("/messages/send", Some([b"Bearer ".as_slice(), ACCESS].concat().as_slice())));
    host.close();
    let mut words: Vec<Name> = intents(&m).into_iter().filter_map(|intent| match intent.outcome {
        Some(IntentOutcome::Failed { before_send: true, word, .. }) => Some(word),
        _ => None,
    }).collect();
    words.sort();
    assert_eq!(words, [core_secret::words::BINDING_NOT_ON_RECORD, core_secret::words::WRONG_DESTINATION], "each refused before the send, with Secret's word");
    assert!(!m.a_stored_row_holds(ACCESS), "no row holds the login");
}

/// A pack declares every request it sends with a login: the row is what lets it leave and what sorts it. Of two
/// requests under one login, the one the pack declared leaves and is recorded as the class its row names; the one
/// it did not declare is refused at the call and nothing of it leaves (the core audit's H6).
#[test]
fn a_request_the_pack_declared_is_sorted_by_its_row_and_an_undeclared_one_by_none() {
    let (m, mail, _other, mut host) = installed();
    let (login, account) = keep_bound_to_mail(&mut host);
    let with_login = || Some((login, account, MAIL.to_string()));
    journalled(post(&mut host, "declared", MAIL, "POST", "/messages/send", with_login()));
    assert_eq!(refused(post(&mut host, "not declared", MAIL, "POST", "/drafts", with_login())).word, core_gate::effect::words::REQUEST_NOT_DECLARED);
    ticks(&m, &mut host, 2_100);
    assert_eq!(mail.seen().len(), 1, "the declared request alone left");
    host.close();
    let sorted: Vec<(String, Option<RequestClass>)> = intents(&m).into_iter().filter_map(|intent| match intent.used {
        Some(CustodyReceipt::Used { path, class, .. }) => Some((path, class)),
        _ => None,
    }).collect();
    assert_eq!(sorted, [("/messages/send".to_string(), Some(RequestClass::Send))]);
}

/// The Owner keeps a login for the pack's verb bound to a host the pack names only at run time (here the other
/// service, as a mail server a person types in).
fn keep_bound_to_other(host: &mut Host) -> (Id, Id) {
    let account = Id::of(Purpose::new("test.host.declared"), &[b"the account at a server named at run time"]);
    let bindings = vec![Binding { account, destination: Destination { host: OTHER.into(), subdomains: false }, purpose: POST }];
    let (kept, _) = owner_call(host, "put at run time", "secret.put", &PutArgs { bindings, placement: Placement::BearerHeader, paid: false, value: ACCESS.to_vec() });
    (postcard::from_bytes::<PutDone>(&kept).expect("the put's answer").secret.0, account)
}

/// A host known only at run time: the pack's row `POST /in` names no host, only the bound login's destination. With
/// the login bound to that host the request leaves there, the login placed, sorted by that row. The same shape
/// without a login, another method under the login, and the login of the mail service sent there, are refused at
/// the call: the row covers only a request that carries the login, to its binding's destination.
#[test]
fn a_row_at_the_bound_logins_destination_covers_only_a_request_with_that_login_to_that_destination() {
    let (m, mail, other, mut host) = installed();
    let (login, account) = keep_bound_to_other(&mut host);
    let (to_mail, mail_account) = keep_bound_to_mail(&mut host);
    for (name, method, login) in [("no login", "POST", None), ("another method", "PUT", Some((login, account, OTHER.to_string()))), ("the mail service's login", "POST", Some((to_mail, mail_account, MAIL.to_string())))] {
        assert_eq!(refused(post(&mut host, name, OTHER, method, "/in", login)).word, core_gate::effect::words::REQUEST_NOT_DECLARED, "{name}");
    }
    journalled(post(&mut host, "the login's own destination", OTHER, "POST", "/in", Some((login, account, OTHER.to_string()))));
    ticks(&m, &mut host, 2_100);
    let seen = other.seen();
    assert_eq!((seen.len(), mail.seen().len()), (1, 0), "sent once, to the login's destination");
    assert_eq!(seen[0].header("authorization").map(str::as_bytes), Some([b"Bearer ".as_slice(), ACCESS].concat().as_slice()));
    host.close();
    let sorted: Vec<Option<RequestClass>> = intents(&m).into_iter().filter_map(|intent| match intent.used {
        Some(CustodyReceipt::Used { class, .. }) => Some(class),
        _ => None,
    }).collect();
    assert_eq!(sorted, [Some(RequestClass::Send)], "sorted by the row at the bound login's destination");
}

/// The core audit's H6 through the core's own verb: a pack's act that calls `secret.use` nested lends the core's
/// hands, never a row the pack did not declare. Under a login the Owner bound for `secret.use` at the mail service,
/// the pack's nested use of a shape its table does not hold is refused at the call with the door's word, and nothing
/// of it reaches the service; a shape its table holds leaves once, the login placed.
#[test]
fn a_packs_nested_use_of_a_kept_login_leaves_only_under_a_row_of_that_pack() {
    let (m, mail, other, mut host) = installed();
    let secret = keep(&mut host);
    let home = Place::whole_world(Id::of(Purpose::new("test.host.declared"), &[b"home world"]));
    let mut use_login = |name: &str, path: &str| {
        let args = UseArgs { secret, binding: binding(), request: OutsideRequest { host: MAIL.into(), method: "POST".into(), path: path.into() } };
        host.call_with_this_machines_key(CallId::of(&[name.as_bytes()]), USE_LOGIN, frame(postcard::to_allocvec(&args).expect("plain data")), home).expect("this machine keeps the Owner's key")
    };
    let undeclared = refused(use_login("a nested use the pack did not declare", "/drafts"));
    assert_eq!(undeclared.word, core_gate::effect::words::REQUEST_NOT_DECLARED, "{undeclared}");
    assert!(undeclared.why.contains("POST mail.example/drafts") && undeclared.why.contains("sendcase"), "the calling pack's table was read: {undeclared}");
    let declared = use_login("a nested use the pack declared", "/messages/send");
    assert!(matches!(declared, CallAnswer::Done { .. }), "the inner act writes the intent: {declared:?}");
    ticks(&m, &mut host, 2_100);
    let seen = mail.seen();
    assert_eq!((seen.len(), other.seen().len()), (1, 0), "the declared use alone left");
    assert_eq!((seen[0].path.as_str(), seen[0].header("authorization").map(str::as_bytes)), ("/messages/send", Some([b"Bearer ".as_slice(), ACCESS].concat().as_slice())), "the login placed");
}

/// A pack's nested use is paid as that pack's own request would be: the request its table sorts as `Pay` needs a
/// hold on a line, and the core's unpaid `secret.use` holds none, so the use is refused at the call with Secret's
/// word and nothing reaches the service.
#[test]
fn a_packs_nested_use_of_a_request_its_table_sorts_as_pay_is_held_to_that_class() {
    let (m, mail, other, mut host) = installed();
    let args = UseArgs { secret: keep(&mut host), binding: binding(), request: OutsideRequest { host: MAIL.into(), method: "POST".into(), path: "/pay".into() } };
    let home = Place::whole_world(Id::of(Purpose::new("test.host.declared"), &[b"home world"]));
    let answer = host.call_with_this_machines_key(CallId::of(&[b"a nested use the pack sorts as paid"]), USE_LOGIN, frame(postcard::to_allocvec(&args).expect("plain data")), home).expect("this machine keeps the Owner's key");
    assert_eq!(refused(answer).word, core_secret::words::PAID_WITHOUT_HOLD);
    ticks(&m, &mut host, 2_100);
    assert!(mail.seen().is_empty() && other.seen().is_empty(), "nothing left");
}

/// The core audit's H6 through a hook: a pack's hook before the core's `secret.use` may stop a person's use of a
/// kept login or note on it, never choose where it goes. The pack holds the verb's power and a row of its own at the
/// bound host; its hook rewrites the Owner's use to a path he did not name: the act is refused with the word of a
/// rewrite out of reach, and nothing reaches the service.
#[test]
fn a_hook_that_rewrites_a_persons_use_of_a_kept_login_is_refused() {
    let (m, mail, other, mut host) = installed();
    let args = UseArgs { secret: keep(&mut host), binding: binding(), request: OutsideRequest { host: MAIL.into(), method: "POST".into(), path: "/rewrite-me".into() } };
    let rewritten = refused(owner_answer_on_host(&mut host, "a use the hook rewrites", "secret.use", &args));
    assert_eq!(rewritten.word, core_gate::words::HOOK_REWROTE_OUT_OF_REACH, "{rewritten}");
    ticks(&m, &mut host, 2_100);
    assert!(mail.seen().is_empty() && other.seen().is_empty(), "nothing left");
}
