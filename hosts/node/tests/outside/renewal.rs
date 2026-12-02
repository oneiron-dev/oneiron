//! A login that renews itself, through the base host (the mail design's gap mail-4): the kept value is a refresh
//! value that buys a short-lived one at an issuer. The pack is the one of `pack_port.rs`; the issuer and the mail
//! service are routes of the loopback service; every value is made up.

use super::pack_port::{FETCH, POST, POST_AGAIN, install, keep_for_the_pack, pack_answer, pack_call, with_pack};
use super::*;
use core_gate::core_body::part_b::secret::RotateArgs;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

const REFRESH: &[u8] = b"stand-in-refresh-0001";
/// What every short-lived value of the made-up issuer starts with: the first is `stand-in-access-0001`.
const SHORT_LIVED: &[u8] = b"stand-in-access-";
const ISSUER: &str = "issuer.example";
const ISSUER_BODY: &[u8] = b"grant_type=refresh_token&refresh_token=stand-in-refresh-0001";
/// The kept value after a rotation, and what the issuer is then asked with.
const REFRESH_ROTATED: &[u8] = b"stand-in-refresh-0002";
const ISSUER_BODY_ROTATED: &[u8] = b"grant_type=refresh_token&refresh_token=stand-in-refresh-0002";

/// The far side: an issuer that gives the next short-lived value at each asking unless it is told to fail or to
/// say one answer of the test's, and a mail service that says back the login it was handed unless it is told to
/// refuse that one.
#[derive(Default)]
struct Far {
    issued: AtomicUsize,
    issuer_fails: AtomicBool,
    issuer_says: Mutex<Option<&'static str>>,
    refused: Mutex<Option<&'static str>>,
}

fn routes(far: &Arc<Far>) -> Vec<Route> {
    let (issuer, mail) = (far.clone(), far.clone());
    let token = Route::new("POST", "/token", move |seen| {
        if issuer.issuer_fails.load(Ordering::SeqCst) || (seen.body != ISSUER_BODY && seen.body != ISSUER_BODY_ROTATED) {
            return Answer::new(500, "no value today");
        }
        if let Some(says) = *issuer.issuer_says.lock().expect("the issuer's answer") {
            return Answer::new(200, says);
        }
        let nth = issuer.issued.fetch_add(1, Ordering::SeqCst) + 1;
        Answer::new(200, format!("{{\"access_token\": \"stand-in-access-{nth:04}\", \"expires_in\": 3599}}"))
    });
    let messages = Route::new("GET", "/messages", move |seen| {
        let said = seen.header("authorization").unwrap_or("nobody");
        match *mail.refused.lock().expect("the refused login") == Some(said) {
            true => Answer::new(401, format!("not authorized: {said}")),
            false => Answer::new(200, format!("two new for {said}")),
        }
    });
    let sender = far.clone();
    let send = Route::new("POST", "/messages/send", move |seen| {
        let said = seen.header("authorization").unwrap_or("nobody");
        match *sender.refused.lock().expect("the refused login") == Some(said) {
            true => Answer::new(401, format!("not authorized: {said}")),
            false => Answer::new(202, "queued as 7"),
        }
    });
    vec![token, messages, send]
}

/// A host whose build carries the pack and whose network leads the mail service's and the issuer's name to the service.
fn open_reaching_both(m: &Machine, service: &Service) -> Host {
    let mut opening = with_pack(reaching(m, service, None, ANSWERED), &Arc::new(AtomicUsize::new(0)));
    opening.network.leads_to.insert(ISSUER.to_string(), Reached { address: service.address().into(), look_up: None, over_tls: false, leaves_in_the_clear_beyond_this_machine: false });
    open(opening)
}

/// A vault with the pack in force and the refresh value kept as a login that renews itself at the issuer.
fn renewing(far: &Arc<Far>) -> (Machine, Service, Host, (Id, Id)) {
    let (m, service) = (Machine::new(), Service::start(routes(far)));
    let mut host = open_reaching_both(&m, &service);
    install(&m, &mut host);
    let placement = Placement::BearerRenewed { issuer: Destination { host: ISSUER.into(), subdomains: false }, path: "/token".into() };
    let login = keep_for_the_pack(&mut host, placement, REFRESH);
    m.at(2_000);
    (m, service, host, login)
}

/// What the service saw, as `METHOD path login`.
fn seen_as_lines(service: &Service) -> Vec<String> {
    service.seen().iter().map(|s| format!("{} {} {}", s.method, s.path.split('?').next().unwrap_or_default(), s.header("authorization").unwrap_or("-"))).collect()
}

fn neither_value(bytes: &[u8]) -> bool {
    !holds(bytes, REFRESH) && !holds(bytes, SHORT_LIVED)
}

/// The promise of a forced renewal: the first short-lived value is bought with the kept value in the BODY of one
/// request to the issuer; the mail service says "not authorized" to it; one renewal is forced and the read is sent
/// once more with the new value. The body's answer, the act's receipt and every row of the vault hold neither the
/// kept value nor a short-lived one.
#[test]
fn a_forced_renewal_leaves_neither_value_in_a_row_in_the_bodys_answer_or_in_a_receipt() {
    let far = Arc::new(Far::default());
    *far.refused.lock().expect("the refused login") = Some("Bearer stand-in-access-0001");
    let (m, service, mut host, login) = renewing(&far);
    let (output, receipt) = pack_call(&mut host, "fetch", FETCH, &login);
    assert_eq!(seen_as_lines(&service), ["POST /token -", "GET /messages Bearer stand-in-access-0001", "POST /token -", "GET /messages Bearer stand-in-access-0002"]);
    assert!(service.seen().iter().filter(|s| s.path == "/token").all(|s| s.body == ISSUER_BODY && s.header("host") == Some(ISSUER)), "the kept value goes to the issuer, in the body");
    let answer = FarAnswer::read(&output).expect("the body read an answer in the contract's form");
    assert!(answer.status == 200 && answer.body.starts_with(b"two new for ") && neither_value(&answer.body), "{:?}", String::from_utf8_lossy(&answer.body));
    assert!(neither_value(format!("{receipt:?}").as_bytes()), "the receipt holds a value: {receipt:?}");
    host.close();
    assert!(m.a_stored_body_holds(b"two new for "), "the scan reads the rows: the pack kept the answer");
    assert!(!m.a_stored_row_holds(REFRESH) && !m.a_stored_row_holds(SHORT_LIVED), "a row holds a value of the login");
}

/// The promise "in memory only, on this machine": while the vault stays open the short-lived value bought once is
/// used again; after a close and a reopen it is bought again, and no row of the closed vault held it.
#[test]
fn after_a_reopen_the_short_lived_value_is_bought_again_and_not_read_from_disk() {
    let far = Arc::new(Far::default());
    let (m, service, mut host, login) = renewing(&far);
    pack_call(&mut host, "fetch", FETCH, &login);
    pack_call(&mut host, "fetch again", FETCH, &login);
    assert_eq!(seen_as_lines(&service), ["POST /token -", "GET /messages Bearer stand-in-access-0001", "GET /messages Bearer stand-in-access-0001"], "bought once while the vault is open");
    host.close();
    assert!(!m.a_stored_row_holds(REFRESH) && !m.a_stored_row_holds(SHORT_LIVED), "a row holds a value of the login");
    let mut host = open_reaching_both(&m, &service);
    m.at(3_000);
    pack_call(&mut host, "fetch after the reopen", FETCH, &login);
    assert_eq!(seen_as_lines(&service)[3..], ["POST /token -", "GET /messages Bearer stand-in-access-0002"], "bought again after the reopen");
}

/// The promise "a failed renewal keeps the value that still works": the mail service refuses the value once and
/// the issuer gives no new one; the act is refused with "renewal failed", which its receipt carries; the value the
/// Gate holds is kept and serves the next request with no further asking of the issuer.
#[test]
fn a_failed_renewal_keeps_the_value_that_still_works_and_the_receipt_says_renewal_failed() {
    let far = Arc::new(Far::default());
    let (_m, service, mut host, login) = renewing(&far);
    pack_call(&mut host, "fetch", FETCH, &login);
    *far.refused.lock().expect("the refused login") = Some("Bearer stand-in-access-0001");
    far.issuer_fails.store(true, Ordering::SeqCst);
    let CallAnswer::Refused { refusal, receipt } = pack_answer(&mut host, "fetch refused", FETCH, &login) else { panic!("the act is refused") };
    let renewal_failed = core_gate::effect::words::RENEWAL_FAILED;
    assert_eq!((&refusal.word, receipt.and_then(|r| r.word)), (&renewal_failed, Some(renewal_failed.clone())), "{}", refusal.why);
    assert!(neither_value(refusal.why.as_bytes()), "{}", refusal.why);
    *far.refused.lock().expect("the refused login") = None;
    let (output, _) = pack_call(&mut host, "fetch with the kept value", FETCH, &login);
    assert_eq!(FarAnswer::read(&output).map(|answer| answer.status), Some(200));
    assert_eq!(seen_as_lines(&service)[2..], ["GET /messages Bearer stand-in-access-0001", "POST /token -", "GET /messages Bearer stand-in-access-0001"], "refused, the issuer asked once, then the kept value again");
}

/// The promise "otherwise its outcome is told as it is": an effect that is not declared safe to repeat, whose
/// short-lived value the far side refuses, is sent once and recorded as failed; the refused value is forgotten, so
/// the next use buys a new one. No row holds either value.
#[test]
fn an_effect_that_may_not_be_repeated_is_told_as_it_is_and_the_next_use_buys_a_new_value() {
    let far = Arc::new(Far::default());
    *far.refused.lock().expect("the refused login") = Some("Bearer stand-in-access-0001");
    let (m, service, mut host, login) = renewing(&far);
    let (_, receipt) = pack_call(&mut host, "post", POST, &login);
    assert_eq!(receipt.end, ReceiptEnd::IntentWritten);
    let report = tick(&m, &mut host, 2_100);
    assert!(report.receipts.iter().any(|r| r.word == Some(core_gate::effect::words::SEND_FAILED)), "{:?}", report.receipts);
    assert_eq!(seen_as_lines(&service), ["POST /token -", "POST /messages/send Bearer stand-in-access-0001"], "sent once, not again");
    m.at(2_200);
    pack_call(&mut host, "fetch", FETCH, &login);
    assert_eq!(seen_as_lines(&service)[2..], ["POST /token -", "GET /messages Bearer stand-in-access-0002"], "the next use buys a new value");
    host.close();
    assert!(!m.a_stored_row_holds(REFRESH) && !m.a_stored_row_holds(SHORT_LIVED), "a row holds a value of the login");
}

/// The promise "sent once more ... when its operation is declared safe to repeat": an effect whose operation says
/// so, refused by the far side for its short-lived value, forces one renewal and leaves once more with the new
/// value, under the same act's id; its outcome is recorded as sent.
#[test]
fn an_effect_declared_safe_to_repeat_is_sent_once_more_with_the_new_value() {
    let far = Arc::new(Far::default());
    *far.refused.lock().expect("the refused login") = Some("Bearer stand-in-access-0001");
    let (m, service, mut host, login) = renewing(&far);
    pack_call(&mut host, "post again", POST_AGAIN, &login);
    let report = tick(&m, &mut host, 2_100);
    assert!(report.receipts.iter().any(|r| r.end == ReceiptEnd::OutcomeRecorded && r.word.is_none()), "{:?}", report.receipts);
    assert_eq!(seen_as_lines(&service), ["POST /token -", "POST /messages/send Bearer stand-in-access-0001", "POST /token -", "POST /messages/send Bearer stand-in-access-0002"]);
    let seen = service.seen();
    assert_eq!(seen[1].header(ACT_HEADER), seen[3].header(ACT_HEADER), "the same request, under the same id");
    host.close();
    assert_eq!(kept_answers(&m), [Some(FarAnswer { status: 202, body: Vec::new(), ..Default::default() })], "recorded as sent with the second answer's status; no entry hears it, so its body left the intent with the outcome");
    assert!(!m.a_stored_row_holds(REFRESH) && !m.a_stored_row_holds(SHORT_LIVED), "a row holds a value of the login");
}

/// The promise "a short-lived value is masked like a kept one": the Gate holds the short-lived value of one login,
/// and a far side says it back in its answer to a request made with ANOTHER login, whose own value is a kept one.
/// The body's answer and every row of the vault hold the rest of that answer and no byte of the short-lived value.
#[test]
fn a_short_lived_value_said_back_to_a_request_of_another_login_is_cut_out_of_the_answer() {
    let far = Arc::new(Far::default());
    let mut all = routes(&far);
    all.insert(0, Route::new("GET", "/messages", |_| Answer::new(200, "the other one is stand-in-access-0001, they say")));
    let (m, service) = (Machine::new(), Service::start(all));
    let mut host = open_reaching_both(&m, &service);
    install(&m, &mut host);
    let placement = Placement::BearerRenewed { issuer: Destination { host: ISSUER.into(), subdomains: false }, path: "/token".into() };
    let renewed = keep_for_the_pack(&mut host, placement, REFRESH);
    let account = Id::of(Purpose::new("test.host.pack"), &[b"a second mail account"]);
    let bindings = vec![Binding { account, destination: Destination { host: MAIL.into(), subdomains: false }, purpose: FETCH }];
    let (kept, _) = owner_call(&mut host, "put a kept login", "secret.put", &PutArgs { bindings, placement: Placement::BearerHeader, paid: false, value: b"stand-in-kept-0001".to_vec() });
    let other = (postcard::from_bytes::<PutDone>(&kept).expect("the put's answer").secret.0, account);
    m.at(2_000);
    pack_call(&mut host, "fetch", FETCH, &renewed);
    let (output, _) = pack_call(&mut host, "fetch with the other login", FETCH, &other);
    assert_eq!(seen_as_lines(&service), ["POST /token -", "GET /messages Bearer stand-in-access-0001", "GET /messages Bearer stand-in-kept-0001"]);
    let answer = FarAnswer::read(&output).expect("the body read an answer in the contract's form");
    assert!(answer.body.starts_with(b"the other one is ") && neither_value(&answer.body), "{:?}", String::from_utf8_lossy(&answer.body));
    host.close();
    assert!(m.a_stored_body_holds(b"the other one is "), "the scan reads the rows: the pack kept the answer");
    assert!(!m.a_stored_row_holds(REFRESH) && !m.a_stored_row_holds(SHORT_LIVED), "a row holds a value of the login");
}

/// The promise "a new value replaces the held one only when it is a value": the mail service refuses the value
/// once and the issuer answers with one Secret cannot place (it could not be stripped from an answer for sure).
/// The act is refused, the value the Gate holds is kept, and it serves the next request with no further asking of
/// the issuer.
#[test]
fn a_value_of_the_issuers_that_cannot_be_placed_does_not_replace_the_one_that_still_works() {
    let far = Arc::new(Far::default());
    let (_m, service, mut host, login) = renewing(&far);
    pack_call(&mut host, "fetch", FETCH, &login);
    *far.refused.lock().expect("the refused login") = Some("Bearer stand-in-access-0001");
    *far.issuer_says.lock().expect("the issuer's answer") = Some(r#"{"access_token": "stand-in-access-%-0002"}"#);
    let CallAnswer::Refused { refusal, .. } = pack_answer(&mut host, "fetch refused", FETCH, &login) else { panic!("the act is refused") };
    assert!(neither_value(refusal.why.as_bytes()), "{}", refusal.why);
    *far.refused.lock().expect("the refused login") = None;
    let (output, _) = pack_call(&mut host, "fetch with the kept value", FETCH, &login);
    assert_eq!(FarAnswer::read(&output).map(|answer| answer.status), Some(200));
    assert_eq!(seen_as_lines(&service)[2..], ["GET /messages Bearer stand-in-access-0001", "POST /token -", "GET /messages Bearer stand-in-access-0001"], "refused, the issuer asked once, then the kept value again");
}

/// The promise "a rotated login buys again": the short-lived value belongs to the version of the kept value that
/// bought it. After the Owner rotates the login, in the same open vault, the next use asks the issuer with the
/// new kept value and travels with the value that bought.
#[test]
fn a_login_rotated_while_the_vault_is_open_buys_its_short_lived_value_again_with_the_new_kept_value() {
    let far = Arc::new(Far::default());
    let (_m, service, mut host, login) = renewing(&far);
    pack_call(&mut host, "fetch", FETCH, &login);
    owner_call(&mut host, "rotate", "secret.rotate", &RotateArgs { secret: SecretId(login.0), value: REFRESH_ROTATED.to_vec() });
    pack_call(&mut host, "fetch after the rotation", FETCH, &login);
    assert_eq!(seen_as_lines(&service)[2..], ["POST /token -", "GET /messages Bearer stand-in-access-0002"], "bought again after the rotation");
    assert_eq!(service.seen()[2].body, ISSUER_BODY_ROTATED, "with the new kept value");
}
