//! The four doors every pack owes (the guide, part 6).

use crate::set_up::*;
use core_gate::types::CallAnswer;
use pack_recall_ranking::PACK;
use pack_recall_ranking::forms::Mark;

#[test]
fn installed_and_used_with_no_step_by_hand() {
    let mut vault = opened();
    let key = record(&mut vault, "r1", "the heron is back");
    let reply = ask(&mut vault, &light("heron"));
    assert_eq!((reply.mark, reply.rows.len()), (Mark::Degraded, 1), "degraded only by the read the core lacks: {:?}", reply.why);
    assert_eq!(reply.rows[0].key, key);
}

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

#[test]
fn an_erase_reaches_everything_with_the_body_switched_off() {
    let mut vault = opened();
    let key = record(&mut vault, "r5", "a kingfisher-blue heron by the weir");
    let words = b"kingfisher-blue";
    assert_eq!(ask(&mut vault, &light("kingfisher heron")).rows.len(), 1, "first, the row is served");
    assert!(!vault.tables_holding(words).is_empty(), "first, its words are stored");
    vault.reopen();
    proofs_host::done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&key, home());
    let left = vault.tables_holding(words);
    assert!(left.is_empty(), "no word of the erased row is left in any table, the pack's and the Gate's included: {left:?}");
    vault.reopen();
    proofs_host::done(vault.owner_answer(core_pack::verbs::SWITCH_ON, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_ON);
    assert!(ask(&mut vault, &light("kingfisher heron")).rows.is_empty(), "the erased row is not served again");
    let pack_rows: Vec<String> = vault.tables_holding(&key.key).into_iter().filter(|t| t.starts_with("recall.")).collect();
    assert!(pack_rows.is_empty(), "the pack keeps no row that names it: {pack_rows:?}");
}
