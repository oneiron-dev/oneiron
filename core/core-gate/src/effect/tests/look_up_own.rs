//! The look-up a pack shapes beside its request (card T12, "Unknown after a stop: GA-5, by the request's key";
//! `core_pack_api::RequestFrame::look_up`), at the Gate with a scripted port: what the port is handed, and the two
//! doors around it. The promise end to end, with a pack's body that reads the answer, is proved through the base
//! host against a service on the loopback.

use super::*;
use core_pack_api::{FarAnswer, LookUpFrame};

/// A send through an operation that declares a look-up, whose request carries the look-up `method path`.
fn with_look_up(method: &str, path: &str) -> OutsideRequest {
    let asked = LookUpFrame { method: method.into(), path: path.into(), ..LookUpFrame::default() };
    let frame = RequestFrame { host: "smtp.example".into(), method: "POST".into(), path: "/send".into(), body: b"hello".to_vec(), look_up: Some(asked), ..RequestFrame::default() };
    OutsideRequest { look_up: Some(true), operation: Some(Name::new("mail.smtp.send")), ..OutsideRequest::new(SMTP, frame.encode()) }
}

/// One unknown send with this look-up, against a port that answers the look-up's own request with 200: the script,
/// the tick's report and the intent after it.
fn unknown_send(method: &str, path: &str) -> (std::sync::Arc<Script>, EffectReport, IntentRow) {
    let answered = LookUp::Answered { answer: FarAnswer { status: 200, body: b"{}".to_vec(), ..Default::default() }.encode() };
    let script = Script::new().on_send(vec![SendOutcome::Unknown]).on_look_up(vec![answered]);
    let mut g = gate(&script);
    journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[with_look_up(method, path)], None, &JournalFacts::default(), 100);
    let report = tick(&mut g, 1_000);
    let after = intent(&g, key("act", 0));
    (script, report, after)
}

/// The door "only the sender reads its look-up": the port is handed the look-up's OWN request (marked as one, with
/// its method and path and no body), and its answer is read by the body of the pin frozen on the intent. With no
/// body of that pin on this machine a 200 is not "taken": nobody can tell, the Owner is asked, nothing is sent again.
/// No pack runs in this bench's Gate; the same door with a body of ANOTHER pin on the machine and the sender's pack
/// in force is proved through the base host (`hosts/node/tests/outside/looked_up_by_the_pack.rs`).
#[test]
fn t12_a_look_up_of_the_packs_own_reaches_the_port_as_its_own_request_and_no_one_but_the_sender_reads_it() {
    let (script, _, after) = unknown_send("GET", "/status");
    assert_eq!((script.sends(), script.look_ups()), (1, 1));
    let asked = WireRequest::read(&script.look_up_requests.lock().expect("the script's lock")[0]).expect("the look-up is handed a wire request");
    assert!(asked.is_look_up, "the port can tell that the request is the look-up's own");
    assert_eq!((asked.method.as_str(), asked.path.as_str(), asked.payload.len()), ("GET", "/status", 0));
    assert!(after.sent_by.is_none() && after.outcome.is_none() && after.ask.is_some(), "no body read it: the Owner is asked ({:?}, {:?})", after.state, after.outcome);
}

/// The door "a look-up changes nothing at the far side": a look-up that the pack's own table of request classes
/// does not sort as a read never reaches the port; the report says why, and the Owner is asked.
#[test]
fn t12_a_look_up_that_the_packs_table_does_not_sort_as_a_read_does_not_leave() {
    let (script, report, after) = unknown_send("POST", "/send");
    assert_eq!((script.sends(), script.look_ups()), (1, 0), "the port is not asked");
    assert!(report.refused.iter().any(|r| r.word == crate::effect::words::READ_NOT_A_READ), "{:?}", report.refused);
    assert!(after.outcome.is_none() && after.ask.is_some(), "nobody can tell: the Owner is asked");
}

/// The door "a request carries no login of its own" holds for the look-up it carries: a look-up whose own headers
/// name the header a login is placed in is refused with its request, before anything is journalled.
#[test]
fn t12_a_look_up_whose_own_headers_name_the_login_header_is_refused_with_its_request() {
    let g = gate(&Script::new());
    let request = |headers: Vec<(String, String)>| {
        let asked = LookUpFrame { method: "GET".into(), path: "/status".into(), headers, ..LookUpFrame::default() };
        RequestFrame { host: "smtp.example".into(), method: "POST".into(), path: "/send".into(), look_up: Some(asked), ..RequestFrame::default() }.encode()
    };
    clean_request(&g, &request(vec![("accept".into(), "text/plain".into())])).expect("a look-up with no login of its own passes");
    let refused = clean_request(&g, &request(vec![("Authorization".into(), "Bearer stand-in-token-0001".into())])).expect_err("the look-up names the login's header");
    assert_eq!(refused.word, crate::effect::words::REQUEST_CARRIES_LOGIN);
}

/// The same door for the two other places a look-up carries text: a value the keystore knows in the look-up's
/// query or in its path is refused with the request. A login reaches a look-up by its handle alone.
#[test]
fn t12_a_look_up_whose_query_or_path_holds_a_kept_value_is_refused_with_its_request() {
    let mut g = gate(&Script::new());
    kept_secret(&mut g);
    let request = |path: &str, query: Vec<(String, String)>| {
        let asked = LookUpFrame { method: "GET".into(), path: path.into(), query, ..LookUpFrame::default() };
        RequestFrame { host: "smtp.example".into(), method: "POST".into(), path: "/send".into(), look_up: Some(asked), ..RequestFrame::default() }.encode()
    };
    clean_request(&g, &request("/status", vec![("id".into(), "made-up-0001".into())])).expect("a look-up that holds no kept value passes");
    for held in [request("/status", vec![("key".into(), FAKE_KEY.into())]), request(&format!("/status/{FAKE_KEY}"), Vec::new())] {
        assert_eq!(clean_request(&g, &held).expect_err("the look-up holds a kept value").word, crate::effect::words::REQUEST_CARRIES_LOGIN);
    }
}
