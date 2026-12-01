//! The declaration and the pure rules (the old `wire_health.rs` and `evidence.rs` hold no test module; their cases
//! are the states of a check: reported, passed by rule, answered, asked of a person, labelled).

use crate::declaration::{self, PER_CALLER, PER_VERB};
use crate::forms::{AnsweredBy, Named, QuestionState, ReportArgs, Subject, Verdict};
use crate::ladder::{self, Rung, Thresholds};
use crate::{declaration as decl, keys};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use proptest::prelude::*;

const TEST: Purpose = Purpose::new("volume.unit_test");

fn caller(n: u8) -> Subject {
    Subject::Caller(Id::of(TEST, &[&[n]]))
}

fn t() -> Thresholds {
    Thresholds { window_seconds: 60, per_verb: PER_VERB as u64, per_caller: PER_CALLER as u64, covers_seconds: 3_600, max_names: 16 }
}

fn report(subject: Subject, tally: u64) -> ReportArgs {
    ReportArgs { subject, tally, machine: None, names: Vec::new() }
}

#[test]
fn the_declaration_is_stable_and_every_key_is_normal() {
    let d = decl();
    assert_eq!(d.pin(), declaration::declaration().pin());
    // Ruling (a): every key NORMAL; the thresholds' defaults are today's numbers.
    assert!(d.keys.iter().all(|k| k.set_by == core_pack_api::decls::setting::SetBy::Normal));
    let int = |n: &Name| d.keys.iter().find(|k| &k.name == n).and_then(|k| k.default.as_int());
    assert_eq!(int(&keys::PER_CALLER), Some(1_000_000));
    assert_eq!(int(&keys::PER_VERB), Some(50_000_000));
    assert_eq!(int(&keys::WINDOW), Some(60));
    assert_eq!(int(&keys::QUESTION_MAX_NAMES), Some(16));
    assert_eq!(int(&keys::ANSWER_COVERS_SECONDS), Some(3_600));
    assert_eq!(int(&keys::OUTCOME_HORIZON_SECONDS), Some(2_592_000));
    assert_eq!(int(&keys::SWEEP_PAGE), Some(256));
}

#[test]
fn a_tally_at_the_threshold_crosses_and_one_below_does_not() {
    assert!(ladder::crosses(&caller(1), 1_000_000, &t()));
    assert!(!ladder::crosses(&caller(1), 999_999, &t()));
    let verb = Subject::Verb(Name::new("mail.send"));
    assert!(!ladder::crosses(&verb, 1_000_000, &t()), "a verb's tally is held to per_verb");
    assert!(ladder::crosses(&verb, 50_000_000, &t()));
}

#[test]
fn the_rule_passes_a_known_caller_else_a_person_is_asked_while_the_typed_path_is_not_built() {
    assert_eq!(ladder::rung(true, false), Rung::Rule);
    assert_eq!(ladder::rung(false, false), Rung::Person);
    assert_eq!(ladder::rung(false, true), Rung::Typed);
    assert_eq!(ladder::rung(true, true), Rung::Rule, "the rule comes before the typed path");
}

proptest! {
    /// Old `evidence.rs` `fold`: a crossing of a subject whose question is open adds a count and writes no new
    /// question, whatever the order of the moments.
    #[test]
    fn a_crossing_into_an_open_question_adds_a_count(at in prop::collection::vec(0u64..10_000_000, 1..20)) {
        let (mut row, opened) = ladder::fold(None, &report(caller(1), 2_000_000), Moment(at[0]), &t());
        prop_assert!(opened);
        for (i, a) in at.iter().enumerate().skip(1) {
            let (next, opened) = ladder::fold(Some(row), &report(caller(1), 2_000_000), Moment(*a), &t());
            prop_assert!(!opened);
            prop_assert_eq!(next.crossings, i as u64 + 1);
            row = next;
        }
        prop_assert_eq!(row.last_raised.0, *at.iter().max().unwrap());
        prop_assert_eq!(row.first_raised.0, at[0]);
    }

    /// Old `HealthCheck::covers` (`COVER_SECS`): an answer covers a crossing until covers_seconds after the later
    /// of its answer and its last crossing; past that, the crossing opens a new question in its place.
    #[test]
    fn an_answer_covers_the_next_crossing_for_its_seconds(answered in 0u64..1_000_000_000, after in 0u64..10_000_000) {
        let (mut row, _) = ladder::fold(None, &report(caller(2), 2_000_000), Moment(answered), &t());
        row.state = ladder::answered(Verdict::ValidBurst, AnsweredBy::Rule, Moment(answered));
        let at = Moment(answered + after);
        let (next, opened) = ladder::fold(Some(row), &report(caller(2), 2_000_000), at, &t());
        let in_force = after <= 3_600_000;
        prop_assert_eq!(opened, !in_force);
        if in_force {
            prop_assert_eq!(next.crossings, 2);
            let answered = matches!(next.state, QuestionState::Answered { .. });
            prop_assert!(answered);
        } else {
            prop_assert_eq!(next.crossings, 1);
            prop_assert_eq!(next.state, QuestionState::Open);
        }
    }

    /// Old `evidence.rs` `named` and `MAX_NAMED`: at most max names, the largest counts first, each name once,
    /// and the same names in any order give the same list.
    #[test]
    fn a_question_keeps_at_most_max_names_the_same_in_any_order(counts in prop::collection::vec((0u8..40, 0u64..1_000), 0..60), max in 0usize..20) {
        let names: Vec<Named> = counts.iter().map(|(n, c)| Named { name: caller(*n), count: *c }).collect();
        let kept = ladder::kept_names(&names, max);
        let mut reversed = names.clone();
        reversed.reverse();
        prop_assert_eq!(&kept, &ladder::kept_names(&reversed, max));
        prop_assert!(kept.len() <= max);
        prop_assert!(kept.windows(2).all(|w| w[0].count >= w[1].count));
        let mut seen = std::collections::BTreeSet::new();
        prop_assert!(kept.iter().all(|n| seen.insert(n.name.clone())));
    }

    /// Old `OUTCOME_HORIZON_SECS`: a label may be written until the horizon after the first crossing.
    #[test]
    fn a_label_is_in_horizon_until_its_seconds(first in 0u64..1_000_000_000, after in 0u64..5_000_000_000) {
        let (row, _) = ladder::fold(None, &report(caller(3), 2_000_000), Moment(first), &t());
        prop_assert_eq!(ladder::label_in_horizon(&row, Moment(first + after), 2_592_000), after <= 2_592_000_000);
    }
}
