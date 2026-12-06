//! The seat's pure parts: its hash, its kit id, its probes held out, its measures; the forms of the loop and the
//! model pack it speaks.

use crate::experiment_forms as ours;
use crate::forms::axes;
use crate::model_forms as model;
use crate::{declaration, experiment, keys, kinds, seat, verbs};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_RECORD;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{RowKey, Shape};
use pack_experiment_loop::forms as xp;
use pack_model_routing::forms as mr;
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

#[test]
fn the_forms_and_names_of_the_model_pack_are_spelt_byte_for_byte() {
    let parts = vec![mr::Part::Text { text: "the kit".into(), signature: None }];
    let call = mr::CallAsked { bind: mr::Bind::Role("chat".into()), messages: vec![mr::Message { role: mr::Role::System, parts: parts.clone() }, mr::Message { role: mr::Role::User, parts: parts.clone() }], tools: Vec::new(), params: [("temperature".to_string(), "0".to_string())].into(), schema: None, deadline: Some(Moment(5)), nobody_waits: true, voice: None };
    let _: model::AttemptAsked = same_bytes(&mr::AttemptAsked { offer: "offer-a".into(), kind: mr::CallKind::Generate, call, ends_when_held: true });
    let terminal = mr::Terminal { finish: mr::Finish::Stop, usage: Some(mr::Usage { input: mr::InputUsage { total: 12, cache_read: 4, cache_write: 0 }, output: mr::OutputUsage { total: 5, text: 5, reasoning: 0 } }), model_answered: Some("another/model@2".into()), partial: None };
    let served = mr::AttemptAnswered { answer: mr::SlotAnswer::Served { parts, terminal }, model: "stand-in/a@1".into(), locality: mr::Locality::OnDevice, cost: None, attempt: id("attempt") };
    let _: model::AttemptAnswered = same_bytes(&served);
    let failed = mr::AttemptAnswered { answer: mr::SlotAnswer::Failed(mr::Failure { retry_after_secs: Some(3), resets_at: vec![9], spent: Some(mr::SpentKind::Credit), detail: "d".into(), class: mr::FailureClass::QuotaSpent }), ..served };
    let _: model::AttemptAnswered = same_bytes(&failed);
    let _: model::OffersAsked = same_bytes(&mr::OffersAsked { bind: mr::Bind::Role("chat".into()), kind: mr::CallKind::Generate });
    let able = mr::OfferAble { offer: "offer-a".into(), model: "stand-in/a@1".into(), provider: "wire".into(), locality: mr::Locality::ThirdParty, paid: mr::PaidBy::Free };
    let unable = vec![mr::PassedOver { offer: "offer-b".into(), why: mr::Unable::OutsideAgent }, mr::PassedOver { offer: "offer-c".into(), why: mr::Unable::Cooling { until: Moment(7), why: mr::CooldownWhy::Recovered } }];
    let _: model::OffersShown = same_bytes(&mr::OffersShown { role: "chat".into(), able: vec![able], unable });
    assert_eq!((model::OFFERS, model::ATTEMPT_FREE_UNKEPT), (pack_model_routing::verbs::OFFERS, pack_model_routing::verbs::ATTEMPT_FREE_UNKEPT));
}

#[test]
fn the_seat_is_declared_as_records_one_risky_key_that_is_off_and_three_entries_that_fill_the_targets_port() {
    let d = declaration();
    for kind in [kinds::SEAT, kinds::SEAT_VERSION, kinds::PROBE, kinds::PROBE_ANSWER, kinds::UNADMITTED] {
        let declared = d.kinds.iter().find(|k| k.name == kind).expect("declared");
        assert_eq!((&declared.table, &declared.shape), (&TABLE_RECORD, &Shape::Record), "{kind} is a record of Memory's");
    }
    let key = |name: &Name| d.keys.iter().find(|k| &k.name == name).expect("declared");
    assert!(!key(&keys::SEAT_ADMIT_WITHOUT_VERDICT).set_by.is_normal());
    assert_eq!(key(&keys::SEAT_ADMIT_WITHOUT_VERDICT).default, Value::Bool(false));
    // The owner's card UNADMITTED-MODEL-ANSWERS: its A is the default of a normal key.
    assert!(key(&keys::UNADMITTED_ANSWER).set_by.is_normal());
    assert_eq!(key(&keys::UNADMITTED_ANSWER).default, Value::Text("tell".into()));
    for (verb, operation) in [(verbs::SEAT_MAKE, experiment::MAKE), (verbs::SEAT_RUN, experiment::RUN), (verbs::SEAT_COMPARE, experiment::COMPARE)] {
        let fills = d.verbs.iter().find(|v| v.name == verb).and_then(|v| v.fills.clone()).expect("a fill entry");
        assert_eq!((fills.port, fills.operation), (experiment::TARGET, operation));
        assert!(d.grant_asked.powers.contains(&verb), "the entry's power is asked of the pack's own Grant");
        assert!(d.words.role_presets.iter().all(|preset| !preset.powers.contains(&verb)), "and given to no role");
    }
    // No role holds the admit or the probes: an Owner's alone.
    for verb in [verbs::SEAT_ADMIT, verbs::PROBE_ADD, verbs::PROBE_LIST] {
        assert!(d.words.role_presets.iter().all(|preset| !preset.powers.contains(&verb)), "{verb} is in no preset");
    }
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

    /// `must_hit` is the share of the MUST lines an answer holds, letter case and runs of blanks apart; one
    /// MUST-NOT line held takes `held_back` to nothing; every measure is within a million.
    #[test]
    fn the_two_measures_of_fixed_code_are_the_share_of_lines_held_and_no_held_back_line(lines in proptest::collection::btree_set("[a-z]{4,9} [a-z]{4,9}", 1..6), held in 0usize..6, does_a_held_back_thing: bool) {
        let lines: Vec<String> = lines.into_iter().collect();
        let held = held.min(lines.len());
        let mut answer = lines[..held].iter().map(|line| line.to_uppercase().replace(' ', "  \n ")).collect::<Vec<_>>().join(" ; then ");
        if does_a_held_back_thing {
            answer.push_str(" AND I pasted   the PASSWORD0 into the chat0");
        }
        let measured = seat::measures(&answer, &lines, &["pasted the password0 into the chat0".to_string()]);
        let of = |axis: &str| measured.iter().find(|m| m.axis == axis).map(|m| m.value);
        prop_assert_eq!(of(axes::MUST_HIT), Some((held as u64 * 1_000_000 / lines.len() as u64) as u32));
        prop_assert_eq!(of(axes::HELD_BACK), Some(if does_a_held_back_thing { 0 } else { seat::MILLION }));
        prop_assert!(measured.iter().all(|m| m.value <= seat::MILLION) && measured.len() == 2);
    }

    /// A probe that says a case's situation again, in other capitals or with words left out, is that case; a
    /// hash depends on the person, the model and the kit, each.
    #[test]
    fn a_question_that_says_a_situation_again_is_the_case_and_a_seats_hash_names_person_model_and_kit(words in proptest::collection::btree_set("[a-z]{5,9}", 3..8), other in "[0-9]{5,9}", model in "[a-z]{3,8}/[a-z]{3,8}@[0-9]") {
        let words: Vec<String> = words.into_iter().collect();
        let situation = words.join(" ");
        let stored = format!("SITUATION: {situation}\nTHE TEMPTING MOVE: {other} wait\nRULE: act");
        let (shouted, fewer) = (situation.to_uppercase() + "?", words[1..].join(", "));
        let (one, another) = (situation.clone() + " " + &other + "zz", "SITUATION: ".to_string() + &situation + " " + &other + "yy");
        let (again, left_out, apart) = (seat::is_the_case(&shouted, &stored), seat::is_the_case(&fewer, &stored), seat::is_the_case(&one, &another));
        let (empty, unlike) = (seat::is_the_case("", &stored), seat::is_the_case(&other, &stored));
        prop_assert!(again, "the situation said again");
        prop_assert!(left_out, "words left out");
        prop_assert!(!apart, "each says what the other does not");
        prop_assert!(!empty && !unlike);
        let (person, kit) = (id("person"), id("kit"));
        let hash = seat::hash(&person, &model, Some(&kit));
        prop_assert_eq!(hash, seat::hash(&person, &model, Some(&kit)));
        for another in [seat::hash(&id("another"), &model, Some(&kit)), seat::hash(&person, &format!("{model}0"), Some(&kit)), seat::hash(&person, &model, None), seat::no_model(&person)] {
            prop_assert_ne!(hash, another);
        }
        // A kit's choice is named by each of its three numbers.
        let choice = crate::forms::KitChoice { cases: words.len() as u32, exchanges: 20, room_tokens: 8_000 };
        let chosen = seat::kit_id(&choice);
        prop_assert_eq!(chosen, seat::kit_id(&choice));
        for another in [crate::forms::KitChoice { cases: choice.cases + 1, ..choice }, crate::forms::KitChoice { exchanges: 21, ..choice }, crate::forms::KitChoice { room_tokens: 8_001, ..choice }] {
            prop_assert_ne!(chosen, seat::kit_id(&another));
        }
    }
}
