//! Needs BOOK-N3 and MR-12 through the real Gate: a resumed act is handed the outcome of an inner verb call it
//! started before its hold (`CoreCalls::inner_outcome`), before it does anything else.

use super::*;

fn tag_stands(vault: &mut Vault, tag: &str) -> bool {
    stands(vault, &RowKey::new(TAG, tag.as_bytes().to_vec()))
}

/// A member's `grove.send_then_tell` asks first what became of its inner send: on its first run nothing (it calls the
/// send, which asks the Owner, and the act waits on it); on the run after his yes, the send that ran. The act then tells
/// `told-before` and calls nothing again: the send ran once and `told-now` never stands.
#[test]
fn a_resumed_act_is_handed_the_outcome_of_the_inner_call_it_started_before_the_hold() {
    let mut vault = vault();
    let bob = vault.let_in("Bob", Some(home()));
    let answer = vault.call_as(&bob.key, SEND_THEN_TELL, &(), home());
    assert!(matches!(answer, core_gate::types::CallAnswer::Held { .. }), "the act waits on its inner send: {answer:?}");
    assert!(!tag_stands(&mut vault, "sent"), "nothing is sent before the yes");
    vault.confirm_the_one_open_ask();
    assert!(tag_stands(&mut vault, "sent"), "the inner send ran at the yes");
    assert!(tag_stands(&mut vault, "told-before"), "the run again was handed the send it started before the hold");
    assert!(!tag_stands(&mut vault, "told-now"));
}
