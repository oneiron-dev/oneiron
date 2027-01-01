use super::*;
use core_pack_api::FarAnswer;

fn answered(status: u16) -> SendOutcome {
    SendOutcome::Sent { answer: FarAnswer { status, body: b"the far side's words".to_vec(), ..Default::default() }.encode() }
}

#[test]
fn mail_3_a_framed_answer_that_says_the_login_back_is_stripped_in_its_body_and_still_reads() {
    let body = [b"you sent Bearer ".as_slice(), FAKE_KEY.as_bytes(), b" and it was taken"].concat();
    let far = kept_far_answer(&body, |secret| request_with_secret(secret, "account"));
    assert!(far.body.starts_with(b"you sent Bearer ") && far.body.ends_with(b" and it was taken"), "the rest of the body is whole");
}

#[test]
fn a_status_outside_2xx_and_4xx_is_unknown_not_sent() {
    let outcome_at = |status: u16| {
        let script = Script::new().on_send(vec![answered(status)]).on_look_up(vec![LookUp::CannotTell]);
        let mut g = gate(&script);
        let hold = hold_for(&mut g, "act");
        queue(&mut g, "act", request(b"hello"), Some(hold), 100);
        tick(&mut g, 1_000);
        (intent(&g, key("act", 0)), hold_state(&g, &hold), script.sends(), script.look_ups())
    };
    let (taken, hold, sends, look_ups) = outcome_at(200);
    let Some(IntentOutcome::Sent { answer }) = taken.outcome else { panic!("a 2xx is sent: {:?}", taken.outcome) };
    assert_eq!(FarAnswer::read(&answer).map(|far| far.status), Some(200), "the answer is kept in the contract's form");
    assert_eq!((hold, sends, look_ups), (HoldState::Spent, 1, 0));
    let (unsure, hold, sends, look_ups) = outcome_at(503);
    assert_eq!((unsure.outcome, unsure.state), (None, IntentState::Unknown), "nobody can tell: no outcome yet");
    assert_eq!((hold, sends, look_ups), (HoldState::Held, 1, 1), "looked up once, not sent again, the hold stays");
}
