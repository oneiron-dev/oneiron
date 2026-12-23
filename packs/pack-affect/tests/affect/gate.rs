//! The sentences of the gate that pass on the core as it is, each named as its sentence, and the four every
//! pack owes. A sentence that cannot pass is not here: NOTES.md names its need.

use super::{annotate, elsewhere, home, observe, owner_done, person, rows_in_form, sealed_turn, turn, vad, with_affect};
use core_pack_api::rows::memory::{ClaimBody, TABLE_CLAIM, claim_of_key};
use core_pack_api::rows::store::RowKey;
use pack_affect::forms::{ClaimVadRow, CopingOutput, CopingRecordArgs, CopingUpdateArgs, CopingWithdrawArgs, LookupArgs, LookupOutput, ProcessedArgs, ProcessedOutput, ProcessedRow, Standing, Way};
use pack_affect::{kinds, verbs};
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

// Loss: a member who cannot read the person records or looks up that person's coping claims from readings they may not see.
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
