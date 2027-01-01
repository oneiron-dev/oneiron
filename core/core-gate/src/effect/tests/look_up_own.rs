use super::*;
use core_pack_api::LookUpFrame;

// Without the sender's body even a 200 leaves the outcome unknown.
#[test]
fn t12_a_look_up_of_the_packs_own_reaches_the_port_as_its_own_request_and_no_one_but_the_sender_reads_it() {
    let mut frame = send_frame(b"hello");
    frame.look_up = Some(LookUpFrame {
        method: "GET".into(),
        path: "/status".into(),
        ..LookUpFrame::default()
    });
    let req = OutsideRequest {
        look_up: Some(true),
        operation: Some(Name::new("mail.smtp.send")),
        ..OutsideRequest::new(SMTP, frame.encode())
    };
    let script = Script::new()
        .on_send(vec![SendOutcome::Unknown])
        .on_look_up(vec![LookUp::Answered { answer: framed(b"{}") }]);
    let mut g = gate(&script);
    queue(&mut g, "act", req, None, 100);
    tick(&mut g, 1_000);
    let after = intent(&g, key("act", 0));
    assert_eq!((script.sends(), script.look_ups()), (1, 1));
    let asked = WireRequest::read(&script.look_up_requests.lock().expect("the script's lock")[0]).expect("the look-up is handed a wire request");
    assert!(asked.is_look_up, "the port can tell that the request is the look-up's own");
    assert_eq!((asked.method.as_str(), asked.path.as_str(), asked.payload.len()), ("GET", "/status", 0));
    assert!(after.sent_by.is_none() && after.outcome.is_none() && after.ask.is_some(), "no body read it: the Owner is asked ({:?}, {:?})", after.state, after.outcome);
}
