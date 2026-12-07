//! The declaration, the forms other packs read, and the pure parts the body adds over the ported modules.

use crate::body::{entity_key, first_version_key, head_key, version_key};
use crate::body::asking::value_of_text;
use crate::body::labels::{label_key, window_key};
use crate::body::question::{WORDS_BYTES_AT_MOST, check};
use crate::forms::{AnswerRoute, AnswerType, AnswerValue, JoinAuthored, Keeping, LabelRow, LabelsShown, PlacedLabel, QuestionAuthored, Rung};
use crate::{declaration, effects, keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::setting::SetBy;
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{ReaderRule, RowKey};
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
    assert!(d.words.error_words.contains(&words::NOT_A_UNIT) && d.words.receipt_words.contains(&words::NOT_EVALUATED));
    assert!(d.words.receipt_words.iter().all(|w| w.as_str() != "standq.decision_not_served"), "a unit not evaluated ends in the sentence's own word");
    // The brief's rows: `standq.ask` and `standq.refresh` lose "money leaving, only through the nested typed
    // decision". A verb that declares that loss names how its amount is quoted and which line pays (`MoneyOut`), and
    // that is the nested decision's form (need G9). Until it lands the two declare no loss: this line fails then.
    for verb in [verbs::ASK, verbs::REFRESH] {
        assert!(d.verbs.iter().find(|v| v.name == verb).is_some_and(|v| v.losses.is_empty()), "{verb}: no loss until G9 gives the decision's quote");
    }
}

/// A question's id in these tests: an entity's id, as Memory makes the first version's.
fn question_id(of: &Id) -> EntityId {
    EntityId(of.clone())
}

#[test]
fn every_version_and_the_head_sit_under_the_questions_entity_id_so_its_erase_takes_them() {
    let question = core_pack_api::rows::memory::EntityId(id(1));
    let first = first_version_key(&question);
    for version in [1u32, 2, 3, u32::MAX] {
        let key = version_key(&question, version).key;
        assert!(key.starts_with(&first) && key[first.len()] == b'/', "version {version} is under the question's id");
    }
    assert_ne!(version_key(&question, 1), version_key(&question, 2));
    let head = head_key(&question).key;
    assert!(head.starts_with(&first) && head[first.len()] == b'/');
    assert_eq!(entity_key(&question), RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, question.0), "the question is its first version's entity");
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

fn claim(predicate: &str, value: &str, from: u64) -> core_pack_api::rows::memory::ClaimBody {
    use core_pack_api::rows::memory::{ApprovalState, BeliefState, ClaimBody, Source, Writer, WriterClass};
    use core_pack_api::rows::scope::{Moment, Window};
    ClaimBody {
        subject: unit(1),
        predicate: core_pack_api::base::register::Name::parse(predicate).unwrap(),
        value: value.into(),
        holds: Window { from: Some(Moment(from)), until: None },
        believed: Window { from: Some(Moment(from)), until: None },
        writer: Writer { id: id(8), class: WriterClass::Human },
        source: Source::UserStated,
        level: 0,
        belief: BeliefState::Believed,
        approval: ApprovalState::Approved,
        supersedes: None,
        replaced_by: None,
    }
}

/// A fact about the unit labels its answer by the binding's mapping, inside the window and whichever was written
/// first; an answer of the same question never labels it (the old arrival's rule), one of another question may.
#[test]
fn a_claim_inside_the_window_labels_the_answer_and_an_answer_of_the_same_question_never_does() {
    use crate::body::labels::fact_of_claim;
    use crate::outcome_binding::{OutcomeBinding, OutcomeSource};
    use crate::outcome_label::label_for_fact;
    use core_pack_api::rows::scope::Moment;
    let question = question_id(&id(1));
    let binding = OutcomeBinding {
        source: OutcomeSource::Claim { predicate: "deal.result".into() },
        horizon: 60,
        mapping: [("won".to_string(), true), ("lost".to_string(), false)].into_iter().collect(),
        weight_permille: 800,
        linked_by: None,
    };
    let label = |c: &core_pack_api::rows::memory::ClaimBody, kind| label_for_fact(question, &binding, Moment(1_000), &fact_of_claim(c, &kind, Moment(0), &question));
    assert_eq!(label(&claim("deal.result", "won", 30_000), core_pack_api::base::register::Name::new("crm.fact")), Some(true));
    assert_eq!(label(&claim("deal.result", "lost", 61_000), core_pack_api::base::register::Name::new("crm.fact")), Some(false));
    assert_eq!(label(&claim("deal.result", "won", 62_000), core_pack_api::base::register::Name::new("crm.fact")), None, "past the horizon");
    assert_eq!(label(&claim("deal.result", "won", 999), core_pack_api::base::register::Name::new("crm.fact")), None, "before the answer");
    let own = format!("{}.v1", crate::forms::question_name(&question));
    let mut same = claim("deal.result", "won", 30_000);
    same.predicate = core_pack_api::base::register::Name::parse(&own).unwrap();
    let as_answer = fact_of_claim(&same, &kinds::ANSWER, Moment(0), &question);
    assert_eq!(as_answer.answer_of_question, Some(question), "an answer of the same question is told as one");
    let other = fact_of_claim(&same, &kinds::ANSWER, Moment(0), &question_id(&id(2)));
    assert_eq!(other.answer_of_question, None);
}

/// A frame whose arguments do not read whole as the verb's form is said unreadable, so the Gate refuses it before any
/// hold (`CompiledBody::reads_input`).
#[test]
fn a_frame_that_does_not_read_as_the_verbs_form_is_unreadable() {
    use core_pack_api::{ActInput, CompiledBody};
    let body = crate::body();
    let frame = |args: Vec<u8>| ActInput { args, ..ActInput::default() }.encode();
    let named = postcard::to_allocvec(&crate::forms::QuestionNamed { question: unit(1) }).unwrap();
    assert!(body.reads_input(&verbs::PAUSE, &frame(named.clone())));
    let mut longer = named;
    longer.push(0);
    assert!(!body.reads_input(&verbs::PAUSE, &frame(longer)), "a byte past the form");
    assert!(!body.reads_input(&verbs::CREATE, &frame(vec![0xff; 3])));
    assert!(!body.reads_input(&verbs::ASK, b"no frame"));
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 754d84f668c9a193628eeed00934e0626165f28ef2f4effba57e2ed38cdf2513");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
