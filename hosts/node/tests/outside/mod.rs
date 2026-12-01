//! What leaves the vault through the base host: a kept login used for a caller through the broker, by `Host::open`,
//! `call` and `tick`, against a service on this machine's loopback (`proofs-outside-service`). The login is made
//! up; no request goes to any other machine.

mod ends;
mod handing;
mod looked_up;
mod looked_up_by_the_pack;
mod pack_port;
mod renewal;
mod said_back;

use super::{Machine, frame};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_gate::core_body::part_a::setting::SlotValue;
use core_gate::core_body::part_b::effects::OUTSIDE_USE;
use core_gate::core_body::part_b::secret::{PutArgs, PutDone, USE, UseArgs};
use core_gate::effect::{IntentOutcome, IntentRow, LookUp, OutsidePort, SendOutcome};
use core_gate::open::FORMAT_STAMP;
use core_gate::tables::keys::KEEP_WHAT_WAS_SENT;
use core_gate::tick::{TickBudget, TickReport};
use core_gate::types::{CallAnswer, CallId, Receipt, ReceiptEnd};
use core_secret::{Keystore, SecretId};
use core_secret::broker::{Binding, Destination, OutsideRequest, Placement};
use core_setting::SettingPlace;
use core_pack_api::FarAnswer;
use core_pack_api::decls::setting::Value;
use host_node::outside::{ACT_HEADER, Network, Reached};
use host_node::{Host, Opening};
use proofs_harness::recording::holds;
use proofs_outside_service::{Answer, Mode, Route, Service};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

/// A made-up login: never a real token.
const ACCESS: &[u8] = b"stand-in-access-0001";
const MAIL: &str = "mail.example";

fn binding() -> Binding {
    Binding { account: Id::of(Purpose::new("test.host.account"), &[b"the mail account"]), destination: Destination { host: MAIL.into(), subdomains: false }, purpose: USE }
}

/// The deadline of a test whose every request is answered: long, so that a busy machine fails no test.
const ANSWERED: Duration = Duration::from_secs(10);

/// The most bytes of one answer the hosts of these tests read.
const LARGEST_ANSWER: usize = 65_536;

/// An opening whose network leads the one name to the service, with this deadline for each request.
fn reaching(m: &Machine, service: &Service, look_up: Option<&str>, deadline: Duration) -> Opening {
    let reached = Reached { address: service.address(), look_up: look_up.map(str::to_string), leaves_in_the_clear_beyond_this_machine: false };
    let network = Network { leads_to: [(MAIL.to_string(), reached)].into(), deadline, largest_answer: LARGEST_ANSWER };
    Opening { network, ..m.opening() }
}

fn open(opening: Opening) -> Host {
    Host::open(opening).unwrap_or_else(|refusal| panic!("the vault opens: {refusal}"))
}

/// One call of the Owner, proved by the key this machine signs with: the Gate's answer as it is.
fn owner_answer<T: serde::Serialize>(host: &mut Host, name: &str, verb: &'static str, args: &T) -> CallAnswer {
    let input = frame(postcard::to_allocvec(args).expect("plain data"));
    host.call_with_this_machines_key(CallId::of(&[name.as_bytes()]), Name::new(verb), input, core_vault::log::log_place()).expect("this machine keeps the Owner's key")
}

fn owner_call<T: serde::Serialize>(host: &mut Host, name: &str, verb: &'static str, args: &T) -> (Vec<u8>, Receipt) {
    match owner_answer(host, name, verb, args) {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("the Owner's call of {verb} is done: {other:?}"),
    }
}

/// The Owner keeps the login.
fn keep(host: &mut Host) -> SecretId {
    let put = PutArgs { bindings: vec![binding()], placement: Placement::BearerHeader, paid: false, value: ACCESS.to_vec() };
    let (kept, _) = owner_call(host, "put", "secret.put", &put);
    postcard::from_bytes::<PutDone>(&kept).expect("the put's answer").secret
}

/// The Owner keeps the login and asks for one use of it: `POST /send` at the mail service. The use leaves as an
/// intent, and its answer holds no byte of the login.
fn keep_and_use(host: &mut Host) {
    let request = OutsideRequest { host: MAIL.into(), method: "POST".into(), path: "/send".into() };
    let args = UseArgs { secret: keep(host), binding: binding(), request };
    let (output, receipt) = owner_call(host, "use", "secret.use", &args);
    assert_eq!(receipt.end, ReceiptEnd::IntentWritten, "the request leaves as an intent");
    assert!(!holds(&output, ACCESS), "the caller never sees the bytes");
}

fn tick(m: &Machine, host: &mut Host, at: u64) -> TickReport {
    m.at(at);
    let report = host.tick(TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    report
}

/// The Store of the closed vault: the host opens its folder again with the machine's keystore (no verb shows every
/// row).
fn closed_store(m: &Machine) -> core_store::Store {
    let mut keystore = Keystore::open(&m.keys()).expect("the keystore opens again");
    let (_, key) = keystore.file_key_for_folder(&m.data()).expect("the Store's file key, found by the folder");
    core_store::Store::open(&m.data(), key, FORMAT_STAMP).expect("the Store opens again").0
}

/// The Owner switches on the normal Setting "keep what was sent" by the core's own set verb (card T12, "How the
/// answer comes back"). Off, the default, an intent keeps the far side's status alone once its outcome is recorded
/// (or, with an entry that hears it, once the entry has heard it); on, it keeps the request and the whole answer.
/// A test whose promise is about what the far side answered asks for it.
fn keep_what_was_sent(host: &mut Host) {
    let on = SlotValue { key: KEEP_WHAT_WAS_SENT, place: SettingPlace::Vault, value: Value::Bool(true) };
    owner_call(host, "keep what was sent", "setting.set", &on);
}

/// The intents of the closed vault, each read by the one strict reader of stored forms: a row of the table that
/// does not read fails the test, so that a changed form never reads as "no intent".
fn intents(m: &Machine) -> Vec<IntentRow> {
    let read = |row: &core_rows::store::Row| row.read_in_form::<IntentRow>().unwrap_or_else(|_| panic!("an intent's row reads in its stored form"));
    closed_store(m).snapshot().raw_rows().filter(|(key, _)| key.table.as_str() == "gate.intent").map(|(_, row)| read(row)).collect()
}

/// What the intents of the closed vault keep as the far side's answer, each read in the answer's one form.
fn kept_answers(m: &Machine) -> Vec<Option<FarAnswer>> {
    intents(m).into_iter().map(|intent| match intent.outcome {
        Some(IntentOutcome::Sent { answer }) => FarAnswer::read(&answer),
        _ => None,
    }).collect()
}

/// True when a row of the closed vault holds `value`, read as it is stored.
fn a_row_holds(m: &Machine, value: &[u8]) -> bool {
    closed_store(m).snapshot().raw_rows().any(|(_, row)| holds(&row.body, value))
}

fn sends() -> Vec<Route> {
    vec![Route::new("POST", "/send", |_| Answer::new(200, "queued"))]
}

/// The promise of the broker through the base host: a kept login is used for a caller and arrives at the service in
/// the header, once, under the act's id; the intent of a vault that keeps what was sent keeps the far side's status
/// and body; the caller's answer and every row of the vault, the kept request among them, hold no byte of the
/// login; after a close, a reopen and two ticks the service has still seen one request.
#[test]
fn a_kept_login_reaches_the_service_in_the_header_once_and_a_reopen_sends_nothing_again() {
    let (m, service) = (Machine::new(), Service::start(sends()));
    let mut host = open(reaching(&m, &service, None, ANSWERED));
    keep_what_was_sent(&mut host);
    keep_and_use(&mut host);
    assert!(service.seen().is_empty(), "nothing leaves inside call");
    let report = tick(&m, &mut host, 3_000);
    assert!(report.receipts.iter().any(|r| r.end == ReceiptEnd::OutcomeRecorded && r.word.is_none()), "the answer is recorded: {:?}", report.receipts);
    let seen = service.seen();
    assert_eq!(seen.len(), 1, "sent once");
    assert_eq!((seen[0].method.as_str(), seen[0].path.as_str(), seen[0].header("host")), ("POST", "/send", Some(MAIL)));
    assert_eq!(seen[0].header("authorization").map(str::as_bytes), Some([b"Bearer ".as_slice(), ACCESS].concat().as_slice()));
    host.close();
    assert_eq!(seen[0].header(ACT_HEADER).map(str::to_string), intents(&m).first().map(|intent| intent.key.sent_under().to_hex()), "the act's id travels");
    assert_eq!(kept_answers(&m), [Some(FarAnswer { status: 200, body: b"queued".to_vec() })], "the intent keeps the far side's status and body");
    assert!(a_row_holds(&m, MAIL.as_bytes()), "the scan reads the rows: the intent names its destination");
    assert!(!a_row_holds(&m, ACCESS), "a row holds the login");
    let mut host = open(reaching(&m, &service, None, ANSWERED));
    tick(&m, &mut host, 4_000);
    tick(&m, &mut host, 5_000);
    assert_eq!(service.seen().len(), 1, "still one request after a reopen");
    host.close();
    assert!(!a_row_holds(&m, ACCESS), "a row holds the login");
}

/// The promise "a deadline that runs out after the dispatch is unknown, never failed": a service that takes the
/// request and never answers leaves the intent with its outcome unknown and an ask to the Owner, and a second tick
/// sends nothing by itself.
#[test]
fn a_service_that_never_answers_leaves_the_outcome_unknown_and_a_second_tick_sends_nothing() {
    let (m, service) = (Machine::new(), Service::start(sends()));
    service.set(Mode::NeverAnswer);
    let mut host = open(reaching(&m, &service, None, Duration::from_millis(150)));
    keep_and_use(&mut host);
    let report = tick(&m, &mut host, 3_000);
    let unknown = core_gate::effect::words::SEND_OUTCOME_UNKNOWN;
    assert!(report.receipts.iter().any(|r| r.end == ReceiptEnd::Held && r.word == Some(unknown.clone())), "{:?}", report.receipts);
    assert_eq!(service.seen().len(), 1, "the request left once");
    tick(&m, &mut host, 4_000);
    assert_eq!(service.seen().len(), 1, "a second tick sends nothing by itself");
    host.close();
    assert!(!a_row_holds(&m, ACCESS), "a row holds the login");
}

/// The door of a look-up: an answer lost on the way (the far side did the work, the client gave up) is found by
/// asking the far side for the act's id, and the send is recorded as sent with no second send.
#[test]
fn an_answer_lost_on_the_way_is_found_by_a_look_up_of_the_acts_id() {
    let mut routes = sends();
    routes.push(Route::new("GET", "/sent/*", |_| Answer::new(200, "queued")));
    let (m, service) = (Machine::new(), Service::start(routes));
    service.set_for_next(Mode::AnswerTooLate);
    // One deadline bounds the send, which is meant to run out, and the look-up, which is answered: long enough
    // that a busy machine answers the look-up inside it.
    let mut host = open(reaching(&m, &service, Some("/sent/"), Duration::from_secs(2)));
    keep_what_was_sent(&mut host);
    keep_and_use(&mut host);
    let report = tick(&m, &mut host, 3_000);
    assert!(report.receipts.iter().any(|r| r.end == ReceiptEnd::OutcomeRecorded && r.word.is_none()), "{:?}", report.receipts);
    let seen = service.seen();
    assert_eq!(seen.iter().map(|s| s.method.as_str()).collect::<Vec<_>>(), ["POST", "GET"], "one send, one look-up");
    assert_eq!(Some(seen[1].path.as_str()), seen[0].header(ACT_HEADER).map(|id| format!("/sent/{id}")).as_deref());
    assert_eq!(seen[1].header("authorization"), seen[0].header("authorization"), "a look-up carries the login as the send did");
    host.close();
    assert_eq!(kept_answers(&m), [Some(FarAnswer { status: 200, body: b"queued".to_vec() })], "the intent keeps the answer the look-up found");
}

/// The promise "failed means no byte left": a refused connection, and a name the host is handed no address for,
/// end the send as failed with the Gate's word, and nothing reaches the service.
#[test]
fn a_refused_connection_and_a_name_with_no_address_fail_the_send_before_any_byte_leaves() {
    let failed = core_gate::effect::words::SEND_FAILED;
    let (m, mut service) = (Machine::new(), Service::start(sends()));
    service.refuse_connections();
    let mut host = open(reaching(&m, &service, None, ANSWERED));
    keep_and_use(&mut host);
    let report = tick(&m, &mut host, 3_000);
    assert!(report.receipts.iter().any(|r| r.word == Some(failed.clone())), "{:?}", report.receipts);

    let (m, service) = (Machine::new(), Service::start(sends()));
    let mut host = open(reaching_only_elsewhere(&m, &service));
    keep_and_use(&mut host);
    let report = tick(&m, &mut host, 3_000);
    assert!(report.receipts.iter().any(|r| r.word == Some(failed.clone())), "{:?}", report.receipts);
    assert!(service.seen().is_empty());
}

/// An opening whose network leads one other name to the service, and the mail service's name nowhere.
fn reaching_only_elsewhere(m: &Machine, service: &Service) -> Opening {
    let mut opening = reaching(m, service, None, ANSWERED);
    opening.network.leads_to = [("elsewhere.example".to_string(), Reached { address: service.address(), look_up: None, leaves_in_the_clear_beyond_this_machine: false })].into();
    opening
}

/// The door of the fill, one way: a host whose network reaches nothing fills no leaving port, so the Gate refuses a
/// use of a login at the call with "not available here", and no intent is written.
#[test]
fn a_host_that_reaches_nothing_fills_no_leaving_port_and_a_use_is_refused_at_the_call() {
    let m = Machine::new();
    let mut host = open(m.opening());
    let args = UseArgs { secret: keep(&mut host), binding: binding(), request: OutsideRequest { host: MAIL.into(), method: "POST".into(), path: "/send".into() } };
    let CallAnswer::Refused { refusal, .. } = owner_answer(&mut host, "use", "secret.use", &args) else { panic!("the use is refused at the call") };
    assert_eq!(refusal.word, core_gate::words::NOT_AVAILABLE_HERE);
    host.close();
    assert!(kept_answers(&m).is_empty(), "no intent is written");
}

/// The other way: a host whose network reaches one destination fills the leaving ports, whichever name a request
/// then goes to: the use is admitted at the call and leaves as an intent.
#[test]
fn a_host_that_reaches_one_destination_fills_the_leaving_ports_and_a_use_leaves_as_an_intent() {
    let (m, service) = (Machine::new(), Service::start(sends()));
    let mut host = open(reaching_only_elsewhere(&m, &service));
    keep_and_use(&mut host);
    host.close();
    assert_eq!(kept_answers(&m), [None], "one intent, not yet sent");
}

/// A port a test counts its sends on.
struct Counted(AtomicUsize);

impl OutsidePort for Counted {
    fn send(&self, _act: Id, _request: &[u8]) -> SendOutcome {
        self.0.fetch_add(1, Ordering::SeqCst);
        SendOutcome::Sent { answer: FarAnswer { status: 200, body: Vec::new() }.encode() }
    }
    fn look_up(&self, _act: Id, _request: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}

/// The door of `Opening::ports`: a value the opener hands in under a declared port's name is kept, and the host's
/// own port does not stand in its place.
#[test]
fn a_port_the_opener_hands_in_under_a_declared_name_is_kept() {
    let (m, service) = (Machine::new(), Service::start(sends()));
    let counted = Arc::new(Counted(AtomicUsize::new(0)));
    let mut opening = reaching(&m, &service, None, ANSWERED);
    opening.ports.outside.insert(OUTSIDE_USE, counted.clone());
    let mut host = open(opening);
    keep_and_use(&mut host);
    tick(&m, &mut host, 3_000);
    assert_eq!((counted.0.load(Ordering::SeqCst), service.seen().len()), (1, 0));
}
