//! The sentences of the gate that pass on the core as it is, each named as its sentence, and the four every
//! pack owes. A sentence that cannot pass is not here: NOTES.md names its need.

use super::{annotate, elsewhere, home, observe, owner_done, person, rows_in_form, turn, vad, with_affect};
use core_pack_api::rows::memory::{ClaimBody, EntityId, TABLE_CLAIM, claim_of_key};
use core_pack_api::rows::store::RowKey;
use pack_affect::forms::{CopingOutput, CopingRecordArgs, CopingUpdateArgs, CopingWithdrawArgs, LookupArgs, LookupOutput, ProcessedArgs, ProcessedOutput, ProcessedRow, Standing, VadRow, Way};
use pack_affect::{kinds, sums, verbs};
use proofs_host::{Vault, refused};

/// A person, two turns with readings (one by hand, one the tagger's), and one coping outcome between them.
fn one_outcome(vault: &mut Vault) -> (core_pack_api::base::fingerprint::Id, RowKey, CopingOutput) {
    let who = person(vault, "a person of the test", home());
    let before = turn(vault, 1, "the turn before", home());
    let after = turn(vault, 2, "the turn after", home());
    annotate(vault, &before, vad(-0.5, 0.8, 0.25), home());
    observe(vault, &after, vad(0.25, 0.25, 0.5), home());
    let out: CopingOutput = owner_done(vault, verbs::COPING_RECORD, &CopingRecordArgs { person: who, way: Way::CogChg, before, after: after.clone(), confidence: 700 }, home());
    (who, after, out)
}

fn coping_claims(vault: &mut Vault) -> Vec<(RowKey, ClaimBody)> {
    vault
        .stored_rows()
        .into_iter()
        .filter(|(key, row)| key.table == TABLE_CLAIM && row.kind == kinds::COPING)
        .map(|(key, row)| (key, row.read::<ClaimBody>().expect("a claim reads as its form")))
        .collect()
}

/// Sentence 6, its first part (PASSED against test packs in the place of tagging and talk): `affect.coping.record`
/// with two turns writes one claim about the person, its change the reading after minus the reading before.
#[test]
fn coping_record_with_two_turns_writes_one_claim_about_the_person() {
    let mut vault = with_affect();
    let (who, _, out) = one_outcome(&mut vault);
    assert_eq!(out.seen, 1);
    let claims = coping_claims(&mut vault);
    assert_eq!(claims.len(), 1, "one claim");
    let (key, claim) = &claims[0];
    assert_eq!(*key, out.claim);
    assert_eq!(claim.subject, EntityId(who), "about the person");
    let value = sums::coping_of_text(&claim.value).expect("the value reads back");
    assert_eq!((value.way, value.seen, value.confidence, value.helped), (Way::CogChg, 1, 700, true));
    assert_eq!(value.delta, vad(0.75, -0.55, 0.25), "the tagger's reading after minus the reading by hand before");
}

/// Sentence 6, its middle part (PASSED against test packs in the place of tagging and talk): `affect.coping.update`
/// supersedes the claim with the count raised; `affect.coping.withdraw` then leaves no believed coping claim.
#[test]
fn coping_update_supersedes_the_claim_with_the_count_raised() {
    use core_pack_api::rows::memory::BeliefState;
    let mut vault = with_affect();
    let (who, after, first) = one_outcome(&mut vault);
    let later = turn(&mut vault, 3, "a later turn", home());
    annotate(&mut vault, &later, vad(0.5, 0.25, 0.5), home());
    let second: CopingOutput = owner_done(&mut vault, verbs::COPING_UPDATE, &CopingUpdateArgs { claim: first.claim.clone(), before: after, after: later, confidence: 900 }, home());
    assert_eq!(second.seen, 2, "the count raised");
    assert_ne!(second.claim, first.claim, "a newer claim");
    let claims = coping_claims(&mut vault);
    assert_eq!(claims.len(), 2);
    let old = &claims.iter().find(|(k, _)| *k == first.claim).expect("the old claim stays in history").1;
    let new = &claims.iter().find(|(k, _)| *k == second.claim).expect("the new claim").1;
    assert_eq!((old.belief, new.belief), (BeliefState::Replaced, BeliefState::Believed));
    assert_eq!(new.subject, EntityId(who));
    let value = sums::coping_of_text(&new.value).expect("the value reads back");
    assert_eq!((value.seen, value.confidence), (2, 800), "the running mean of 700 and 900");
    vault.reopen();
    let gone: CopingOutput = owner_done(&mut vault, verbs::COPING_WITHDRAW, &CopingWithdrawArgs { claim: second.claim.clone() }, home());
    assert_eq!(gone.claim, second.claim);
    assert!(coping_claims(&mut vault).iter().all(|(_, c)| c.belief != BeliefState::Believed), "no believed coping claim is left");
}

/// Sentence 6, its last part (PASSED against test packs in the place of tagging and talk): with fewer outcomes
/// than `affect.coping.cold_start` the lookup also offers the six general ways; with as many, it does not.
#[test]
fn with_fewer_outcomes_than_the_cold_start_count_the_lookup_also_offers_the_six_general_ways() {
    let mut vault = with_affect();
    let (who, now, first) = one_outcome(&mut vault);
    let look = |vault: &mut Vault| -> LookupOutput { owner_done(vault, verbs::COPING_LOOKUP, &LookupArgs { person: who, turn: now.clone() }, home()) };
    let ways = look(&mut vault).ways;
    assert_eq!(ways.len(), 7, "one outcome and the six general ways: {ways:?}");
    assert_eq!(ways[0].claim, Some(first.claim), "the person's own outcome first");
    assert!(ways[1..].iter().all(|w| w.general && w.confidence == 200 && w.claim.is_none()), "the general ways at the prior confidence");
    assert_eq!(ways[1..].iter().map(|w| w.way).collect::<Vec<_>>(), Way::ALL.to_vec());
    for n in 0..2u32 {
        let (b, a) = (turn(&mut vault, 10 + 2 * n, "another turn before", home()), turn(&mut vault, 11 + 2 * n, "another turn after", home()));
        annotate(&mut vault, &b, vad(0.0, 0.5, 0.5), home());
        annotate(&mut vault, &a, vad(0.1, 0.4, 0.5), home());
        let _: CopingOutput = owner_done(&mut vault, verbs::COPING_RECORD, &CopingRecordArgs { person: who, way: Way::SitSel, before: b, after: a, confidence: 500 }, home());
    }
    let ways = look(&mut vault).ways;
    assert_eq!(ways.len(), 3, "three outcomes reach the cold-start count: no general way: {ways:?}");
    assert!(ways.iter().all(|w| !w.general));
}

/// Sentence 5, the half of `affect.processed` (the half of `affect.claim_vad` waits on AFFECT-N2): erase the claim
/// and no row of `affect.processed` names it. Old `affect/processed.rs`: a new mark supersedes every earlier one.
#[test]
fn erase_the_claim_and_no_row_of_affect_processed_names_it() {
    let mut vault = with_affect();
    let (_, _, out) = one_outcome(&mut vault);
    let first: ProcessedOutput = owner_done(&mut vault, verbs::PROCESSED_MARK, &ProcessedArgs { claim: out.claim.clone(), resolution: Some("worked through in a talk".into()) }, home());
    let second: ProcessedOutput = owner_done(&mut vault, verbs::PROCESSED_MARK, &ProcessedArgs { claim: out.claim.clone(), resolution: None }, home());
    assert_eq!((first.generation, second.generation), (1, 2));
    let marks: Vec<ProcessedRow> = rows_in_form(&mut vault, &kinds::PROCESSED);
    assert_eq!(marks.len(), 2, "two generations stand before the erase");
    assert_eq!(marks.iter().filter(|m| m.standing == Standing::Live).count(), 1, "one live mark per claim");
    assert!(marks.iter().all(|m| m.claim == out.claim));
    assert!(!vault.tables_holding(b"worked through in a talk").is_empty(), "the resolution's words sit in a row before the erase");
    vault.reopen();
    vault.erase(&out.claim, home());
    let (_, id) = claim_of_key(&out.claim).expect("a claim's key");
    let naming: Vec<String> = vault
        .stored_rows()
        .into_iter()
        .filter(|(key, _)| key.table.as_str().starts_with("affect."))
        .filter(|(key, row)| proofs_host::holds(&key.key, &id.0.to_stored()) || proofs_host::holds(&row.body, &id.0.to_stored()))
        .map(|(key, row)| format!("{} ({})", key.table, row.kind))
        .collect();
    assert!(naming.is_empty(), "rows of affect left that name the erased claim: {naming:?}");
    assert!(vault.tables_holding(b"worked through in a talk").is_empty(), "no row keeps the resolution's words");
}

/// Owed 1: installed and used with no step by hand: the Owner's reading by hand lands, and nobody is asked.
#[test]
fn installed_and_used_with_no_step_by_hand_and_no_ask() {
    let mut vault = with_affect();
    let t = turn(&mut vault, 1, "a turn", home());
    let row = annotate(&mut vault, &t, vad(0.5, 0.5, 0.5), home());
    let readings: Vec<VadRow> = rows_in_form(&mut vault, &kinds::VAD);
    assert_eq!(readings.len(), 1);
    assert_eq!((readings[0].target.clone(), readings[0].vad), (t, vad(0.5, 0.5, 0.5)));
    assert_eq!(row.table, kinds::VAD);
    vault.reopen();
    assert!(vault.open_asks().is_empty(), "the Owner's list of asks is empty");
}

/// Owed 2: close, reopen and tick: the same rows, once.
#[test]
fn close_reopen_and_tick_leave_the_same_rows_once() {
    let mut vault = with_affect();
    let (_, _, out) = one_outcome(&mut vault);
    let _: ProcessedOutput = owner_done(&mut vault, verbs::PROCESSED_MARK, &ProcessedArgs { claim: out.claim.clone(), resolution: None }, home());
    let ours = |vault: &mut Vault| -> Vec<(RowKey, Vec<u8>)> {
        vault.stored_rows().into_iter().filter(|(k, r)| k.table.as_str().starts_with("affect.") || r.kind.as_str().starts_with("affect.")).map(|(k, r)| (k, r.body)).collect()
    };
    let before = ours(&mut vault);
    assert_eq!(before.len(), 3, "a reading by hand, a coping claim and a mark: {before:?}");
    vault.reopen();
    vault.ticks(3);
    assert_eq!(ours(&mut vault), before);
}

/// Owed 3: a second reader who must not see does not: a member in the same place has no power to mark a claim
/// processed (the old door: the engine's writer only, FIX 9449); with the power to look up, the member is shown
/// the reading of a turn at the place of the call, and not the reading of a turn in another place.
#[test]
fn a_second_reader_without_the_power_or_in_another_place_does_not_see() {
    let mut vault = with_affect();
    let (who, now, out) = one_outcome(&mut vault);
    let far = turn(&mut vault, 9, "a turn in another world", elsewhere());
    annotate(&mut vault, &far, vad(0.5, 0.5, 0.5), elsewhere());
    let here = vault.let_in("a member here", Some(home()));
    let word = refused(vault.call_as(&here.key, verbs::PROCESSED_MARK, &ProcessedArgs { claim: out.claim.clone(), resolution: None }, home())).word;
    assert_eq!(word.as_str(), "grant.missing_power", "a member holds no power to mark");
    let seen: LookupOutput = vault.done_by(Some(here.key.clone()), verbs::COPING_LOOKUP, &LookupArgs { person: who, turn: now }, home());
    assert_eq!(seen.ways[0].claim, Some(out.claim), "the member is shown the outcome at the place of the call");
    let word = refused(vault.call_as(&here.key, verbs::COPING_LOOKUP, &LookupArgs { person: who, turn: far }, home())).word;
    assert_eq!(word, pack_affect::words::NO_READING, "the reading in another world is not shown");
}

/// Owed 4: with the pack's body switched off, the core's erase of a turn reaches every reading of it: the reading by
/// hand (it names the turn as its source) and the tagger's.
#[test]
fn with_the_body_switched_off_an_erase_of_the_turn_reaches_every_reading_of_it() {
    let mut vault = with_affect();
    let t = turn(&mut vault, 7, "a turn whose words are herons", home());
    let distinct = vad(0.123_456, 0.654_321, 0.111_111);
    annotate(&mut vault, &t, distinct, home());
    observe(&mut vault, &t, distinct, home());
    // The distinctive bytes: the stored body of the reading by hand, and the tagger's mood (positional f32).
    let by_hand = vault.stored_rows().into_iter().find(|(k, _)| k.table == kinds::VAD).expect("the reading by hand is stored").1.body;
    let mood = 0.123_456_f32.to_le_bytes();
    assert_eq!(vault.tables_holding(&by_hand), vec!["affect.vad (affect.vad)".to_string()]);
    assert_eq!(vault.tables_holding(&mood), vec!["tag.observation (tag.observation)".to_string()]);
    vault.reopen();
    let off = core_pack::verbs::SWITCH_OFF;
    proofs_host::done(vault.owner_answer(off.clone(), &pack_affect::PACK, core_vault::log::log_place()), &off);
    vault.erase(&t, home());
    assert!(vault.tables_holding(&by_hand).is_empty(), "rows that keep the reading by hand");
    assert!(vault.tables_holding(&mood).is_empty(), "rows that keep the tagger's mood");
    assert!(vault.tables_holding(b"herons").is_empty(), "rows that keep the turn's words");
    assert!(rows_in_form::<VadRow>(&mut vault, &kinds::VAD).is_empty());
}

/// Sentence 8, the half through the Gate that holds on the core as it is: every row an act of this pack changes is a
/// row of its own tables or one of Memory's, written by Memory's own moves (a coping claim, its lineage and index);
/// none of a Grant, a Setting, a person or another pack; the one delete it asks is of its own row.
#[test]
fn its_acts_change_only_its_own_rows_and_memorys_rows_through_memorys_moves() {
    use pack_affect::forms::{AnnotateArgs, RemoveArgs, RemoveOutput};
    let mut vault = with_affect();
    let (who, after, first) = one_outcome(&mut vault);
    // The core's own records of every call (the call, the caller's proof): a plain call of the stand-in writes them.
    let plain = vault.owner_answer(super::stand_ins::TURN_PUT, &super::stand_ins::TurnArgs { number: 3, words: "a later turn".into() }, home());
    let (bytes, receipt) = proofs_host::done(plain, &super::stand_ins::TURN_PUT);
    let later: RowKey = proofs_host::decode(&bytes);
    let every_call: Vec<String> = receipt.changed.iter().map(|k| k.table.as_str().to_string()).filter(|t| !t.starts_with("memory.")).collect();
    let mut changed = Vec::new();
    let mut call = |vault: &mut Vault, verb: core_pack_api::base::register::Name, args: Vec<u8>| {
        let answer = vault.owner_frame(verb.clone(), super::frame_bytes(args), home());
        let (output, receipt) = proofs_host::done(answer, &verb);
        changed.push((verb, receipt.changed));
        output
    };
    call(&mut vault, verbs::ANNOTATE, postcard::to_allocvec(&AnnotateArgs { target: later.clone(), vad: vad(0.5, 0.5, 0.5) }).unwrap());
    let update = CopingUpdateArgs { claim: first.claim.clone(), before: after, after: later.clone(), confidence: 600 };
    let out: CopingOutput = proofs_host::decode(&call(&mut vault, verbs::COPING_UPDATE, postcard::to_allocvec(&update).unwrap()));
    call(&mut vault, verbs::PROCESSED_MARK, postcard::to_allocvec(&ProcessedArgs { claim: out.claim.clone(), resolution: None }).unwrap());
    call(&mut vault, verbs::COPING_WITHDRAW, postcard::to_allocvec(&CopingWithdrawArgs { claim: out.claim }).unwrap());
    call(&mut vault, verbs::COPING_LOOKUP, postcard::to_allocvec(&LookupArgs { person: who, turn: later.clone() }).unwrap());
    let removed: RemoveOutput = proofs_host::decode(&call(&mut vault, verbs::ANNOTATE_REMOVE, postcard::to_allocvec(&RemoveArgs { target: later }).unwrap()));
    assert!(removed.removed);
    let tables = |verb: &core_pack_api::base::register::Name| -> Vec<String> {
        changed.iter().filter(|(v, _)| v == verb).flat_map(|(_, keys)| keys.iter().map(|k| k.table.as_str().to_string())).collect()
    };
    assert!(tables(&verbs::ANNOTATE).contains(&kinds::VAD.as_str().to_string()), "{:?}", tables(&verbs::ANNOTATE));
    assert!(tables(&verbs::PROCESSED_MARK).contains(&kinds::PROCESSED.as_str().to_string()), "{:?}", tables(&verbs::PROCESSED_MARK));
    assert!(tables(&verbs::COPING_LOOKUP).iter().all(|t| every_call.contains(t)), "a read changes nothing of its own");
    // The coping claims are changed by the nested acts of Memory's own verbs (their own receipts), not by this pack's batch.
    assert!(tables(&verbs::COPING_UPDATE).iter().chain(tables(&verbs::COPING_WITHDRAW).iter()).all(|t| t != TABLE_CLAIM.as_str()), "{changed:?}");
    for (verb, keys) in &changed {
        for key in keys {
            let table = key.table.as_str();
            // Its own tables, Memory's, and the Gate's own records of an act (the call, its measurement, the proof).
            let allowed = table.starts_with("affect.") || table.starts_with("memory.") || table.starts_with("gate.") || every_call.iter().any(|t| t == table);
            assert!(allowed, "{verb} changed a row of {table} (every call: {every_call:?})");
        }
    }
    let (_, removal) = changed.last().expect("the removal");
    assert!(removal.iter().all(|k| k.table == kinds::VAD || k.table.as_str().starts_with("gate.") || every_call.iter().any(|t| t == k.table.as_str())), "the one delete is of its own reading: {removal:?}");
}

/// The page's scale and the target's kind, through the Gate (old `entity_vad.rs`: validate, then a TURN or MESSAGE).
#[test]
fn a_reading_off_the_scale_or_on_a_row_that_is_no_turn_is_refused() {
    use pack_affect::forms::AnnotateArgs;
    let mut vault = with_affect();
    let (who, t, _) = one_outcome(&mut vault);
    let off = vault.owner_answer(verbs::ANNOTATE, &AnnotateArgs { target: t, vad: vad(1.5, 0.5, 0.5) }, home());
    assert_eq!(refused(off).word, pack_affect::words::READING_OUT_OF_RANGE);
    let person_row = RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, who);
    let not_a_turn = vault.owner_answer(verbs::ANNOTATE, &AnnotateArgs { target: person_row, vad: vad(0.5, 0.5, 0.5) }, home());
    assert_eq!(refused(not_a_turn).word, pack_affect::words::NOT_A_TURN);
}
