//! What `open` answers with, for the caller that keeps the held act.

use super::*;

#[test]
fn open_says_at_once_whether_the_act_waits_is_held_is_let_go_or_goes_ahead() {
    let v = Vault::new();
    let nobody = || Ladder { rungs: Vec::new(), skipped: vec![RungKind::Owners] };
    let opened = |plan: AskPlan, a: Act, by: Asker, l: Ladder| open(&v.view(), &plan, &a, &by, l, &here(10)).unwrap().0.opened();
    let one_way = || act(classes::OUTBOUND_SEND, &[], Undo::OneWayOnceSent);
    assert_eq!(opened(ladder_plan(Mode::AlwaysAsk, Silence::Hold), one_way(), asker("agent"), two_rungs()), Opened::Waits);
    assert_eq!(opened(ladder_plan(Mode::AlwaysAsk, Silence::Hold), one_way(), asker("agent"), nobody()), Opened::Held);
    let late = Asker { cutoff: Some(Moment(10)), ..asker("agent") };
    assert_eq!(opened(ladder_plan(Mode::AlwaysAsk, Silence::Hold), one_way(), late, two_rungs()), Opened::LetGo);
    let undoable = act(classes::REVERSIBLE_WORK, &[], Undo::Undoable);
    assert_eq!(opened(ladder_plan(Mode::AskWhenUnsure, Silence::GoAheadWithUndo), undoable, asker("agent"), nobody()), Opened::GoesAhead);
}
