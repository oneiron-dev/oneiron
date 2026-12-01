//! A pack's own declared port, end to end through the base host: a small pack compiled into the build with one
//! read outside and one effect outside, installed by the Owner, its requests answered by the loopback service.
//! A pack whose requests leave the vault's machines stands on this proof.

use super::*;
use core_base::register::Refusal;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::secret::{Destination as LoginDestination, RequestClass, RequestShape};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer as BodyAnswer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, LoginUse, OutcomeTold, OutsideOutcome, Pin, PortAnswer, PortCall, PortDecl,
    LookUpFrame, LookUpVerdict, PortOperation, Reach, RequestFrame, Undo, VerbDecl, Version,
};
use core_rows::scope::Place;

pub(super) const PACK: Name = Name::new("hostcase");
const MARK: Name = Name::new("hostcase.mark");
const FORM: Name = Name::new("hostcase.form");
const KEEP: Name = Name::new("hostcase.keep");
const WIRE_FETCH: Name = Name::new("hostcase.wire.fetch");
const WIRE_SEND: Name = Name::new("hostcase.wire.send");
pub(super) const FETCH: Name = Name::new("hostcase.fetch");
pub(super) const POST: Name = Name::new("hostcase.post");
const WIRE_SEND_AGAIN: Name = Name::new("hostcase.wire.send_again");
pub(super) const POST_AGAIN: Name = Name::new("hostcase.post_again");
const WIRE_SEND_LOOKED_UP: Name = Name::new("hostcase.wire.send_looked_up");
pub(super) const POST_LOOKED_UP: Name = Name::new("hostcase.post_looked_up");
const WIRE_SEND_WITH_LOOK_UP: Name = Name::new("hostcase.wire.send_with_look_up");
pub(super) const POST_WITH_LOOK_UP: Name = Name::new("hostcase.post_with_look_up");
pub(super) const WIRE: Name = Name::new("hostcase.wire");
const OUTCOME: Name = Name::new("hostcase.outcome");

/// The pack: one port with a read outside and an effect outside, a verb for each, and the entry only the core
/// calls, at which the pack hears what became of its effect. A second effect outside is declared safe to repeat,
/// a third declares a look-up, and a fourth declares one and shapes the look-up's request itself.
/// Its table of request classes sorts the one request it reads with as a read and the one it sends with as a send.
fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(MARK, MARK, Shape::Table)];
    d.effects = vec![EffectDecl { name: KEEP, guarded: false }];
    let operation = |name: Name, reach: Reach| PortOperation::new(name, reach, FORM, FORM);
    let send_again = PortOperation { safe_to_repeat: true, ..operation(WIRE_SEND_AGAIN, Reach::EffectOutside) };
    let send_looked_up = PortOperation { look_up: true, ..operation(WIRE_SEND_LOOKED_UP, Reach::EffectOutside) };
    d.ports_offered = vec![PortDecl::new(WIRE, FORM, FORM).with(operation(WIRE_FETCH, Reach::ReadOutside)).with(operation(WIRE_SEND, Reach::EffectOutside)).with(send_again).with(send_looked_up).with(PortOperation { look_up: true, ..operation(WIRE_SEND_WITH_LOOK_UP, Reach::EffectOutside) })];
    let write = |name: Name, undo: Undo| VerbDecl::write(name, FORM, FORM, REVERSIBLE_WORK, undo, &[KEEP]);
    let mut post = write(POST, Undo::OneWay).calling(WIRE, WIRE_SEND);
    post.on_outcome = Some(OUTCOME);
    let outcome = VerbDecl { callers: Callers::CoreOnly, ..write(OUTCOME, Undo::OneWay) };
    let post_looked_up = write(POST_LOOKED_UP, Undo::OneWay).calling(WIRE, WIRE_SEND_LOOKED_UP);
    d.verbs = vec![write(FETCH, Undo::ByVerb { verb: FETCH }).calling(WIRE, WIRE_FETCH), post, write(POST_AGAIN, Undo::OneWay).calling(WIRE, WIRE_SEND_AGAIN), post_looked_up, write(POST_WITH_LOOK_UP, Undo::OneWay).calling(WIRE, WIRE_SEND_WITH_LOOK_UP), outcome];
    d.grant_asked.powers.insert(OUTCOME);
    let shape = |method: &str, path: &str, class: RequestClass| RequestShape { host: MAIL.into(), method: method.into(), path: path.into(), class };
    d.requests.shapes = vec![shape("GET", "/messages", RequestClass::Read), shape("POST", "/messages/send", RequestClass::Send)];
    d
}

fn mark_key(what: &str) -> RowKey {
    RowKey::new(MARK, what.as_bytes().to_vec())
}

/// The pack's body. It counts how often its outcome entry ran: the count outlives a reopen of the vault.
struct Body {
    heard: Arc<AtomicUsize>,
}

impl Body {
    /// A request to the mail service that uses the kept login the caller names.
    fn frame(input: &[u8], method: &str, path: &str, body: &[u8]) -> Result<RequestFrame, Refusal> {
        let (login, account): (Id, Id) = read(input)?;
        let login = LoginUse { login, account, destination: LoginDestination { host: MAIL.into(), subdomains: false } };
        let query = vec![("q".to_string(), "is new".to_string())];
        let headers = vec![("content-type".to_string(), "text/plain".to_string())];
        Ok(RequestFrame { host: MAIL.into(), method: method.into(), path: path.into(), query, headers, body: body.to_vec(), login: Some(login), look_up: None })
    }
}

fn read<T: serde::de::DeserializeOwned>(input: &[u8]) -> Result<T, Refusal> {
    let bad = |what: &str| Refusal::new(Name::new("hostcase.bad_input"), what.to_string());
    let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad("no frame"))?;
    postcard::from_bytes(&frame.args).map_err(|_| bad("no arguments"))
}

impl CompiledBody for Body {
    fn pin(&self) -> Pin {
        declaration().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<BodyAnswer, Refusal> {
        let mark = |what: &str, value: &Vec<u8>| Batch::new().put(Draft::of(mark_key(what), MARK, cx.place, value));
        match name.as_str() {
            "hostcase.fetch" => match core.call_port(&PortCall::new(WIRE, WIRE_FETCH), &Self::frame(input, "GET", "/messages", b"")?.encode(), None) {
                PortAnswer::Answered(answer) => Ok(BodyAnswer { batch: mark("fetched", &answer), output: answer, ..BodyAnswer::default() }),
                PortAnswer::Refused(refusal) => Err(refusal),
                PortAnswer::Journalled(_) | PortAnswer::Held(_) | PortAnswer::DoneNotAtHand(_) => Err(Refusal::new(Name::new("hostcase.read_was_journalled"), "a read outside answers inside the act")),
            },
            "hostcase.post" | "hostcase.post_again" | "hostcase.post_looked_up" => {
                let operation = if name == &POST { WIRE_SEND } else if name == &POST_AGAIN { WIRE_SEND_AGAIN } else { WIRE_SEND_LOOKED_UP };
                let key = core.call_port(&PortCall::new(WIRE, operation), &Self::frame(input, "POST", "/messages/send", b"hello bob")?.encode(), None).journalled()?;
                Ok(BodyAnswer { output: postcard::to_allocvec(&key.number).expect("a number encodes"), ..BodyAnswer::default() })
            }
            "hostcase.post_with_look_up" => {
                // The look-up is the search of a mail service for the message's own id, which the pack made.
                let asked = LookUpFrame { method: "GET".into(), path: "/messages".into(), query: vec![("q".to_string(), "rfc822msgid:made-up-0001@mail.example".to_string())], headers: Vec::new() };
                let request = RequestFrame { look_up: Some(asked), ..Self::frame(input, "POST", "/messages/send", b"hello bob")? };
                let key = core.call_port(&PortCall::new(WIRE, WIRE_SEND_WITH_LOOK_UP), &request.encode(), None).journalled()?;
                Ok(BodyAnswer { output: postcard::to_allocvec(&key.number).expect("a number encodes"), ..BodyAnswer::default() })
            }
            "hostcase.outcome" => {
                let told: OutcomeTold = read(input)?;
                self.heard.fetch_add(1, Ordering::SeqCst);
                let heard = match told.outcome {
                    OutsideOutcome::Sent { answer } => answer,
                    OutsideOutcome::Failed { word } => word.as_str().as_bytes().to_vec(),
                    OutsideOutcome::NotConfirmed => b"not confirmed".to_vec(),
                };
                Ok(BodyAnswer { batch: mark("outcome", &heard), ..BodyAnswer::default() })
            }
            _ => Err(Refusal::new(Name::new("hostcase.no_such_verb"), "not a verb of hostcase")),
        }
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
    /// As a mail service's search answers: 200 with the messages it holds under the id, or 200 with none.
    fn read_look_up(&self, _: &Name, answer: &FarAnswer) -> LookUpVerdict {
        match (answer.status, holds(&answer.body, b"\"messages\"")) {
            (200, true) => LookUpVerdict::Taken(answer.clone()),
            (200, false) => LookUpVerdict::NotThere,
            _ => LookUpVerdict::CannotTell,
        }
    }
}

/// A body of the same pack under ANOTHER pin (a version this vault never took), whose reading of every look-up
/// is "taken": the reading no intent of the installed version may get.
pub(super) struct AnotherPin;

impl CompiledBody for AnotherPin {
    fn pin(&self) -> Pin {
        Pin { version: Version::new(9, 0, 0), ..declaration().pin() }
    }
    fn call(&self, _: &Name, _: &ActContext, _: &dyn View, _: &[u8], _: &dyn CoreCalls) -> Result<BodyAnswer, Refusal> {
        Err(Refusal::new(Name::new("hostcase.no_such_verb"), "another pin runs nothing here"))
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
    fn read_look_up(&self, _: &Name, answer: &FarAnswer) -> LookUpVerdict {
        LookUpVerdict::Taken(answer.clone())
    }
}

/// A world of the vault for the pack's rows.
fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.host.pack"), &[b"home world"]))
}

/// The opening of a build that carries the pack.
pub(super) fn with_pack(opening: Opening, heard: &Arc<AtomicUsize>) -> Opening {
    Opening { compiled: vec![declaration()], bodies: vec![Arc::new(Body { heard: heard.clone() })], ..opening }
}

/// The host of this test: the build carries the pack, the network leads the mail service's name to the service.
fn open_with_pack(m: &Machine, service: &Service, heard: &Arc<AtomicUsize>) -> Host {
    open(with_pack(reaching(m, service, None, ANSWERED), heard))
}

/// The Owner installs the pack; the tick runs its test run and brings it into force. Nothing by hand.
pub(super) fn install(m: &Machine, host: &mut Host) {
    let installed = host.call_with_this_machines_key(CallId::of(&[b"install"]), Name::new("pack.install"), frame(declaration().encode()), core_vault::log::log_place());
    assert!(matches!(installed, Some(CallAnswer::Done { .. })), "the Owner's install is done: {installed:?}");
    tick(m, host, 1_100);
}

/// The Owner keeps `value` as the login of the mail account for the verbs that use it (the purpose of a use is
/// the verb that asks): the login's id and the account, as the pack's verbs take them.
pub(super) fn keep_for_the_pack(host: &mut Host, placement: Placement, value: &[u8]) -> (Id, Id) {
    let account = Id::of(Purpose::new("test.host.pack"), &[b"the mail account"]);
    let bindings = [FETCH, POST, POST_AGAIN, POST_LOOKED_UP, POST_WITH_LOOK_UP].map(|purpose| Binding { account, destination: Destination { host: MAIL.into(), subdomains: false }, purpose }).to_vec();
    let (kept, _) = owner_call(host, "put", "secret.put", &PutArgs { bindings, placement, paid: false, value: value.to_vec() });
    (postcard::from_bytes::<PutDone>(&kept).expect("the put's answer").secret.0, account)
}

/// One call of the Owner of a verb of the pack, in the pack's world: the Gate's answer as it is.
pub(super) fn pack_answer(host: &mut Host, name: &str, verb: Name, args: &(Id, Id)) -> CallAnswer {
    let input = frame(postcard::to_allocvec(args).expect("plain data"));
    host.call_with_this_machines_key(CallId::of(&[name.as_bytes()]), verb, input, home()).expect("this machine keeps the Owner's key")
}

pub(super) fn pack_call(host: &mut Host, name: &str, verb: Name, args: &(Id, Id)) -> (Vec<u8>, Receipt) {
    match pack_answer(host, name, verb, args) {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("the Owner's call is done: {other:?}"),
    }
}

/// The value the pack wrote under `what`, read from the closed vault.
fn mark_of(m: &Machine, what: &str) -> Option<Vec<u8>> {
    m.closed_store().snapshot().get(&mark_key(what)).and_then(|row| row.read::<Vec<u8>>())
}

/// The promise a pack with a wire stands on, through `Host::open`, `call` and `tick` alone: a pack's declared port
/// is filled by the host from the declaration; its read outside leaves inside the act with the query, the
/// request's own header and the kept login, and its answer comes back to the body in the contract's form; its
/// effect outside leaves after the act's commit with its body, once; the pack hears the outcome at its entry
/// once, across a close and a reopen, and the intent then keeps the far side's status alone; and no row holds a
/// byte of the login.
#[test]
fn a_packs_read_outside_answers_inside_the_act_and_its_effects_outcome_is_heard_once_across_a_reopen() {
    let routes = vec![Route::new("GET", "/messages", |_| Answer::new(200, "two new")), Route::new("POST", "/messages/send", |_| Answer::new(202, "queued as 7"))];
    let (m, service, heard) = (Machine::new(), Service::start(routes), Arc::new(AtomicUsize::new(0)));
    let mut host = open_with_pack(&m, &service, &heard);
    install(&m, &mut host);
    let login = keep_for_the_pack(&mut host, Placement::BearerHeader, ACCESS);

    // The read outside: sent and answered inside the act.
    m.at(2_000);
    let (output, _) = pack_call(&mut host, "fetch", FETCH, &login);
    assert_eq!(FarAnswer::read(&output), Some(FarAnswer { status: 200, body: b"two new".to_vec(), ..Default::default() }), "the body read the far side's answer");
    let seen = service.seen();
    assert_eq!(seen.len(), 1, "the read left inside the act");
    assert_eq!((seen[0].method.as_str(), seen[0].path.as_str(), seen[0].header("content-type")), ("GET", "/messages?q=is%20new", Some("text/plain")), "the query and the request's own header are sent");
    assert_eq!(seen[0].header("authorization").map(str::as_bytes), Some([b"Bearer ".as_slice(), ACCESS].concat().as_slice()), "with the kept login placed");

    // The effect outside: journalled by the act, sent by the tick, once.
    m.at(2_100);
    let (_, receipt) = pack_call(&mut host, "post", POST, &login);
    assert_eq!((receipt.end, service.seen().len()), (ReceiptEnd::IntentWritten, 1), "nothing leaves inside the call");
    let report = tick(&m, &mut host, 2_200);
    assert!(report.receipts.iter().any(|r| r.end == ReceiptEnd::OutcomeRecorded), "{:?}", report.receipts);
    let seen = service.seen();
    assert_eq!(seen.len(), 2, "sent once, after the act's commit");
    assert_eq!((seen[1].method.as_str(), seen[1].path.as_str(), seen[1].body.as_slice()), ("POST", "/messages/send?q=is%20new", b"hello bob".as_slice()));
    assert_eq!(seen[1].header("authorization"), seen[0].header("authorization"));
    assert_eq!(heard.load(Ordering::SeqCst), 0, "the outcome is recorded and its telling is owed: the pack has not heard it yet");
    host.close();

    // Across a reopen: the pack hears the outcome at its entry, once, and nothing is sent again.
    let mut host = open_with_pack(&m, &service, &heard);
    for at in [3_000, 3_100, 3_200] {
        tick(&m, &mut host, at);
    }
    host.close();
    assert_eq!(heard.load(Ordering::SeqCst), 1, "the entry ran once");
    let told = mark_of(&m, "outcome").expect("the pack heard the outcome");
    assert_eq!(FarAnswer::read(&told), Some(FarAnswer { status: 202, body: b"queued as 7".to_vec(), ..Default::default() }), "the far side's answer, in the contract's form");
    assert_eq!(service.seen().len(), 2, "a reopen sends nothing again");
    assert_eq!(kept_answers(&m), [Some(FarAnswer { status: 202, body: Vec::new(), ..Default::default() })], "the entry heard the whole answer; after it the intent keeps the status alone");
    assert!(mark_of(&m, "fetched").is_some() && !m.a_stored_row_holds(ACCESS), "the pack's rows are there and no row holds the login");
}

/// Needs WEB-N1 and MW-2, through `Host::open`, `call` and `tick` alone: the far side's answer reaches the body
/// with the headers the contract names (`FarAnswer::headers`: the content type, the location, retry-after and the
/// rate-limit family), in lower case, from a read outside inside the act and from an effect's outcome at the
/// pack's entry. A cookie, a challenge and every other header are not handed; a handed value that says the kept
/// login back is stripped like the body; and the intent keeps the status alone once the pack has heard.
#[test]
fn a_far_sides_answer_reaches_the_body_with_its_named_headers_and_with_none_that_carries_a_login() {
    let slow = |_: &_| {
        let head = format!("HTTP/1.1 429 Slow\r\nContent-Type: application/json\r\nRetry-After: 30\r\nX-RateLimit-Reset: 1700000000\r\nSet-Cookie: session=stand-in-cookie-0001\r\nWWW-Authenticate: Bearer realm=\"mail\"\r\nLocation: /next?echo={login}\r\nX-RateLimit-{login}: 1\r\nServer: made-up\r\nContent-Length: 9\r\nConnection: close\r\n\r\nslow down", login = String::from_utf8_lossy(ACCESS));
        Answer::as_written(head)
    };
    let queued = |_: &_| Answer::as_written("HTTP/1.1 202 Accepted\r\nLocation: /messages/7\r\nSet-Cookie: session=stand-in-cookie-0001\r\nContent-Length: 11\r\nConnection: close\r\n\r\nqueued as 7");
    let routes = vec![Route::new("GET", "/messages", slow), Route::new("POST", "/messages/send", queued)];
    let (m, service, heard) = (Machine::new(), Service::start(routes), Arc::new(AtomicUsize::new(0)));
    let mut host = open_with_pack(&m, &service, &heard);
    install(&m, &mut host);
    let login = keep_for_the_pack(&mut host, Placement::BearerHeader, ACCESS);

    m.at(2_000);
    let (output, _) = pack_call(&mut host, "fetch", FETCH, &login);
    let answer = FarAnswer::read(&output).expect("the answer in the contract's form");
    assert_eq!((answer.status, answer.body.as_slice()), (429, b"slow down".as_slice()));
    assert_eq!((answer.header("content-type"), answer.header("retry-after"), answer.header("x-ratelimit-reset")), (Some("application/json"), Some("30"), Some("1700000000")), "the named headers, in lower case: {:?}", answer.headers);
    assert_eq!((answer.header("set-cookie"), answer.header("www-authenticate"), answer.header("server"), answer.header("content-length")), (None, None, None, None), "nothing else is handed: {:?}", answer.headers);
    assert!(answer.header("location").is_some_and(|location| location.starts_with("/next?echo=")), "the location is handed: {:?}", answer.headers);
    assert!(!holds(&output, ACCESS) && !holds(&output, b"stand-in-cookie-0001"), "no byte of the kept login or of the cookie reaches the body, in a value or in a header's NAME: {:?}", answer.headers);
    assert_eq!(answer.headers.len(), 4, "the header whose name said the login back is dropped whole: {:?}", answer.headers);

    m.at(2_100);
    let _ = pack_call(&mut host, "post", POST, &login);
    tick(&m, &mut host, 2_200);
    host.close();
    let mut host = open_with_pack(&m, &service, &heard);
    for at in [3_000, 3_100, 3_200] {
        tick(&m, &mut host, at);
    }
    host.close();
    let told = mark_of(&m, "outcome").expect("the pack heard the outcome");
    assert_eq!(FarAnswer::read(&told), Some(FarAnswer { status: 202, body: b"queued as 7".to_vec(), headers: vec![("location".to_string(), "/messages/7".to_string())] }), "the outcome carries the named header and no cookie");
    assert_eq!(kept_answers(&m), [Some(FarAnswer { status: 202, body: Vec::new(), ..Default::default() })], "after the entry heard it the intent keeps the status alone");
    assert!(!m.a_stored_row_holds(ACCESS) && !m.a_stored_row_holds(b"stand-in-cookie-0001"), "no row holds the login or the cookie");
}
