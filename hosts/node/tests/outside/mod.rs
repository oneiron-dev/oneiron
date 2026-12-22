//! What leaves the vault through the base host: a kept login used for a caller through the broker, by `Host::open`,
//! `call` and `tick`, against a service on this machine's loopback (`proofs-outside-service`). The login is made
//! up; no request goes to any other machine.

mod awaited;
mod declared_request;
mod ends;
mod handing;
mod looked_up;
mod looked_up_by_the_pack;
mod named;
mod pack_port;
mod renewal;
mod said_back;
mod tls;

use super::{Machine, frame};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_gate::core_body::part_a::setting::SlotValue;
use core_gate::core_body::part_b::effects::OUTSIDE_USE;
use core_gate::core_body::part_b::secret::{PutArgs, PutDone, USE, UseArgs};
use core_gate::effect::{IntentOutcome, IntentRow, LookUp, OutsidePort, SendOutcome};
use core_gate::tables::keys::KEEP_WHAT_WAS_SENT;
use core_gate::tick::{TickBudget, TickReport};
use core_gate::types::{CallAnswer, CallId, Receipt, ReceiptEnd};
use core_secret::SecretId;
use core_secret::broker::{Binding, Destination, OutsideRequest, Placement};
use core_setting::SettingPlace;
use core_pack_api::FarAnswer;
use core_pack_api::decls::setting::Value;
use host_node::outside::{ACT_HEADER, Address, CERTIFICATE_REFUSED, NAME_NOT_RESOLVED, NO_TLS_SESSION, Network, Reached, Resolver};
use host_node::{Host, Opening};
use proofs_host::{Answer, Authority, Certified, Mode, Route, Service, an_address_that_refuses, holds, open, owner_answer_on_host, owner_call};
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
    let reached = Reached { address: service.address().into(), look_up: look_up.map(str::to_string), over_tls: false, leaves_in_the_clear_beyond_this_machine: false };
    let network = Network { leads_to: [(MAIL.to_string(), reached)].into(), deadline, largest_answer: LARGEST_ANSWER, ..Network::reaching_nothing() };
    Opening { network, ..m.opening() }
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
    m.closed_store().snapshot().raw_rows().filter(|(key, _)| key.table.as_str() == "gate.intent").map(|(_, row)| read(row)).collect()
}

/// What the intents of the closed vault keep as the far side's answer, each read in the answer's one form.
fn kept_answers(m: &Machine) -> Vec<Option<FarAnswer>> {
    intents(m).into_iter().map(|intent| match intent.outcome {
        Some(IntentOutcome::Sent { answer }) => FarAnswer::read(&answer),
        _ => None,
    }).collect()
}

fn sends() -> Vec<Route> {
    vec![Route::new("POST", "/send", |_| Answer::new(200, "queued"))]
}

/// An opening whose network leads one other name to the service, and the mail service's name nowhere.
fn reaching_only_elsewhere(m: &Machine, service: &Service) -> Opening {
    let mut opening = reaching(m, service, None, ANSWERED);
    opening.network.leads_to = [("elsewhere.example".to_string(), Reached { address: service.address().into(), look_up: None, over_tls: false, leaves_in_the_clear_beyond_this_machine: false })].into();
    opening
}

/// A port a test counts its sends on.
struct Counted(AtomicUsize);

impl OutsidePort for Counted {
    fn send(&self, _act: Id, _request: &[u8]) -> SendOutcome {
        self.0.fetch_add(1, Ordering::SeqCst);
        SendOutcome::Sent { answer: FarAnswer { status: 200, body: Vec::new(), ..Default::default() }.encode() }
    }
    fn look_up(&self, _act: Id, _request: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}
