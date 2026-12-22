//! The seat's pure parts: its hash, its kit id, its probes held out, its measures; the forms of the loop and the
//! model pack it speaks.

use crate::experiment_forms as ours;
use crate::forms::axes;
use crate::{experiment, seat};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{RowKey};
use pack_experiment_loop::forms as xp;
use proptest::prelude::*;
use serde::Serialize;
use serde::de::DeserializeOwned;

fn id(what: &str) -> Id {
    Id::of(Purpose::new("persona.seat_unit_test"), &[what.as_bytes()])
}

fn row(what: &str) -> RowKey {
    RowKey::new(Name::new("memory.record"), what.as_bytes().to_vec())
}

/// The other pack's value read as this crate's copy of its form, and written again: the same bytes.
fn same_bytes<A: Serialize, B: Serialize + DeserializeOwned>(theirs: &A) -> B {
    let bytes = postcard::to_allocvec(theirs).expect("plain data");
    let read: B = postcard::from_bytes(&bytes).expect("this crate's copy reads the other pack's bytes");
    assert_eq!(postcard::to_allocvec(&read).expect("plain data"), bytes, "and writes them again byte for byte");
    read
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
fn the_forms_and_names_of_the_experiment_loop_are_spelt_byte_for_byte() {
    let _: ours::MakeRequest = same_bytes(&xp::MakeRequest { campaign: id("c"), thing: row("t"), parents: vec![[1; 32], [2; 32]], change: Some(row("change")) });
    let _: ours::Made = same_bytes(&xp::Made { hash: [4; 32], version: row("v") });
    let _: ours::RunRequest = same_bytes(&xp::RunRequest { campaign: id("c"), thing: row("t"), version: [5; 32], case: row("case") });
    let _: ours::Ran = same_bytes(&xp::Ran { output: row("o"), digest: [6; 32], measures: vec![xp::RunMeasure { axis: axes::MUST_HIT.into(), value: 500_000 }] });
    let _: ours::CompareRequest = same_bytes(&xp::CompareRequest { thing: row("t"), version: [8; 32] });
    let _: ours::CompareBytes = same_bytes(&xp::CompareBytes { bytes: vec![1, 2, 3] });
    let _: ours::VerdictAsk = same_bytes(&xp::VerdictAsk::OfCandidate(xp::CandidateRef { campaign: id("c"), hash: [9; 32] }));
    let _: ours::VerdictAsk = same_bytes(&xp::VerdictAsk::AtRow(row("verdict")));
    for word in [xp::VerdictWord::Better, xp::VerdictWord::NotBetter, xp::VerdictWord::Tradeoff, xp::VerdictWord::Unknown] {
        let _: ours::Verdicts = same_bytes(&xp::Verdicts { verdicts: vec![shown(word, word == xp::VerdictWord::Unknown)] });
    }
    let _: crate::forms::VerdictRef = same_bytes(&xp::VerdictRef { campaign: id("c"), verdict: id("v") });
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
        let theirs = shown(word, voided);
        let ours: ours::VerdictShown = same_bytes(&theirs);
        let filler = if other_filler { Name::new("another") } else { crate::PACK };
        let thing = if other_thing { row("another thing") } else { row("thing") };
        let candidate = if other_candidate { [4; 32] } else { [3; 32] };
        let incumbent = if other_incumbent { [8; 32] } else { [7; 32] };
        let admits = seat::verdict_refuses(&ours, &filler, &thing, &candidate, &incumbent).is_none();
        prop_assert_eq!(admits, word == xp::VerdictWord::Better && !voided && !other_filler && !other_thing && !other_candidate && !other_incumbent);
    }
}
