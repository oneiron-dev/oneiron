//! The failover of ruling R1 ([`Cover`]): a second act of a verb goes under the yes only when no request left through
//! the earlier acts of that verb, whether the request left from the act itself or from a fill below it.

use super::{Cover, Spent};
use crate::types::CallId;
use core_base::register::Name;

const SEND: Name = Name::new("hub.tag");
const ATTEMPT: Name = Name::new("hub.attempt");

/// The yes to the held send `SEND`, with its first attempt and that attempt's fill gone under it.
fn after_one_attempt() -> (Cover, CallId) {
    let (held, attempt, fill) = (
        CallId::of(&[b"the held send"]),
        CallId::of(&[b"the first attempt"]),
        CallId::of(&[b"its fill"]),
    );
    let gone = |verb: Name, call: CallId, outer: Option<CallId>, sent: bool| Spent {
        verb,
        call,
        outer,
        held: None,
        sent,
    };
    let spent = vec![
        gone(SEND, held, None, true),
        gone(ATTEMPT, attempt, Some(held), false),
        gone(Name::new("server.serve"), fill, Some(attempt), false),
    ];
    let cover = Cover {
        pack: Name::new("hub"),
        class: Name::new("checkin.class.outbound_send"),
        reaches: Vec::new(),
        money: None,
        bound: Vec::new(),
        named: Vec::new(),
        spent: std::rc::Rc::new(std::cell::RefCell::new(spent)),
    };
    (cover, fill)
}

/// The first attempt's fill sent its request: a second attempt, to another filler, is another request and asks
/// again; when the fill sent nothing (it was refused), the second attempt is a failover and goes under the yes.
#[test]
fn a_second_attempt_after_one_whose_fill_sent_asks_again_and_after_one_whose_fill_sent_nothing_fails_over()
 {
    let second = CallId::of(&[b"the second attempt"]);
    let (cover, fill) = after_one_attempt();
    assert!(
        !cover.another_request(&ATTEMPT, second, false),
        "nothing left through the first attempt: a failover"
    );
    cover.sent(fill);
    assert!(
        cover.another_request(&ATTEMPT, second, false),
        "a request left through the first attempt's fill: another request"
    );
    assert!(
        cover.another_request(
            &Name::new("server.serve"),
            CallId::of(&[b"a second fill"]),
            true
        ),
        "a second fill of the same entry is another request"
    );
}
