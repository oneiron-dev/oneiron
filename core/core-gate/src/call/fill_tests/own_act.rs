//! "This act is my pack's own", the contract's one function (`ActContext::is_own_act_of`), through the Gate: the
//! pack `board` says it of a firing of its job and of a person's call of the same verb, and asks it of a filler's
//! entry and of its own entry for the port, inside each.

use super::*;

/// The firing of the pack's job is the pack's own act; a person's call of the same verb is a call by hand. A fill
/// is the act of whoever started the call it answers (need G1: the first holder of the chain stays the actor):
/// inside the calling pack's own job the entry of ANOTHER pack is not that filler's own act, and the calling
/// pack's own entry for its port is its own; inside a person's call neither is.
#[test]
fn the_firing_of_a_job_is_the_packs_own_act_and_a_persons_call_and_another_packs_fill_are_not() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = installed(&dir, &["alpha"]);
    let input = ActInput { args: postcard::to_allocvec(&()).expect("a test value encodes"), ..ActInput::default() }.encode();
    let req = crate::types::CallReq { call: CallId::of(&[b"the job asks whose"]), verb: WHOSE, input, presented: core_people::Presented::OneMachine, for_whom: None, place: home() };
    let origin = crate::types::Origin::Job { pack: BOARD, job: WHOSE, work: Id::of(Purpose::new("test.gate.fill"), &[b"the job asks whose"]) };
    let fired = said(crate::call::run(&mut gate, req, origin, at(2_000)));
    assert_eq!(fired, "board.whose: my pack's own act; alpha.describe: a call by hand; board.describe_own: my pack's own act");

    let by_hand = said(ask(&mut gate, "the Owner asks whose", &WHOSE, "", "", 2_100));
    assert_eq!(by_hand, "board.whose: a call by hand; alpha.describe: a call by hand; board.describe_own: a call by hand");
}
