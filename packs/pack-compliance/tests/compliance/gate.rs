//! The gate's sentences that can pass on the core as it is, and the four tests every pack owes. Sentences 2, 5 and
//! the hook's half of 4 need G79, G87 or G91: they are NOT PASSED in NOTES.md and have no test here.

use crate::vault::{Compliance, home, receiver, seed_rows, sender};
use pack_compliance::forms::{AskReason, Changed, RuleKind, RuleRow, RulesChange};
use pack_compliance::{kinds, verbs, words};
use proofs_host::{decode, done, refused};

fn land_the_seed(c: &mut Compliance) -> Changed {
    let (out, _) = done(c.call(None, verbs::RULES_TIGHTEN, &RulesChange { rows: seed_rows() }, home()), &verbs::RULES_TIGHTEN);
    decode(&out)
}

/// The rows that name a rule in force, in the closed Store; the vault is opened again after.
fn stored_rule_rows(c: &mut Compliance) -> usize {
    let n = c.vault.stored_rows().iter().filter(|(key, _)| key.table == kinds::TABLE_RULE_IN_FORCE).count();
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

/// Strictest wins across places (sentence 1): a row at a narrow place never hides a stricter wider row.
#[test]
fn a_stricter_row_landed_at_a_wider_place_after_a_narrow_one_binds_a_send_at_the_narrow_place_and_only_the_changed_row_is_stored() {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::scope::{Axis, Place};
    let narrow = Place { facet: Axis::One(Id::of(Purpose::new("test.compliance"), &[b"a facet"])), ..home() };
    let mut c = Compliance::installed();
    let put = |c: &mut Compliance, row: &RuleRow, place: Place| decode::<Changed>(&done(c.call(None, verbs::RULES_TIGHTEN, &RulesChange { rows: vec![row.clone()] }, place), &verbs::RULES_TIGHTEN).0);
    // The first change at the narrow place stores that one row; nothing copies the seed there, and it still binds.
    let mut row = uk_source_row();
    assert_eq!(put(&mut c, &row, narrow).rows_put, 1);
    assert_eq!(stored_rule_rows(&mut c), 1, "only the changed row is stored");
    let mut no_basis = receiver(Some("UK"));
    no_basis.basis.explicit_opt_in = false;
    no_basis.legal_form = Some("sole_trader".into());
    assert_eq!(c.judge_at(narrow, vec![no_basis], sender(), "email")[0].asks.first().map(|f| f.reason), Some(AskReason::MissingLawfulBasis), "the shipped rows still bind at the narrow place");
    // A refresh of the narrow row: the next version, another penalty note.
    row.version += 1;
    row.penalty_note = "stand-in note 4b2e".into();
    assert_eq!(put(&mut c, &row, narrow).rows_put, 1);
    assert!(c.judge_at(narrow, vec![receiver(Some("UK"))], sender(), "email")[0].passes(), "a send from a double opt-in list passes the narrow row");
    // Later a stricter row of the same identity lands at the wider place: it prohibits that list source.
    let mut wide = uk_source_row();
    wide.prohibited_list_sources.push("double_opt_in".into());
    assert_eq!(put(&mut c, &wide, home()).rows_put, 1);
    for place in [home(), narrow] {
        let v = c.judge_at(place, vec![receiver(Some("UK"))], sender(), "email").remove(0);
        assert!(v.asks.iter().any(|f| f.rule.as_ref() == Some(&wide.rule_ref())), "the stricter wider row binds at the wide and at the narrow place: {v:?}");
        assert_eq!(v.bound.iter().filter(|r| **r == wide.rule_ref()).count(), 1, "and the rule is named once: {v:?}");
    }
    // A row stored ONLY at the wider place binds from there: a verification or a looser row at the narrow place
    // would change no verdict, and each is refused (no answer says "verified" or "put" for it).
    let mut only_wide = uk_source_row();
    only_wide.place = "EU/DE".into();
    assert_eq!(put(&mut c, &only_wide, home()).rows_put, 1);
    let checked = pack_compliance::forms::RowVerification { rule: only_wide.rule_ref(), expected_version: only_wide.version, source: only_wide.source.clone(), verified_at: only_wide.verified_at + 1 };
    assert_eq!(refused(c.call(None, verbs::RULES_VERIFY, &pack_compliance::forms::VerifyArgs { rows: vec![checked] }, narrow)).word, words::NO_SUCH_RULE);
    only_wide.version += 1;
    only_wide.prohibited_list_sources.clear();
    assert_eq!(refused(c.call(None, verbs::RULES_LOOSEN, &RulesChange { rows: vec![only_wide] }, narrow)).word, words::NO_SUCH_RULE);
    assert_eq!(stored_rule_rows(&mut c), 3, "nothing was stored at the narrow place for it");
}

// Loss guarded: a looser rule lands through the tighten door with no Owner yes.
#[test]
fn a_looser_row_through_tighten_is_refused() {
    let mut c = Compliance::installed();
    land_the_seed(&mut c);
    done(c.call(None, verbs::RULES_TIGHTEN, &RulesChange { rows: vec![uk_source_row()] }, home()), &verbs::RULES_TIGHTEN);
    let mut looser = uk_source_row();
    looser.prohibited_list_sources.clear();
    looser.version += 1;
    assert_eq!(refused(c.call(None, verbs::RULES_TIGHTEN, &RulesChange { rows: vec![looser] }, home())).word, words::NOT_TIGHTER);
    let mut unknown_list = receiver(Some("UK"));
    unknown_list.list_source = None;
    let verdict = c.judge(vec![unknown_list], sender(), "email").remove(0);
    assert!(verdict.asks.iter().any(|ask| ask.reason == AskReason::UnknownListSource), "the tighter row in force still binds: {verdict:?}");
}
