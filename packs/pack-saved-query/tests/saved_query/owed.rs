//! The four doors every pack owes (the guide, part 6).

use crate::set_up::*;
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::rows::scope::Place;
use pack_saved_query::forms::{QueryRef, VerdictsArgs};
use pack_saved_query::{PACK, verbs, words};
use proofs_host::refused;

#[test]
fn installed_and_used_with_no_step_by_hand_and_the_armed_sweep_fires_as_the_packs_own_act() {
    let mut vault = opened();
    person(&mut vault, "p0", "Berlin");
    let query = put_query(&mut vault, IN_BERLIN).query;
    assert_eq!(sweep(&mut vault, query).entered, 1);
    // The put armed the sweep: a tick past its cadence fires it, as the pack's own act (G12: it evaluates nothing
    // and cannot arm the next firing).
    let report = vault.tick_after(61_000);
    let own = |receipt: &&core_gate::types::Receipt| receipt.verb == verbs::SWEEP && receipt.actor.kind == core_pack_api::decls::grant::HolderKind::Pack;
    let fired: Vec<_> = report.receipts.iter().filter(own).map(|receipt| receipt.end).collect();
    assert_eq!(fired, vec![ReceiptEnd::Applied], "the armed sweep fired once, as the pack's own act, and was applied: {report:?}");
    assert!(report.refused.is_empty(), "the firing was refused nothing: {report:?}");
}

#[test]
fn close_reopen_and_tick_give_the_same_result_once() {
    let mut vault = opened();
    person(&mut vault, "p0", "Berlin");
    let query = put_query(&mut vault, IN_BERLIN).query;
    assert_eq!(sweep(&mut vault, query).entered, 1);
    let before = changes(&mut vault, query);
    vault.close();
    vault.reopen();
    vault.tick_after(61_000);
    let again = sweep(&mut vault, query);
    assert_eq!((again.written, again.entered, again.left), (0, 0, 0), "nothing is reported a second time: {again:?}");
    assert_eq!(changes(&mut vault, query), before);
}

#[test]
fn a_second_reader_without_the_power_or_in_another_place_does_not_see_the_query() {
    let mut vault = opened();
    person(&mut vault, "p0", "Berlin");
    let query = put_query(&mut vault, IN_BERLIN).query;
    evaluate(&mut vault, query);
    // Without the power, in the same place.
    let stranger = vault.let_in("cal", None);
    let answer = vault.call_as(&stranger.key, verbs::VERDICTS, &VerdictsArgs { query, after: None, limit: 0 }, home());
    assert!(matches!(answer, CallAnswer::Refused { .. }), "no power, no read: {answer:?}");
    // With the power, in another place: the query reads as none.
    let elsewhere = Place::whole_world(core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("savedquery.door_test.other"), &[b"other"]));
    let member = vault.let_in("dee", Some(elsewhere));
    let answer = vault.call_as(&member.key, verbs::READ, &QueryRef { query }, elsewhere);
    assert_eq!(refused(answer).word, words::UNREADABLE);
    // The door is open for the owner.
    assert_eq!(verdicts(&mut vault, query).len(), 1);
}

#[test]
fn an_erase_reaches_everything_with_the_body_switched_off() {
    let mut vault = opened();
    let p0 = person(&mut vault, "p0", "Berlin");
    let query = put_query(&mut vault, IN_BERLIN).query;
    assert_eq!(sweep(&mut vault, query).entered, 1);
    let label = b"people in one city";
    assert!(!vault.tables_holding(label).is_empty(), "first, the query's words are stored");
    vault.reopen();
    proofs_host::done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&entity_key(query), home());
    vault.erase(&entity_key(p0), home());
    let words_left = vault.tables_holding(label);
    assert!(words_left.is_empty(), "no word of the query is left: {words_left:?}");
    vault.reopen();
    for id in [query, p0] {
        let pack_rows: Vec<_> = vault.tables_holding(&id.to_stored()).into_iter().filter(|t| t.starts_with("savedquery.") || t.starts_with("memory.lineage")).collect();
        assert!(pack_rows.is_empty(), "no row of the pack and no lineage row names an erased id: {pack_rows:?}");
        vault.reopen();
    }
}
