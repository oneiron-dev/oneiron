//! The four doors every pack owes (the guide, part 6).

use crate::set_up::*;
use core_gate::types::CallAnswer;

#[test]
fn close_reopen_and_tick_give_the_same_result_once() {
    let mut vault = opened();
    record(&mut vault, "r2", "a heron by the river");
    record(&mut vault, "r3", "the river in flood");
    capture_runs(&mut vault);
    let before = ask(&mut vault, &light("heron river"));
    vault.close();
    vault.reopen();
    vault.tick_after(1_000);
    let again = ask(&mut vault, &light("heron river"));
    let keys = |reply: &pack_recall_ranking::forms::Reply| reply.rows.iter().map(|row| (row.key.clone(), row.version)).collect::<Vec<_>>();
    assert_eq!(keys(&before), keys(&again), "the same rows at the same versions, in the same order");
    assert_eq!(before.rows.len(), 2);
    assert!(before.run.is_some() && again.run.is_some() && before.run != again.run, "each ask its own run: {:?} {:?}", before.run, again.run);
}

#[test]
fn a_second_reader_without_the_power_or_in_another_place_does_not_see_the_rows() {
    let mut vault = opened();
    record(&mut vault, "r4", "a heron by the river");
    // Without the power, in the same place.
    let stranger = vault.let_in("member-b", None);
    let refused = ask_answer(&mut vault, Some(stranger.key), &light("heron"), home());
    assert!(matches!(refused, CallAnswer::Refused { .. }), "no power, no ranked search: {refused:?}");
    // With the power, in another place: nothing of home is served there.
    let member = vault.let_in("member-c", Some(elsewhere()));
    let CallAnswer::Done { output, .. } = ask_answer(&mut vault, Some(member.key), &light("heron"), elsewhere()) else { panic!("her own place is hers to search") };
    let reply: pack_recall_ranking::forms::Reply = proofs_host::decode(&output);
    assert!(reply.rows.is_empty(), "a row of home is not served in another place: {:?}", reply.rows);
    // Asking at home, where she holds nothing, is refused.
    let at_home = ask_answer(&mut vault, Some(member.key), &light("heron"), home());
    assert!(matches!(at_home, CallAnswer::Refused { .. }), "{at_home:?}");
    // The door is open for the Owner.
    assert_eq!(ask(&mut vault, &light("heron")).rows.len(), 1);
}
