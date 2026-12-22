//! The sentences of the gate that pass on the core as it is, each named as its sentence, and the four every
//! pack owes. A sentence that cannot pass is not here: NOTES.md names its need.

use super::{annotate, elsewhere, home, observe, owner_done, person, rows_in_form, sealed_turn, turn, vad, with_affect};
use core_pack_api::rows::memory::{ClaimBody, EntityId, TABLE_CLAIM, claim_of_key};
use core_pack_api::rows::store::RowKey;
use pack_affect::forms::{ClaimVadRow, CopingOutput, CopingRecordArgs, CopingUpdateArgs, CopingWithdrawArgs, LookupArgs, LookupOutput, ProcessedArgs, ProcessedOutput, ProcessedRow, Standing, VadRow, Way};
use pack_affect::{kinds, sums, verbs};
use proofs_host::{Vault, done, refused};

/// A person, two turns with readings (one by hand, one the tagger's), and one coping outcome between them.
fn one_outcome(vault: &mut Vault) -> (core_pack_api::base::fingerprint::Id, RowKey, CopingOutput) {
    let (who, _, after, out) = one_outcome_and_its_baseline(vault);
    (who, after, out)
}

/// The same, with the baseline turn (the turn before) as its second part.
fn one_outcome_and_its_baseline(vault: &mut Vault) -> (core_pack_api::base::fingerprint::Id, RowKey, RowKey, CopingOutput) {
    let who = person(vault, "a person of the test", home());
    let before = turn(vault, 1, "the turn before", home());
    let after = turn(vault, 2, "the turn after", home());
    annotate(vault, &before, vad(-0.5, 0.8, 0.25), home());
    observe(vault, &after, vad(0.25, 0.25, 0.5), home());
    let out: CopingOutput = owner_done(vault, verbs::COPING_RECORD, &CopingRecordArgs { person: who, way: Way::CogChg, before: before.clone(), after: after.clone(), confidence: 700 }, home());
    (who, before, after, out)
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
    let (who, before, _, first) = one_outcome_and_its_baseline(&mut vault);
    let later = turn(&mut vault, 3, "a later turn", home());
    annotate(&mut vault, &later, vad(0.5, 0.25, 0.5), home());
    let second: CopingOutput = owner_done(&mut vault, verbs::COPING_UPDATE, &CopingUpdateArgs { claim: first.claim.clone(), before, after: later, confidence: 900 }, home());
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
    // The distinctive bytes: the stored body of the reading by hand, and the tagger's mood (positional f32, as hex in
    // the text of the observation's record).
    let by_hand = vault.stored_rows().into_iter().find(|(k, _)| k.table == kinds::VAD).expect("the reading by hand is stored").1.body;
    let mood: String = 0.123_456_f32.to_le_bytes().iter().map(|b| format!("{b:02x}")).collect();
    let mood = mood.as_bytes();
    assert_eq!(vault.tables_holding(&by_hand), vec!["affect.vad (affect.vad)".to_string()]);
    assert!(vault.tables_holding(mood).contains(&"memory.record (tag.observation)".to_string()), "{:?}", vault.tables_holding(mood));
    vault.reopen();
    let off = core_pack::verbs::SWITCH_OFF;
    proofs_host::done(vault.owner_answer(off.clone(), &pack_affect::PACK, core_vault::log::log_place()), &off);
    vault.erase(&t, home());
    assert!(vault.tables_holding(&by_hand).is_empty(), "rows that keep the reading by hand");
    assert!(vault.tables_holding(mood).is_empty(), "rows that keep the tagger's mood");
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
    let (who, after, _, first) = one_outcome_and_its_baseline(&mut vault);
    // The core's own records of every call (the call, the caller's proof): a plain call of the stand-in writes them.
    let plain = vault.owner_answer(super::stand_ins::TURN_PUT, &super::stand_ins::TurnArgs { number: 3, words: "a later turn".into(), sealed: false }, home());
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
    // An update changes the coping claims by the nested act of Memory's own verb (its own receipt), not by this pack's
    // batch; a withdraw closes the claim by Memory's move in this pack's batch.
    assert!(tables(&verbs::COPING_UPDATE).iter().all(|t| t != TABLE_CLAIM.as_str()), "{changed:?}");
    assert!(tables(&verbs::COPING_WITHDRAW).contains(&TABLE_CLAIM.as_str().to_string()), "{changed:?}");
    for (verb, keys) in &changed {
        for key in keys {
            let table = key.table.as_str();
            // Its own tables, Memory's, the Gate's own records of an act (the call, its measurement, the proof), and the
            // delete mark the commit door joins to a body's delete so that it travels (never the body's own write).
            let allowed = table.starts_with("affect.") || table.starts_with("memory.") || table.starts_with("gate.") || table == "replica.delete_mark" || every_call.iter().any(|t| t == table);
            assert!(allowed, "{verb} changed a row of {table} (every call: {every_call:?})");
        }
    }
    let (_, removal) = changed.last().expect("the removal");
    // The reading's lineage goes with it, on this machine as on every machine the delete's mark reaches.
    let with_the_reading = |k: &RowKey| k.table.as_str() == "replica.delete_mark" || k.table.as_str() == "memory.lineage";
    assert!(removal.iter().all(|k| k.table == kinds::VAD || with_the_reading(k) || k.table.as_str().starts_with("gate.") || every_call.iter().any(|t| t == k.table.as_str())), "the one delete is of its own reading, with its lineage and the mark that makes it travel: {removal:?}");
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

/// Old `affect/coping.rs`, "ordered, non-future turns", through the Gate: the same turn twice is refused, and so is a
/// baseline whose reading is newer than the later turn's; nothing is written for either.
#[test]
fn a_coping_outcome_of_one_turn_or_of_a_baseline_read_after_the_later_turn_is_refused() {
    let mut vault = with_affect();
    let who = person(&mut vault, "a person of the test", home());
    let (first, second) = (turn(&mut vault, 1, "a turn", home()), turn(&mut vault, 2, "the next turn", home()));
    annotate(&mut vault, &second, vad(0.25, 0.25, 0.5), home());
    vault.tick_after(1_000);
    annotate(&mut vault, &first, vad(-0.5, 0.75, 0.25), home());
    let record = |vault: &mut Vault, before: &RowKey, after: &RowKey| vault.owner_answer(verbs::COPING_RECORD, &CopingRecordArgs { person: who, way: Way::AttDep, before: before.clone(), after: after.clone(), confidence: 500 }, home());
    assert_eq!(refused(record(&mut vault, &first, &first)).word, pack_affect::words::TURNS_NOT_ORDERED, "the same turn twice");
    assert_eq!(refused(record(&mut vault, &first, &second)).word, pack_affect::words::TURNS_NOT_ORDERED, "the baseline was read after the later turn");
    assert!(coping_claims(&mut vault).is_empty(), "a refused outcome writes no claim");
    vault.reopen();
    done(record(&mut vault, &second, &first), &verbs::COPING_RECORD);
}

/// Old `memory/coping_doors.rs`: the person is read. A person the caller is not shown (a member of one world, an
/// entity of another) is refused at the record and at the lookup, with the pack's own word.
#[test]
fn a_person_the_caller_is_not_shown_is_refused_at_the_record_and_at_the_lookup() {
    let mut vault = with_affect();
    let (_, before, after, _) = one_outcome_and_its_baseline(&mut vault);
    let stranger = person(&mut vault, "a person of another world", elsewhere());
    let here = vault.let_in("a member here", Some(home()));
    let record = vault.call_as(&here.key, verbs::COPING_RECORD, &CopingRecordArgs { person: stranger, way: Way::SitSel, before, after: after.clone(), confidence: 500 }, home());
    assert_eq!(refused(record).word, pack_affect::words::NO_SUCH_ROW);
    let lookup = vault.call_as(&here.key, verbs::COPING_LOOKUP, &LookupArgs { person: stranger, turn: after }, home());
    assert_eq!(refused(lookup).word, pack_affect::words::NO_SUCH_ROW);
    assert_eq!(coping_claims(&mut vault).len(), 1, "only the first outcome's claim");
}

/// Old `affect/coping.rs` (the baseline must match the claim's own): an update from another baseline turn is refused,
/// and the claim stands as it was.
#[test]
fn an_update_whose_baseline_turn_is_not_the_claims_own_is_refused() {
    let mut vault = with_affect();
    let (_, _, after, first) = one_outcome_and_its_baseline(&mut vault);
    let later = turn(&mut vault, 3, "a later turn", home());
    annotate(&mut vault, &later, vad(0.5, 0.25, 0.5), home());
    let update = vault.owner_answer(verbs::COPING_UPDATE, &CopingUpdateArgs { claim: first.claim.clone(), before: after, after: later, confidence: 900 }, home());
    assert_eq!(refused(update).word, pack_affect::words::NOT_THE_BASELINE);
    let claims = coping_claims(&mut vault);
    assert_eq!(claims.len(), 1);
    assert_eq!(sums::coping_of_text(&claims[0].1.value).expect("the value reads back").seen, 1, "the count is not raised");
}

/// Old `coping_lookup.rs`: the lookup reads the baseline turn's reading as it stands; a claim whose baseline carries
/// no reading any more is skipped and not counted toward the cold start.
#[test]
fn the_lookup_skips_a_claim_whose_baseline_reading_was_taken_away() {
    use pack_affect::forms::{RemoveArgs, RemoveOutput};
    let mut vault = with_affect();
    let (who, before, now, first) = one_outcome_and_its_baseline(&mut vault);
    let look = |vault: &mut Vault| -> LookupOutput { owner_done(vault, verbs::COPING_LOOKUP, &LookupArgs { person: who, turn: now.clone() }, home()) };
    assert_eq!(look(&mut vault).ways[0].claim, Some(first.claim), "offered while its baseline carries a reading");
    let removed: RemoveOutput = owner_done(&mut vault, verbs::ANNOTATE_REMOVE, &RemoveArgs { target: before }, home());
    assert!(removed.removed);
    let ways = look(&mut vault).ways;
    assert!(ways.len() == 6 && ways.iter().all(|w| w.general), "only the general ways: {ways:?}");
}

/// The member preset, proved for a member: he withdraws a coping claim of his place (Memory's move from the pack's
/// seat, under the verb's own power).
#[test]
fn a_member_updates_and_withdraws_a_coping_claim_of_his_place() {
    use core_pack_api::rows::memory::BeliefState;
    let mut vault = with_affect();
    let (_, before, _, first) = one_outcome_and_its_baseline(&mut vault);
    let later = turn(&mut vault, 3, "a later turn", home());
    annotate(&mut vault, &later, vad(0.5, 0.25, 0.5), home());
    let here = vault.let_in("a member here", Some(home()));
    let second: CopingOutput = vault.done_by(Some(here.key), verbs::COPING_UPDATE, &CopingUpdateArgs { claim: first.claim, before, after: later, confidence: 900 }, home());
    assert_eq!(second.seen, 2);
    let gone: CopingOutput = vault.done_by(Some(here.key), verbs::COPING_WITHDRAW, &CopingWithdrawArgs { claim: second.claim.clone() }, home());
    assert_eq!(gone.claim, second.claim);
    assert!(coping_claims(&mut vault).iter().all(|(_, c)| c.belief != BeliefState::Believed), "no believed coping claim is left");
}

/// Owed 3, the reader's half: a member in the SAME place who may not read a turn (it is sealed) gets nothing of it:
/// no reading of the turn, and no claim written from it, which the Owner at the same place is offered.
#[test]
fn a_member_in_the_same_place_who_may_not_read_a_turn_gets_no_reading_and_no_claim_from_it() {
    use pack_affect::forms::{ReadArgs, ReadOutput};
    let mut vault = with_affect();
    let who = person(&mut vault, "a person of the test", home());
    let closed = sealed_turn(&mut vault, 1, "a turn only the Owner reads", home());
    let open = turn(&mut vault, 2, "a turn the place reads", home());
    annotate(&mut vault, &closed, vad(-0.5, 0.75, 0.25), home());
    annotate(&mut vault, &open, vad(0.25, 0.25, 0.5), home());
    let out: CopingOutput = owner_done(&mut vault, verbs::COPING_RECORD, &CopingRecordArgs { person: who, way: Way::CogChg, before: closed.clone(), after: open.clone(), confidence: 700 }, home());
    let owners: LookupOutput = owner_done(&mut vault, verbs::COPING_LOOKUP, &LookupArgs { person: who, turn: open.clone() }, home());
    assert_eq!(owners.ways[0].claim, Some(out.claim.clone()), "the Owner is offered the outcome");
    let here = vault.let_in("a member here", Some(home()));
    let members: LookupOutput = vault.done_by(Some(here.key), verbs::COPING_LOOKUP, &LookupArgs { person: who, turn: open.clone() }, home());
    assert!(members.ways.len() == 6 && members.ways.iter().all(|w| w.general), "the member is offered no claim written from the sealed turn: {:?}", members.ways);
    let word = refused(vault.call_as(&here.key, verbs::COPING_LOOKUP, &LookupArgs { person: who, turn: closed.clone() }, home())).word;
    assert_eq!(word, pack_affect::words::NO_READING, "the sealed turn's reading is not shown");
    let word = refused(vault.call_as(&here.key, verbs::COPING_WITHDRAW, &CopingWithdrawArgs { claim: out.claim.clone() }, home())).word;
    assert_eq!(word, pack_affect::words::NO_SUCH_ROW, "the claim is not shown");
    let read: ReadOutput = vault.done_by(Some(here.key), verbs::READ, &ReadArgs { claims: vec![out.claim] }, home());
    assert!(read.ratings.is_empty());
}

/// `affect.read` and `affect.rate.pay` through the host. A claim with no rating and a claim that is not shown both
/// answer nothing. A call by hand of the rating for a claim it is not shown is refused and clears nothing; for a
/// believed claim it ends on the open need; for a withdrawn one the receipt ends in `affect.cleared`.
#[test]
fn a_read_answers_nothing_for_an_unrated_or_unshown_claim_and_a_rating_by_hand_clears_only_what_it_is_shown() {
    use pack_affect::forms::{RateOutcome, RateOutput, ReadArgs, ReadOutput};
    let mut vault = with_affect();
    let (_, _, _, here) = one_outcome_and_its_baseline(&mut vault);
    let far_person = person(&mut vault, "a person of another world", elsewhere());
    let (b, a) = (turn(&mut vault, 8, "a turn in another world", elsewhere()), turn(&mut vault, 9, "the next one there", elsewhere()));
    annotate(&mut vault, &b, vad(0.0, 0.5, 0.5), elsewhere());
    annotate(&mut vault, &a, vad(0.25, 0.5, 0.5), elsewhere());
    let far: CopingOutput = owner_done(&mut vault, verbs::COPING_RECORD, &CopingRecordArgs { person: far_person, way: Way::SitMod, before: b, after: a, confidence: 500 }, elsewhere());
    let read: ReadOutput = owner_done(&mut vault, verbs::READ, &ReadArgs { claims: vec![here.claim.clone(), far.claim.clone()] }, home());
    assert!(read.ratings.is_empty(), "no rating and not shown answer alike: {:?}", read.ratings);
    // A member of this world, given the rating's power by the Owner with the core's own verb, is not shown the claim
    // of the other world.
    let member = vault.let_in("a member here", Some(home()));
    vault.give(core_pack_api::decls::grant::Holder::person(member.person), None, &[verbs::RATE_PAY], core_grant::Reach::At(home()));
    vault.always_ask_for_reversible_work_of(member.person);
    let read: ReadOutput = vault.done_by(Some(member.key), verbs::READ, &ReadArgs { claims: vec![here.claim.clone(), far.claim.clone()] }, home());
    assert!(read.ratings.is_empty());
    // By the Owner's row his call is held for the Owner's yes; the ticks then run it, and it ends refused.
    let _held = vault.call_as(&member.key, verbs::RATE_PAY, &far.claim, home());
    let refusals = vault.confirm_every_open_ask().1;
    assert!(refusals.iter().any(|r| r.word == pack_affect::words::NO_SUCH_ROW), "not shown is not gone: {refusals:?}");
    let rated: RateOutput = owner_done(&mut vault, verbs::RATE_PAY, &here.claim, home());
    assert_eq!(rated, RateOutput { outcome: RateOutcome::Rated, generation: 1 }, "the claim he is shown is rated");
    let _: CopingOutput = owner_done(&mut vault, verbs::COPING_WITHDRAW, &CopingWithdrawArgs { claim: here.claim.clone() }, home());
    let (output, receipt) = done(vault.owner_answer(verbs::RATE_PAY, &here.claim, home()), &verbs::RATE_PAY);
    assert_eq!(proofs_host::decode::<RateOutput>(&output), RateOutput { outcome: RateOutcome::Cleared, generation: 1 });
    assert!(rows_in_form::<ClaimVadRow>(&mut vault, &kinds::CLAIM_VAD).is_empty(), "the withdrawn claim's rating is cleared");
    assert_eq!(receipt.word, Some(pack_affect::receipts::CLEARED), "the receipt ends in the pack's word");
}

/// Whose reading a turn's is: the caller's own reading by hand first, else the newest by hand the act is shown.
#[test]
fn a_callers_own_reading_by_hand_comes_before_another_writers() {
    use pack_affect::forms::AnnotateArgs;
    let mut vault = with_affect();
    let who = person(&mut vault, "a person of the test", home());
    let (before, after) = (turn(&mut vault, 1, "the turn before", home()), turn(&mut vault, 2, "the turn after", home()));
    annotate(&mut vault, &before, vad(0.0, 0.5, 0.5), home());
    annotate(&mut vault, &after, vad(0.5, 0.5, 0.5), home());
    let here = vault.let_in("a member here", Some(home()));
    let _: pack_affect::forms::AnnotateOutput = vault.done_by(Some(here.key), verbs::ANNOTATE, &AnnotateArgs { target: after.clone(), vad: vad(-0.5, 0.5, 0.5) }, home());
    let record = CopingRecordArgs { person: who, way: Way::AttDep, before, after, confidence: 500 };
    let owners: CopingOutput = owner_done(&mut vault, verbs::COPING_RECORD, &record, home());
    let members: CopingOutput = vault.done_by(Some(here.key), verbs::COPING_RECORD, &record, home());
    let claims = coping_claims(&mut vault);
    let valence = |key: &RowKey| sums::coping_of_text(&claims.iter().find(|(k, _)| k == key).expect("the claim").1.value).expect("the value").delta.valence;
    assert_eq!((valence(&owners.claim), valence(&members.claim)), (0.5, -0.5), "each caller's outcome is from their own reading of the later turn");
}

/// An erase leaves nothing: a coping claim keeps its baseline turn's key in its text, and names the turn as a source,
/// so the erase of the turn takes the claim with it: no stored row holds the key's text afterwards.
#[test]
fn an_erase_of_the_baseline_turn_takes_the_coping_claim_that_names_it() {
    let mut vault = with_affect();
    let (_, before, _, out) = one_outcome_and_its_baseline(&mut vault);
    let claims = coping_claims(&mut vault);
    let text = claims[0].1.value.clone();
    let named = text.rsplit('=').next().expect("the baseline is the last field").to_string();
    assert_eq!(sums::coping_of_text(&text).expect("the value reads back").baseline, before);
    assert!(!vault.tables_holding(named.as_bytes()).is_empty(), "the claim's text names the turn before the erase");
    vault.reopen();
    vault.erase(&before, home());
    assert!(coping_claims(&mut vault).iter().all(|(key, _)| *key != out.claim), "the claim written from the erased turn is gone");
    assert!(vault.tables_holding(named.as_bytes()).is_empty(), "rows that keep the erased turn's key as text");
}

/// A writer holds ONE reading per target: a second `affect.annotate` replaces the first, and `affect.annotate.remove`
/// then leaves none (it brings no earlier reading back), which is why the write states no undo.
#[test]
fn a_second_reading_by_hand_replaces_the_first_and_its_removal_leaves_none() {
    use pack_affect::forms::{RemoveArgs, RemoveOutput};
    let mut vault = with_affect();
    let t = turn(&mut vault, 1, "a turn", home());
    let first = annotate(&mut vault, &t, vad(0.5, 0.5, 0.5), home());
    let second = annotate(&mut vault, &t, vad(-0.25, 0.75, 0.5), home());
    assert_eq!(first, second, "one row per target and writer");
    let readings: Vec<VadRow> = rows_in_form(&mut vault, &kinds::VAD);
    assert_eq!(readings.iter().map(|r| r.vad).collect::<Vec<_>>(), vec![vad(-0.25, 0.75, 0.5)], "the second reading stands alone");
    vault.reopen();
    let removed: RemoveOutput = owner_done(&mut vault, verbs::ANNOTATE_REMOVE, &RemoveArgs { target: t }, home());
    assert!(removed.removed);
    assert!(rows_in_form::<VadRow>(&mut vault, &kinds::VAD).is_empty(), "no earlier reading comes back");
    let d = pack_affect::declaration();
    let annotate = d.verbs.iter().find(|v| v.name == verbs::ANNOTATE).expect("declared");
    assert!(matches!(annotate.access, core_pack_api::Access::Write { undo: core_pack_api::Undo::Unstated, .. }), "{:?}", annotate.access);
}

/// Sentence 2's rating (shared core page 13, line 16): `affect.rate.pay` rates a claim from the evidence turns
/// Memory gives as its sources (here a reading by hand and the tagger's), and `affect.read` answers that rating. The
/// same evidence again writes nothing; a new reading of one turn writes the next generation, the old one superseded.
#[test]
fn a_claim_is_rated_from_its_evidence_turns_and_the_read_answers_the_rating() {
    use pack_affect::forms::{RateOutcome, RateOutput, ReadArgs, ReadOutput};
    let mut vault = with_affect();
    let (_, before, after, here) = one_outcome_and_its_baseline(&mut vault);
    let (output, receipt) = done(vault.owner_answer(verbs::RATE_PAY, &here.claim, home()), &verbs::RATE_PAY);
    assert_eq!(proofs_host::decode::<RateOutput>(&output), RateOutput { outcome: RateOutcome::Rated, generation: 1 });
    assert_eq!(receipt.word, Some(pack_affect::receipts::RATED), "the receipt ends in the pack's word");
    let read: ReadOutput = owner_done(&mut vault, verbs::READ, &ReadArgs { claims: vec![here.claim.clone()] }, home());
    let [first] = read.ratings.as_slice() else { panic!("one rating: {:?}", read.ratings) };
    assert_eq!((first.generation, first.evidence, first.stale), (1, 2, false));
    assert_eq!(first.vad, vad(-0.125, 0.525, 0.375), "the mean of the reading by hand before and the tagger's after");
    let again: RateOutput = owner_done(&mut vault, verbs::RATE_PAY, &here.claim, home());
    assert_eq!(again, RateOutput { outcome: RateOutcome::Unchanged, generation: 1 }, "the same evidence writes nothing");
    annotate(&mut vault, &after, vad(0.75, 0.25, 0.5), home());
    let next: RateOutput = owner_done(&mut vault, verbs::RATE_PAY, &here.claim, home());
    assert_eq!(next, RateOutput { outcome: RateOutcome::Rated, generation: 2 });
    let read: ReadOutput = owner_done(&mut vault, verbs::READ, &ReadArgs { claims: vec![here.claim.clone()] }, home());
    assert_eq!((read.ratings[0].generation, read.ratings[0].vad), (2, vad(0.125, 0.525, 0.375)));
    let rows = rows_in_form::<ClaimVadRow>(&mut vault, &kinds::CLAIM_VAD);
    assert!(rows.iter().any(|r| r.generation == 1 && r.standing == Standing::Superseded), "the old rating stays in history");
    let mut evidence = vec![before, after];
    evidence.sort();
    assert!(rows.iter().all(|r| r.evidence == evidence), "each generation names its two evidence turns");
}

/// An update that landed and is asked again (the act run again after its inner supersede was applied, or the same
/// update called twice) reads what stands and answers done with the claim that replaced the one named: no second
/// claim, the count not raised twice.
#[test]
fn an_update_asked_again_after_it_landed_answers_done_with_the_claim_that_stands() {
    let mut vault = with_affect();
    let (_, before, _, first) = one_outcome_and_its_baseline(&mut vault);
    let later = turn(&mut vault, 3, "a later turn", home());
    annotate(&mut vault, &later, vad(0.5, 0.25, 0.5), home());
    let args = CopingUpdateArgs { claim: first.claim.clone(), before, after: later, confidence: 900 };
    let landed: CopingOutput = owner_done(&mut vault, verbs::COPING_UPDATE, &args, home());
    let again: CopingOutput = owner_done(&mut vault, verbs::COPING_UPDATE, &args, home());
    assert_eq!(again, landed, "the repeat answers the claim that stands");
    assert_eq!(coping_claims(&mut vault).len(), 2, "no second supersede");
}
