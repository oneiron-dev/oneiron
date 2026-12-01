//! The far side's answer in the pack contract's form (`core_pack_api::FarAnswer`), for an effect outside: its
//! status says whether the far side took the request.

use super::*;
use core_pack_api::FarAnswer;

fn answered(status: u16) -> SendOutcome {
    SendOutcome::Sent { answer: FarAnswer { status, body: b"the far side's words".to_vec() }.encode() }
}

/// The promise: an effect is recorded as sent only when the far side took it. A status of the 2xx class is sent,
/// with the answer kept in the contract's form; a 4xx is failed, and the hold goes back; with any other nobody can
/// tell, so the send is looked up and not sent again (GA-5: "it doesn't really make sense to just retry").
#[test]
fn t12_the_far_sides_status_says_whether_an_effect_was_taken() {
    let outcome_at = |status: u16| {
        let script = Script::new().on_send(vec![answered(status)]).on_look_up(vec![LookUp::CannotTell]);
        let mut g = gate(&script);
        let hold = hold_for(&mut g, "act");
        journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[request(b"hello")], Some(hold), &JournalFacts::default(), 100);
        tick(&mut g, 1_000);
        (intent(&g, key("act", 0)), hold_state(&g, &hold), script.sends(), script.look_ups())
    };
    let (taken, hold, sends, look_ups) = outcome_at(200);
    let Some(IntentOutcome::Sent { answer }) = taken.outcome else { panic!("a 2xx is sent: {:?}", taken.outcome) };
    assert_eq!(FarAnswer::read(&answer).map(|far| far.status), Some(200), "the answer is kept in the contract's form");
    assert_eq!((hold, sends, look_ups), (HoldState::Spent, 1, 0));

    let (refused, hold, sends, look_ups) = outcome_at(403);
    assert!(matches!(&refused.outcome, Some(IntentOutcome::Failed { word, before_send: false, why }) if *word == words::SEND_FAILED && why.contains("403")), "{:?}", refused.outcome);
    assert_eq!((hold, sends, look_ups), (HoldState::GivenBack, 1, 0));

    let (unsure, hold, sends, look_ups) = outcome_at(503);
    assert_eq!((unsure.outcome, unsure.state), (None, IntentState::Unknown), "nobody can tell: no outcome yet");
    assert_eq!((hold, sends, look_ups), (HoldState::Held, 1, 1), "looked up once, not sent again, the hold stays");
}
