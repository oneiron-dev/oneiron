//! The far side's answer in the pack contract's form (`core_pack_api::FarAnswer`), for an effect outside: its
//! status says whether the far side took the request.

use super::*;
use core_pack_api::FarAnswer;

fn answered(status: u16) -> SendOutcome {
    SendOutcome::Sent { answer: FarAnswer { status, body: b"the far side's words".to_vec(), ..Default::default() }.encode() }
}

/// The broker strips the login from the BODY of an answer in the contract's form and frames the answer again: the
/// answer kept with the outcome of an effect still reads as that form, with its status, and no row holds the login.
#[test]
fn mail_3_a_framed_answer_that_says_the_login_back_is_stripped_in_its_body_and_still_reads() {
    let said_back = FarAnswer { status: 200, body: [b"you sent Bearer ".as_slice(), FAKE_KEY.as_bytes(), b" and it was taken"].concat(), ..Default::default() }.encode();
    let script = Script::new().on_send(vec![SendOutcome::Sent { answer: said_back }]);
    let mut g = gate(&script);
    // Card T12: the answer stays on the intent after the outcome only with "keep what was sent" on.
    keep_what_was_sent(&mut g);
    let secret = kept_secret(&mut g);
    journal_act(&mut g, &header("act", MAIL_SEND, Origin::Host), &[request_with_secret(secret, "account")], None, &JournalFacts::default(), 100);
    tick(&mut g, 1_000);
    let Some(IntentOutcome::Sent { answer }) = intent(&g, key("act", 0)).outcome else { panic!("sent") };
    let far = FarAnswer::read(&answer).expect("the stripped answer is still the contract's form");
    assert_eq!(far.status, 200);
    assert!(far.body.starts_with(b"you sent Bearer ") && far.body.ends_with(b" and it was taken"), "the rest of the body is whole");
    for (k, r) in g.store.snapshot().raw_rows() {
        assert!(!contains(&r.body, FAKE_KEY.as_bytes()), "no row holds the login: {}", k.table);
    }
}
