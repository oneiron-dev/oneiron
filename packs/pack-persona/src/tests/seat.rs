//! The seat's pure parts: its hash, its kit id, its probes held out, its measures; the names of the loop it speaks.

use crate::forms::axes;
use crate::{experiment, seat};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{RowKey};
use pack_experiment_loop::forms as xp;
use proptest::prelude::*;

fn id(what: &str) -> Id {
    Id::of(Purpose::new("persona.seat_unit_test"), &[what.as_bytes()])
}

fn row(what: &str) -> RowKey {
    RowKey::new(Name::new("memory.record"), what.as_bytes().to_vec())
}

fn shown(word: xp::VerdictWord, voided: bool) -> xp::VerdictShown {
    xp::VerdictShown {
        verdict: id("verdict"),
        campaign: id("campaign"),
        target: xp::Target { filler: crate::PACK, thing: row("thing") },
        candidate: [3; 32],
        incumbent: [7; 32],
        goal: row("goal"),
        goal_revision: 4,
        word,
        axes: vec![xp::AxisMeasured { name: axes::MUST_HIT.into(), kind: xp::AxisKind::Primary, before: 0, after: 1_000_000 }, xp::AxisMeasured { name: axes::HELD_BACK.into(), kind: xp::AxisKind::Floor, before: 5, after: 6 }],
        cases: 2,
        families: 2,
        cohort: id("cohort"),
        exposure: id("exposure"),
        scorer: xp::Scorer::Digest,
        at: Moment(9),
        voided,
        scored: 2,
        asked: Some(id("ask")),
    }
}

#[test]
fn the_names_and_the_digest_of_an_output_are_those_of_the_experiment_loop() {
    assert_eq!(seat::output_digest("what a run said"), xp::output_digest("what a run said"));
    assert_eq!((experiment::PACK, experiment::TARGET, experiment::MAKE, experiment::RUN, experiment::COMPARE), (pack_experiment_loop::PACK, pack_experiment_loop::target::PORT, pack_experiment_loop::target::MAKE, pack_experiment_loop::target::RUN, pack_experiment_loop::target::COMPARE));
    assert_eq!(experiment::VERDICT_GET, pack_experiment_loop::verbs::VERDICT_GET);
    assert_eq!([experiment::MAKE_REQUEST, experiment::MADE, experiment::RUN_REQUEST, experiment::RAN, experiment::COMPARE_REQUEST, experiment::COMPARE_BYTES], [xp::names::MAKE_REQUEST, xp::names::MADE, xp::names::RUN_REQUEST, xp::names::RAN, xp::names::COMPARE_REQUEST, xp::names::COMPARE_BYTES]);
}

fn word() -> impl Strategy<Value = xp::VerdictWord> {
    prop_oneof![Just(xp::VerdictWord::Better), Just(xp::VerdictWord::NotBetter), Just(xp::VerdictWord::Tradeoff), Just(xp::VerdictWord::Unknown)]
}

proptest! {
    /// THE GATE'S RULE: a verdict admits only when it stands, is of this seat, is for this candidate, compared
    /// with the seat in use now and says `better`; any one of the five amiss refuses.
    #[test]
    fn a_verdict_admits_only_when_it_stands_is_of_this_seat_this_candidate_this_incumbent_and_says_better(word in word(), voided: bool, other_filler: bool, other_thing: bool, other_candidate: bool, other_incumbent: bool) {
        let verdict = shown(word, voided);
        let filler = if other_filler { Name::new("another") } else { crate::PACK };
        let thing = if other_thing { row("another thing") } else { row("thing") };
        let candidate = if other_candidate { [4; 32] } else { [3; 32] };
        let incumbent = if other_incumbent { [8; 32] } else { [7; 32] };
        let refuses = seat::verdict_refuses(&verdict, &filler, &thing, &candidate, &incumbent);
        let admits = refuses.is_none();
        prop_assert_eq!(admits, word == xp::VerdictWord::Better && !voided && !other_filler && !other_thing && !other_candidate && !other_incumbent);
    }
}
