//! The gate's sentences that can pass on the core as it is, and the four tests every pack owes. Sentences 2, 4, 5,
//! 7 and 8 need G79, G87 or LEAD-CLAIM-READ: they are NOT PASSED in NOTES.md and have no test here.

use crate::vault::{Compliance, elsewhere, home, receiver, seed_rows, sender};
use core_gate::types::CallAnswer;
use core_pack_api::rows::store::RowKey;
use pack_compliance::forms::{AskReason, ChangeClass, Changed, RuleKind, RuleRow, Rules, RulesChange, RulesReadArgs, rule_row_id};
use pack_compliance::{kinds, verbs, words};
use proofs_host::{decode, done, refused};

fn land_the_seed(c: &mut Compliance) -> Changed {
    let (out, _) = done(c.call(None, verbs::RULES_TIGHTEN, &RulesChange { rows: seed_rows() }, home()), &verbs::RULES_TIGHTEN);
    decode(&out)
}

/// The rule rows in the closed Store; the vault is opened again after.
fn stored_rule_rows(c: &mut Compliance) -> usize {
    let n = c.vault.stored_rows().iter().filter(|(key, _)| key.table == kinds::TABLE_RULE).count();
    c.vault.reopen();
    n
}

/// A UK source-hygiene row: an addition to a named, covered place (a tightening).
fn uk_source_row() -> RuleRow {
    let mut row = seed_rows().into_iter().find(|r| r.kind == RuleKind::SourceHygiene).unwrap();
    row.place = "UK".into();
    row.requirement = "stand-in requirement 7f3a: the list source of a UK send is recorded".into();
    row
}

fn first_reason(c: &mut Compliance, r: pack_compliance::forms::ReceiverFacts, s: pack_compliance::forms::SenderFacts) -> Option<(AskReason, Option<(String, RuleKind)>)> {
    let v = c.judge(vec![r], s, "email").remove(0);
    v.asks.first().map(|f| (f.reason, f.rule.as_ref().map(|r| (r.place.clone(), r.kind))))
}

#[test]
fn with_the_31_seed_rows_in_the_vault_judge_gives_todays_verdicts_for_place_basis_and_strictest_wins_and_names_each_row_that_decided() {
    let mut c = Compliance::installed();
    let landed = land_the_seed(&mut c);
    assert_eq!(landed, Changed { class: ChangeClass::Refresh, rows_put: 31 }, "the shipped rows land as they are");
    assert_eq!(stored_rule_rows(&mut c), 31, "the 31 rows are in the vault");
    // Strictest wins: Germany has no content-marking row, the EU floor's row decides.
    let mut no_marking = sender();
    no_marking.commercial_marking_present = false;
    assert_eq!(first_reason(&mut c, receiver(Some("EU/DE")), no_marking), Some((AskReason::MissingMessageElement, Some(("EU".into(), RuleKind::ContentMarking)))));
    // Place: the same facts under the UK pass; a US send with an unknown list source asks on the US row.
    assert_eq!(first_reason(&mut c, receiver(Some("UK")), sender()), None);
    let mut unknown_list = receiver(Some("US"));
    unknown_list.list_source = None;
    assert_eq!(first_reason(&mut c, unknown_list, sender()), Some((AskReason::UnknownListSource, Some(("US".into(), RuleKind::SourceHygiene)))));
    // Basis: the UK's lawful basis as data: no opt-in, no business form, no soft opt-in.
    let mut no_basis = receiver(Some("UK"));
    no_basis.basis.explicit_opt_in = false;
    no_basis.legal_form = Some("sole_trader".into());
    assert_eq!(first_reason(&mut c, no_basis, sender()), Some((AskReason::MissingLawfulBasis, Some(("UK".into(), RuleKind::LawfulBasis)))));
    // Every bound row is named.
    let v = c.judge(vec![receiver(Some("EU/DE"))], sender(), "email").remove(0);
    assert!(v.bound.iter().any(|r| r.place == "EU" && r.kind == RuleKind::LawfulBasis) && v.bound.iter().any(|r| r.place == "EU/DE"));
}

#[test]
fn a_looser_row_through_tighten_is_refused_a_tighter_row_lands_at_once_and_a_looser_row_is_in_force_only_after_the_owners_loosen() {
    let mut c = Compliance::installed();
    land_the_seed(&mut c);
    // A tighter row lands at once, by a member's call too.
    let member = c.vault.let_in("a member", Some(home())).key;
    let (out, _) = done(c.call(Some(&member), verbs::RULES_TIGHTEN, &RulesChange { rows: vec![uk_source_row()] }, home()), &verbs::RULES_TIGHTEN);
    assert_eq!(decode::<Changed>(&out), Changed { class: ChangeClass::Tightening, rows_put: 1 });
    let mut unknown_list = receiver(Some("UK"));
    unknown_list.list_source = None;
    assert_eq!(first_reason(&mut c, unknown_list.clone(), sender()).map(|f| f.0), Some(AskReason::UnknownListSource));
    // The looser row: the UK lane's source row taken back to a requirement that names no prohibited source.
    let mut looser = uk_source_row();
    looser.prohibited_list_sources.clear();
    let refusal = refused(c.call(None, verbs::RULES_TIGHTEN, &RulesChange { rows: vec![looser.clone()] }, home()));
    assert_eq!(refusal.word, words::NOT_TIGHTER);
    // A member holds no power to loosen (it is in no role's preset): refused, and nothing of it is in force.
    let mut harvested = receiver(Some("UK"));
    harvested.list_source = Some("harvested".into());
    assert_eq!(refused(c.call(Some(&member), verbs::RULES_LOOSEN, &RulesChange { rows: vec![looser.clone()] }, home())).word.as_str(), "grant.missing_power");
    assert_eq!(first_reason(&mut c, harvested.clone(), sender()).map(|f| f.0), Some(AskReason::RuleViolation), "the looser row is in force nowhere before the Owner's word");
    // The Owner's own loosen is his yes (by Check-in's shipped table his own act goes with no ask).
    let (out, _) = done(c.call(None, verbs::RULES_LOOSEN, &RulesChange { rows: vec![looser] }, home()), &verbs::RULES_LOOSEN);
    assert_eq!(decode::<Changed>(&out).class, ChangeClass::LooseningOrUnordered);
    assert_eq!(first_reason(&mut c, harvested, sender()), None, "after the Owner's loosen the looser row is in force");
}

#[test]
fn a_receiver_of_unknown_place_is_judged_by_the_rows_of_compliance_strict_place_not_refused() {
    let mut c = Compliance::installed();
    land_the_seed(&mut c);
    let v = c.judge(vec![receiver(None)], sender(), "email").remove(0);
    assert_eq!(v.place_judged, "EU/DE");
    assert!(v.passes(), "an unknown place with facts the strict place's rows accept passes");
    let mut no_way_out = sender();
    no_way_out.optout_mechanism_present = false;
    assert_eq!(first_reason(&mut c, receiver(None), no_way_out), Some((AskReason::MissingMessageElement, Some(("EU".into(), RuleKind::OptoutMechanism)))));
}

#[test]
fn installed_with_the_cores_verb_its_verbs_answer_with_no_step_by_hand() {
    let mut c = Compliance::installed();
    // Before any row is landed the shipped rows are in force (the old rule: the seed while the vault holds none).
    assert!(c.judge(vec![receiver(Some("UK"))], sender(), "email")[0].passes());
    let (out, _) = done(c.call(None, verbs::RULES_READ, &RulesReadArgs { place: Some("eu/de".into()), channel: Some("email".into()) }, home()), &verbs::RULES_READ);
    let rows = decode::<Rules>(&out).rows;
    assert!(!rows.is_empty() && rows.iter().all(|r| r.place == "EU" || r.place == "EU/DE"));
}

#[test]
fn closed_reopened_and_ticked_the_rows_and_verdicts_are_the_same_once() {
    let mut c = Compliance::installed();
    land_the_seed(&mut c);
    done(c.call(None, verbs::RULES_TIGHTEN, &RulesChange { rows: vec![uk_source_row()] }, home()), &verbs::RULES_TIGHTEN);
    let mut unknown_list = receiver(Some("UK"));
    unknown_list.list_source = None;
    let before = c.judge(vec![unknown_list.clone()], sender(), "email");
    c.vault.close();
    c.vault.reopen();
    c.vault.ticks(4);
    assert_eq!(stored_rule_rows(&mut c), 32, "no row twice, none lost");
    assert_eq!(c.judge(vec![unknown_list], sender(), "email"), before);
}

#[test]
fn a_reader_at_another_place_sees_no_row_of_this_place_and_a_person_without_the_power_is_refused() {
    let mut c = Compliance::installed();
    land_the_seed(&mut c);
    done(c.call(None, verbs::RULES_TIGHTEN, &RulesChange { rows: vec![uk_source_row()] }, home()), &verbs::RULES_TIGHTEN);
    // The row is there for a reader at home.
    let read = |c: &mut Compliance, place| {
        let (out, _) = done(c.call(None, verbs::RULES_READ, &RulesReadArgs { place: Some("UK".into()), channel: None }, place), &verbs::RULES_READ);
        decode::<Rules>(&out).rows
    };
    assert!(read(&mut c, home()).iter().any(|r| r.kind == RuleKind::SourceHygiene));
    // At another place the home rows are not in force: only the shipped ones, without it.
    assert!(!read(&mut c, elsewhere()).iter().any(|r| r.kind == RuleKind::SourceHygiene && r.place == "UK"));
    // A person let in with no role reads nothing.
    let stranger = c.vault.let_in("no role", None).key;
    assert!(matches!(c.call(Some(&stranger), verbs::RULES_READ, &RulesReadArgs::default(), home()), CallAnswer::Refused { .. }));
}

#[test]
fn an_erase_of_a_rule_row_with_the_pack_switched_off_leaves_no_row_that_holds_its_words() {
    let mut c = Compliance::installed();
    land_the_seed(&mut c);
    done(c.call(None, verbs::RULES_TIGHTEN, &RulesChange { rows: vec![uk_source_row()] }, home()), &verbs::RULES_TIGHTEN);
    let words = b"stand-in requirement 7f3a";
    let before = c.vault.tables_holding(words);
    c.vault.reopen();
    assert!(before.iter().any(|t| t.starts_with(kinds::TABLE_RULE.as_str())), "the words sit in the rule row first: {before:?}");
    let key = RowKey::by_id(kinds::TABLE_RULE, rule_row_id(&home(), &uk_source_row().rule_ref()));
    // The pack switched off: the erase is the core's alone.
    done(c.call(None, core_pack::verbs::SWITCH_OFF, &pack_compliance::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    c.vault.erase_confirmed(&key, home());
    c.vault.ticks(8);
    assert_eq!(c.vault.tables_holding(words), Vec::<String>::new(), "no stored row keeps the erased row's words");
}


#[test]
fn a_row_older_than_compliance_verified_max_age_secs_makes_judge_ask_and_after_rules_verify_the_same_judgement_passes() {
    use pack_compliance::forms::{RowVerification, Verified, VerifyArgs};
    let mut c = Compliance::installed();
    land_the_seed(&mut c);
    // A year and a day later every shipped row is stale.
    c.vault.machine.later(366 * 86_400_000);
    let v = c.judge(vec![receiver(Some("UK"))], sender(), "email").remove(0);
    assert!(v.asks.iter().any(|f| f.reason == AskReason::StaleRule), "a stale row asks: {v:?}");
    let today = c.vault.now() / 1_000;
    let rows: Vec<RowVerification> = seed_rows()
        .into_iter()
        .filter(|r| v.bound.contains(&r.rule_ref()))
        .map(|r| RowVerification { rule: r.rule_ref(), expected_version: r.version, source: r.source.clone(), verified_at: today })
        .collect();
    let (out, _) = done(c.call(None, verbs::RULES_VERIFY, &VerifyArgs { rows }, home()), &verbs::RULES_VERIFY);
    assert!(decode::<Verified>(&out).rows_verified > 0);
    assert!(c.judge(vec![receiver(Some("UK"))], sender(), "email")[0].passes(), "after the verify the same judgement passes");
    // A verified date after now is refused.
    let r = seed_rows().remove(0);
    let future = RowVerification { rule: r.rule_ref(), expected_version: r.version, source: r.source, verified_at: today + 86_400 };
    assert_eq!(refused(c.call(None, verbs::RULES_VERIFY, &VerifyArgs { rows: vec![future] }, home())).word, words::VERIFIED_IN_FUTURE);
}
