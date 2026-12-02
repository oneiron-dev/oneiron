//! The declaration, the forms other packs read, and the pure parts the body adds over the ported modules.

use crate::body::{first_version_key, head_key, question_id, version_key};
use crate::body::asking::value_of_text;
use crate::body::labels::{label_key, window_key};
use crate::body::question::{WORDS_BYTES_AT_MOST, check};
use crate::forms::{AnswerRoute, AnswerType, AnswerValue, JoinAuthored, Keeping, LabelRow, LabelsShown, PlacedLabel, QuestionAuthored, Rung};
use crate::{declaration, effects, keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::setting::SetBy;
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::ReaderRule;
use pack_typed_judgments::forms::{AnswerRoute as JudgeRoute, LabelledAnswer};
use pack_typed_judgments::values::Rung as JudgeRung;
use proptest::prelude::*;

const TEST: Purpose = Purpose::new("standq.unit_test");

fn id(n: u64) -> Id {
    Id::of(TEST, &[&n.to_be_bytes()])
}

fn unit(n: u64) -> EntityId {
    EntityId(id(n))
}

fn authored(units: Vec<EntityId>) -> QuestionAuthored {
    QuestionAuthored {
        words: "Is this lead ready for a call?".into(),
        answer_type: AnswerType::YesNo,
        criteria: Default::default(),
        units,
        joins: Vec::new(),
        keeping: Keeping::Once,
        binding: None,
    }
}

#[test]
fn the_declaration_is_true_and_its_pin_is_stable() {
    let d = declaration();
    assert_eq!(d.pin(), declaration().pin());
    let declared: Vec<_> = d.verbs.iter().map(|v| v.name.clone()).collect();
    for verb in [verbs::READ, verbs::LIST, verbs::LABELS, verbs::CREATE, verbs::EDIT, verbs::PAUSE, verbs::RESUME, verbs::END, verbs::ASK, verbs::WITHDRAW, verbs::REFRESH, verbs::CLOSE] {
        assert!(declared.contains(&verb), "{verb} is declared");
    }
    assert!(!declared.contains(&verbs::PROJECT), "the entry that hears waits for a kind to hear (need G112)");
    for kind in [kinds::LABEL, kinds::WINDOW] {
        assert_eq!(d.kinds.iter().find(|k| k.name == kind).expect("declared").readers, ReaderRule::ReadersOfSources, "{kind} is read only by the readers of its answer");
    }
    assert!(d.keys.iter().all(|k| k.set_by == SetBy::default()), "every key is NORMAL (the brief's ruling (a))");
    assert_eq!(d.keys.len(), 6);
    for key in [keys::REFRESH_EVERY, keys::REFRESH_RETRY, keys::ASK_DEADLINE, keys::ASK_NEIGHBOURS, keys::ASK_NEIGHBOUR_SCAN, keys::ASK_SOURCE_BYTES] {
        assert!(d.keys.iter().any(|k| k.name == key), "{key} is declared");
    }
    assert!(d.effects.iter().all(|e| !e.guarded) && d.effects.iter().any(|e| e.name == effects::ANSWERS));
    assert!(d.requests.shapes.is_empty() && d.ports_offered.is_empty() && d.ports_filled.is_empty(), "no outside request and no port");
    assert!(d.words.error_words.contains(&words::NOT_A_UNIT) && d.words.receipt_words.contains(&words::DECISION_NOT_SERVED));
}

#[test]
fn every_later_version_and_the_head_sit_under_the_first_versions_key() {
    let question = question_id(&id(1));
    let first = first_version_key(&question);
    assert_eq!(version_key(&question, 1).key, first);
    for version in [2u32, 3, u32::MAX] {
        let key = version_key(&question, version).key;
        assert!(key.starts_with(&first) && key[first.len()] == b'/', "version {version} is under the first");
    }
    assert_ne!(version_key(&question, 2), version_key(&question, 3));
    let head = head_key(&question).key;
    assert!(head.starts_with(&first) && head[first.len()] == b'/');
    assert_ne!(question_id(&id(1)), question_id(&id(2)), "one question per act");
}

proptest! {
    /// One label for one answer and one fact (STANDQ-I3): the key differs as soon as one of them does.
    #[test]
    fn a_label_key_is_one_answer_and_one_fact(a in 0u64..64, b in 0u64..64, f in 0u64..64, g in 0u64..64, v in 1u32..4) {
        let q = question_id(&id(9));
        prop_assert_eq!(label_key(&q, v, &id(a), &id(f)) == label_key(&q, v, &id(b), &id(g)), a == b && f == g);
        prop_assert_ne!(label_key(&q, v, &id(a), &id(f)), label_key(&q, v + 1, &id(a), &id(f)));
        prop_assert_eq!(window_key(&q, v, &id(a)) == window_key(&q, v, &id(b)), a == b);
    }

    /// `typed-judgments` reads a label as its `LabelledAnswer`, byte for byte, and a page as its pairs of a place and
    /// a label that read (or did not).
    #[test]
    fn a_label_row_encodes_as_typed_judgments_labelled_answer(
        version in any::<u32>(), label in any::<bool>(), weight in 0u16..=1000, chance in 0u16..=1000,
        route in 0usize..5, rung in 0usize..6, policy in any::<u32>(), yes_no in proptest::option::of(any::<bool>()),
    ) {
        let rungs = [Rung::Rule, Rung::Head, Rung::DecisionWire, Rung::Precision, Rung::LabelRead, Rung::Large];
        let judge_rungs = [JudgeRung::Rule, JudgeRung::Head, JudgeRung::DecisionWire, JudgeRung::Precision, JudgeRung::LabelRead, JudgeRung::Large];
        let (ours, theirs) = match route {
            0 => (AnswerRoute::Direct { rung: rungs[rung] }, JudgeRoute::Direct { rung: judge_rungs[rung] }),
            1 => (AnswerRoute::SteppedUp { rung: rungs[rung] }, JudgeRoute::SteppedUp { rung: judge_rungs[rung] }),
            2 => (AnswerRoute::StepUnfinished { rung: rungs[rung] }, JudgeRoute::StepUnfinished { rung: judge_rungs[rung] }),
            3 => (AnswerRoute::Selection { rung: rungs[rung] }, JudgeRoute::Selection { rung: judge_rungs[rung] }),
            _ => (AnswerRoute::Rule, JudgeRoute::Rule),
        };
        let name = crate::forms::question_name(&question_id(&id(3)));
        let row = LabelRow { question: name.clone(), version, answer: id(4), fact: id(5), label, weight_permille: weight, chance_permille: chance, route: ours, model: id(6), policy, yes_no };
        let pair = LabelledAnswer { question: name, version, answer: id(4), fact: id(5), label, weight_permille: weight, chance_permille: chance, route: theirs, model: id(6), policy, yes_no };
        let bytes = postcard::to_allocvec(&row).unwrap();
        prop_assert_eq!(&bytes, &postcard::to_allocvec(&pair).unwrap());
        let place = Place::whole_world(id(7));
        let page = LabelsShown { labels: vec![PlacedLabel { place, label: Some(row) }, PlacedLabel { place, label: None }], next: None };
        let (read, _): (Vec<(Place, Option<LabelledAnswer>)>, Option<Vec<u8>>) = postcard::from_bytes(&postcard::to_allocvec(&page).unwrap()).unwrap();
        prop_assert_eq!(read, vec![(place, Some(pair)), (place, None)]);
    }

    /// An answer's text reads back as the value of the question's type, and a text of no such value as none.
    #[test]
    fn an_answers_text_reads_back_only_as_a_value_of_its_type(score in -50i64..50, option in 0usize..4) {
        let options: Vec<String> = ["red", "green", "blue"].map(String::from).to_vec();
        prop_assert_eq!(value_of_text(&AnswerType::Score { lowest: -10, highest: 10 }, &score.to_string()), (-10..=10).contains(&score).then_some(AnswerValue::Score(score)));
        let text = ["red", "green", "blue", "violet"][option];
        prop_assert_eq!(value_of_text(&AnswerType::Choice { options }, text), (option < 3).then(|| AnswerValue::Choice(text.into())));
    }
}

#[test]
fn a_yes_or_no_and_a_place_read_back_and_nothing_else_does() {
    assert_eq!(value_of_text(&AnswerType::YesNo, "yes"), Some(AnswerValue::YesNo(true)));
    assert_eq!(value_of_text(&AnswerType::YesNo, "no"), Some(AnswerValue::YesNo(false)));
    assert_eq!(value_of_text(&AnswerType::YesNo, "maybe"), None);
    assert_eq!(value_of_text(&AnswerType::Location, "1,-2,3,4"), Some(AnswerValue::Location(vec![1, -2, 3, 4])));
    assert_eq!(value_of_text(&AnswerType::Location, "1,a"), None);
}

#[test]
fn a_definition_is_refused_for_empty_words_a_zero_cadence_a_bad_criterion_or_a_join_outside_its_units() {
    let word = |q: QuestionAuthored| check(&q).map_err(|r| r.word.as_str().to_string());
    let units = vec![unit(1), unit(2)];
    assert_eq!(word(authored(units.clone())), Ok(()));
    assert_eq!(word(QuestionAuthored { words: "  ".into(), ..authored(units.clone()) }), Err("standq.definition_refused".into()));
    assert_eq!(word(QuestionAuthored { words: "a".repeat(WORDS_BYTES_AT_MOST + 1), ..authored(units.clone()) }), Err("standq.definition_refused".into()));
    assert!(word(QuestionAuthored { words: "a".repeat(WORDS_BYTES_AT_MOST), ..authored(units.clone()) }).is_ok());
    let zero = Keeping::Standing { on_arrival: false, every_seconds: Some(0) };
    assert_eq!(word(QuestionAuthored { keeping: zero, ..authored(units.clone()) }), Err("standq.definition_refused".into()));
    let mut criteria = crate::criteria::QuestionCriteria::default();
    criteria.yes_if_all.push(String::new());
    assert_eq!(word(QuestionAuthored { criteria, ..authored(units.clone()) }), Err("standq.definition_refused".into()));
    let stray = JoinAuthored { unit: unit(3), sources: vec![unit(1)] };
    assert_eq!(word(QuestionAuthored { joins: vec![stray], ..authored(units.clone()) }), Err("standq.definition_refused".into()));
    // Fix 9915: the count of units is no refusal.
    assert_eq!(word(authored((0..20_000).map(unit).collect())), Ok(()));
}
