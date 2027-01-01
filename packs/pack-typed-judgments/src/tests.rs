mod check_in;
mod on_rows;

use crate::declaration;
use crate::fit::{self, Point};
use crate::forms::{AnswerRoute, LabelledAnswer};
use crate::model_forms::{CallAnswered, Finish, Locality, Part, ServedBy};
use crate::rung_read::{RuleRow, level_score, read_head, read_distribution, read_rules, read_scores};
use crate::state::{cut_text, fit_reserve_state};
use crate::tournament::{chunks, round_sizes, tournament};
use crate::values::*;
use crate::walk::{AbstainWhy, Policy, Read, Reader, RungAnswer, walk};
use crate::{keys, verbs};
use crate::note::note;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Moment;
use proptest::prelude::*;
use std::collections::VecDeque;

const T: Purpose = Purpose::new("judge.test");

fn question(contract: AnswerContract) -> DecisionQuestion {
    DecisionQuestion {
        name: "example.question.is_spam".into(),
        version: 1,
        text: "Is this message unwanted?".into(),
        class: DecisionClass::Triage,
        contract,
        accept_type: false,
    }
}

fn pin(rung: Rung) -> ProviderPin {
    ProviderPin { rung, model: format!("stand-in-model-{rung:?}"), version: "1".into() }
}

fn answer(rung: Rung, answer: DecisionAnswer, chance: u16) -> RungAnswer {
    RungAnswer { answer, chance_permille: Some(chance), pin: pin(rung), think_more_permille: None, ask_up_permille: None }
}

fn said(rung: Rung, choice: DecisionAnswer, chance: u16) -> Read {
    Read::Answer(answer(rung, choice, chance))
}

/// Rungs that answer from a script, in the order they are read; every rung of `seated` takes the question.
struct Script {
    seated: Vec<Rung>,
    reads: VecDeque<Read>,
    asked: Vec<Rung>,
    spent_after: usize,
}

impl Reader for Script {
    fn takes(&self, rung: Rung, _: &DecisionQuestion) -> bool {
        self.seated.contains(&rung)
    }
    fn read(&mut self, rung: Rung, _: &DecisionQuestion) -> Read {
        self.asked.push(rung);
        self.reads.pop_front().expect("a scripted read")
    }
    fn may_start(&self) -> bool {
        self.asked.len() < self.spent_after
    }
}

fn policy() -> Policy {
    Policy { one_way: false, ..crate::sureness::default_policy() }
}

const LIST: [Rung; 5] = [Rung::Rule, Rung::Head, Rung::DecisionWire, Rung::LabelRead, Rung::Large];

fn script(seated: &[Rung], reads: Vec<Read>) -> Script {
    Script { seated: seated.to_vec(), reads: reads.into(), asked: Vec::new(), spent_after: usize::MAX }
}

#[test]
fn the_declaration_names_only_the_keys_something_reads_and_marks_none_risky() {
    let d = declaration();
    let declared: Vec<&str> = d.keys.iter().map(|k| k.name.as_str()).collect();
    assert_eq!(
        declared,
        [
            keys::RUNGS.as_str(),
            keys::HEAD.as_str(),
            keys::FIT_EVERY.as_str(),
            keys::FIT_USE.as_str(),
            keys::SIDE_ASK_UP_PERMILLE.as_str()
        ]
    );
    assert!(d.keys.iter().all(|k| k.set_by == core_pack_api::decls::setting::SetBy::Normal));
    let policy = policy();
    assert_eq!((policy.band_enforced, policy.more_thought_permille, policy.ask_up_permille), (false, 277, 900));
    assert!(matches!(&d.kinds[..], [fit] if matches!(fit.travel, core_pack_api::rows::store::Travel::StaysOnOneMachine { .. })));
    let run = d.verbs.iter().find(|v| v.name == verbs::FIT_RUN).expect("the job's verb");
    let reversible = core_pack_api::Access::Write { class: core_pack_api::decls::checkin::classes::REVERSIBLE_WORK, undo: core_pack_api::Undo::Unstated };
    assert_eq!(run.access, reversible);
    assert!(run.money.is_none(), "no verb of this pack declares money");
}

#[test]
fn judge_fit_use_setting_is_declared_and_toggles_fit_application() {
    use core_gate::core_body::part_a::setting::READ;
    use core_pack_api::decls::setting::{CompareRule, PlaceKind, Value, ValueInForce};
    use core_pack_api::rows::scope::Place;
    use proofs_host::models::call_of_a_person;
    use proofs_host::{Build, Vault};

    let judge = crate::body();
    let d = judge.declaration();
    let key = d.keys.iter().find(|k| k.name == keys::FIT_USE).expect("declared fit switch");
    assert_eq!(key.default, Value::Bool(false));
    assert_eq!(key.strictest, Value::Bool(false));
    assert_eq!(key.rule, CompareRule::FalseIsStricter);
    assert_eq!(key.places, [PlaceKind::Vault, PlaceKind::Project, PlaceKind::Machine]);
    let mut vault = Vault::open(Build::default().with_pack(d.clone(), judge.clone()));
    vault.install(d);
    let place = Place::whole_world(Id::of(T, &[b"home"]));

    let raw = 900;
    let yes = labelled(1, true, raw);
    let no = labelled(2, false, raw);
    let row = fit::fit_group(fit::key_of(&yes), &[(&yes, true), (&no, true)], Moment(5)).unwrap();
    let fitted = fit::apply_permille(&row.knots, raw);
    assert_ne!(fitted, raw);
    for (set, expected) in [(None, raw), (Some(true), fitted), (Some(false), raw)] {
        if let Some(enabled) = set {
            vault.put_setting(keys::FIT_USE, Value::Bool(enabled));
        }
        let current: ValueInForce = vault.owner(READ, &keys::FIT_USE, place);
        assert_eq!(current.value, Value::Bool(set.unwrap_or(false)));
        let cx = call_of_a_person(place, vault.now(), [(current.key, current.value)].into());
        assert_eq!(judge.chance_in_use(&cx, Some(&row), raw), expected, "set: {set:?}");
    }
}

#[test]
fn a_question_that_is_not_valid_or_is_provenance_is_refused_before_any_rung() {
    let q = question(AnswerContract::Noul);
    assert_eq!(q.validate(16_384), Ok(()));
    assert_eq!(DecisionQuestion { class: DecisionClass::Provenance, ..q.clone() }.validate(16_384), Err(Invalid::ProvenanceNotModelDecided));
    assert_eq!(DecisionQuestion { version: 0, ..q.clone() }.validate(16_384), Err(Invalid::Question));
    assert_eq!(DecisionQuestion { text: "  ".into(), ..q.clone() }.validate(16_384), Err(Invalid::Question));
    assert_eq!(q.validate(4), Err(Invalid::Question), "the text bound is the Setting's");
    let choice = |options: Vec<String>| AnswerContract::Choice { options }.validate();
    assert_eq!(choice(vec![]), Err(Invalid::ChoiceOptions));
    assert_eq!(choice(vec!["a".into(), "a".into()]), Err(Invalid::ChoiceOptions));
    assert_eq!(choice(vec!["x".repeat(OPTION_MAX_BYTES + 1)]), Err(Invalid::ChoiceOptions));
    assert_eq!(AnswerContract::Score { min: 1.0, max: 1.0 }.validate(), Err(Invalid::ScoreRange));
    assert!(!AnswerContract::Score { min: 0.0, max: 1.0 }.accepts(&DecisionAnswer::Score(f64::NAN)));
    assert!(!AnswerContract::Box.accepts(&DecisionAnswer::Box(Some(ImageBox { top: 0.5, bottom: 0.5, left: 0.0, right: 1.0 }))), "a box has area");
    assert_eq!(AnswerContract::Point.absent(), Some(DecisionAnswer::Point(None)));
}

#[test]
fn an_answer_inside_the_band_stands_in_shadow_mode_and_no_stronger_rung_is_read() {
    let reads = vec![said(Rung::DecisionWire, DecisionAnswer::Noul(true), 500), said(Rung::Large, DecisionAnswer::Noul(false), 400)];
    let mut s = script(&[Rung::DecisionWire, Rung::Large], reads);
    let w = walk(&LIST, &question(AnswerContract::Noul), &policy(), &mut s);
    assert_eq!(s.asked, vec![Rung::DecisionWire], "shadow mode: no second paid read for an answer inside the band");
    assert_eq!((w.answer, w.answered, w.reasoning), (DecisionAnswer::Noul(true), Some(Rung::DecisionWire), Reasoning::NotNeeded));
    assert!(w.in_band, "the band is still measured and noted");
}

#[test]
fn a_rungs_error_with_time_left_ends_the_walk_as_refused_and_no_rung_above_is_read() {
    fails_walk(&noul_q(), Rung::DecisionWire, Read::Errored { pin: Some(pin(Rung::DecisionWire)) });
    // A first answer that stepped up does not stand when the stronger rung fails: the old call failed whole.
    let first = Read::Answer(RungAnswer { think_more_permille: Some(300), ..answer(Rung::Head, DecisionAnswer::Noul(true), 950) });
    let mut s = script(&[Rung::Head, Rung::Large], vec![first, Read::Errored { pin: None }]);
    let w = walk(&LIST, &question(AnswerContract::Noul), &policy(), &mut s);
    assert_eq!((w.answer, w.abstained), (DecisionAnswer::Abstain, Some(AbstainWhy::RungRefused)));
}

fn fails_walk(question: &DecisionQuestion, rung: Rung, failure: Read) {
    let Read::Errored { pin: Some(provider) } = &failure else { panic!("{rung:?}: {failure:?}") };
    assert_eq!(provider.rung, rung);
    let above = if rung == Rung::Large { Rung::LabelRead } else { Rung::Large };
    let list = [rung, above];
    for (spent_after, why, stop) in [
        (2, AbstainWhy::RungRefused, StopCause::ProviderFailure),
        (1, AbstainWhy::Late, StopCause::Deadline),
    ] {
        let mut reader = Script { spent_after, ..script(&list, vec![failure.clone()]) };
        let result = walk(&list, question, &policy(), &mut reader);
        assert_eq!(reader.asked, [rung]);
        assert_eq!(result.pins, [provider.clone()]);
        assert_eq!((result.answer, result.abstained, result.stop), (DecisionAnswer::Abstain, Some(why), stop));
    }
}

#[test]
fn a_malformed_label_read_and_a_rule_row_that_is_not_valid_are_failed_reads_not_abstentions() {
    let q = question(AnswerContract::Choice { options: options(2) });
    let read = label_read(&q, &[(0, 0.5), (1, 0.4)]);
    assert!(matches!(&read, Read::Errored { pin: Some(pin) } if pin.rung == Rung::LabelRead), "{read:?}");
    fails_walk(&q, Rung::LabelRead, read);
    let noul = question(AnswerContract::Noul);
    let about = Id::of(T, &[b"input"]);
    let row = |answer: DecisionAnswer, chance: u16| RuleRow { question: noul.name.clone(), version: noul.version, about, answer, chance_permille: chance, revision: 3, revoked: false };
    assert!(matches!(read_rules(&[row(DecisionAnswer::Noul(true), 900)], &noul, about), Read::Answer(a) if a.chance_permille == Some(900)));
    for bad in [row(DecisionAnswer::Choice("no such option".into()), 900), row(DecisionAnswer::Noul(true), 1001)] {
        assert!(matches!(read_rules(&[bad], &noul, about), Read::Errored { pin: Some(pin) } if pin.version == "3"));
    }
    let unknown = read_rules(&[], &noul, about);
    assert!(matches!(unknown, Read::Answer(a) if a.answer == DecisionAnswer::Abstain), "a question it does not know still abstains");
}

fn options(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("option-{i}")).collect()
}

#[test]
fn a_hundred_options_at_a_bound_of_sixty_four_run_as_a_tournament_with_every_read_pinned() {
    let q = question(AnswerContract::Choice { options: options(100) });
    assert!(chunks(&q, 64, 2));
    assert_eq!(round_sizes(100, 64), (2, 50));
    let mut reads = 0;
    let mut pins = Vec::new();
    let mut read = |q: &DecisionQuestion| {
        reads += 1;
        let AnswerContract::Choice { options } = &q.contract else { unreachable!() };
        assert!(options.len() <= 64, "no read takes more than the bound");
        said(Rung::Large, DecisionAnswer::Choice(options.last().unwrap().clone()), 700)
    };
    let r = tournament(&q, 64, &|| true, &mut read, &mut pins);
    assert_eq!(reads, 3, "two chunks and a final");
    assert_eq!(pins.len(), 3);
    assert!(matches!(r, Read::Answer(a) if a.answer == DecisionAnswer::Choice("option-99".into())));
}

#[test]
fn a_chunk_that_abstains_sends_no_winner_and_a_bound_under_the_chunk_minimum_does_not_take_the_question() {
    let q = question(AnswerContract::Choice { options: options(10) });
    assert!(!chunks(&q, 1, 2));
    // Old `MIN_TOURNAMENT_CHUNK_OPTIONS`: a chunk minimum set below two is held at two, so a round of chunks of one
    // option, which never narrows the field, cannot start.
    assert!(!chunks(&q, 1, 1) && !chunks(&q, 1, 0) && chunks(&q, 2, 1));
    let mut n = 0;
    let mut read = |q: &DecisionQuestion| {
        n += 1;
        let AnswerContract::Choice { options } = &q.contract else { unreachable!() };
        if options.contains(&"option-0".to_string()) {
            said(Rung::Large, DecisionAnswer::Abstain, 0)
        } else {
            said(Rung::Large, DecisionAnswer::Choice(options[0].clone()), 600)
        }
    };
    let r = tournament(&q, 5, &|| true, &mut read, &mut Vec::new());
    assert!(matches!(r, Read::Answer(a) if a.answer == DecisionAnswer::Choice("option-5".into())), "the one winner stands");
}

fn served() -> ServedBy {
    ServedBy { offer: "stand-in-offer".into(), model: "stand-in-model".into(), locality: Locality::OnDevice, passed_over: vec![], cost: None, attempt: Id::of(T, &[b"attempt"]), model_answered: None }
}

#[test]
fn a_score_read_names_the_model_that_served_and_a_token_cap_is_no_answer() {
    let q = question(AnswerContract::Choice { options: options(3) });
    let a = scored(&[(0, 0.2), (2, 0.7), (9, 0.99)]);
    let Read::Answer(r) = read_scores(&q, &[], 256, DecisionBand::default(), Rung::DecisionWire, &a) else { panic!("an answer") };
    assert_eq!((r.answer, r.chance_permille, r.pin.model.as_str()), (DecisionAnswer::Choice("option-2".into()), Some(700), "stand-in-model"));
    let capped = CallAnswered { finish: Finish::Length, ..a };
    assert!(matches!(read_scores(&q, &[], 256, DecisionBand::default(), Rung::DecisionWire, &capped), Read::TokenCap { .. }));
}

#[test]
fn the_rule_rung_answers_by_name_version_and_input_and_abstains_on_one_it_does_not_know() {
    let about = Id::of(T, &[b"the frozen input"]);
    let row = |revision, revoked| RuleRow { question: "example.question.is_spam".into(), version: 1, about, answer: DecisionAnswer::Noul(false), chance_permille: 990, revision, revoked };
    let abstains = |r: Read| matches!(r, Read::Answer(a) if a.answer == DecisionAnswer::Abstain);
    let q = question(AnswerContract::Noul);
    let rules = vec![row(2, false), row(3, false)];
    assert!(matches!(read_rules(&rules, &q, about), Read::Answer(a) if a.answer == DecisionAnswer::Noul(false) && a.pin.version == "3"));
    assert!(abstains(read_rules(&rules, &DecisionQuestion { version: 2, ..q.clone() }, about)), "another version is another question");
    assert!(abstains(read_rules(&rules, &q, Id::of(T, &[b"another input"]))), "another input has no rule");
    assert!(abstains(read_rules(&[row(2, false), row(3, true)], &q, about)), "the latest revision revoked stops it answering");
}

#[test]
fn a_label_read_is_a_distribution_its_first_label_wins_a_tie_and_a_level_stands_for_its_place() {
    let yes_no = [crate::rung_read::YES.to_string()];
    assert_eq!(read_distribution(&AnswerContract::Noul, &yes_no, &[1.0], false).map(|r| r.0), Some(DecisionAnswer::Noul(true)));
    let two = options(2);
    let tied = read_distribution(&AnswerContract::Choice { options: two.clone() }, &two, &[0.5, 0.5], false).unwrap();
    assert_eq!(tied.0, DecisionAnswer::Choice("option-0".into()), "the first label wins a tie");
    assert!(read_distribution(&AnswerContract::Choice { options: two.clone() }, &two, &[0.5, 0.4], false).is_none(), "not a distribution");
    assert!(read_distribution(&AnswerContract::Choice { options: two.clone() }, &two, &[1.0], false).is_none(), "not its width");
    let joint = read_distribution(&AnswerContract::Choice { options: two.clone() }, &two, &[0.1, 0.5, 0.3, 0.1], true).unwrap();
    assert_eq!((joint.0, joint.1, joint.2), (DecisionAnswer::Choice("option-0".into()), 600, Some(600)));
    assert_eq!((level_score(1.0, 5.0, 0, 5), level_score(1.0, 5.0, 4, 5), level_score(1.0, 5.0, 2, 5)), (1.0, 5.0, 3.0));
}

fn noul_q() -> DecisionQuestion {
    question(AnswerContract::Noul)
}

fn scored(scores: &[(u32, f32)]) -> CallAnswered {
    let parts = scores.iter().map(|&(index, score)| Part::Score { index, score }).collect();
    CallAnswered { parts, finish: Finish::Stop, usage: None, served: served(), partial: None }
}

fn label_read(q: &DecisionQuestion, scores: &[(u32, f32)]) -> Read {
    read_scores(q, &[], 256, DecisionBand::default(), Rung::LabelRead, &scored(scores))
}

#[test]
fn label_scores_must_cover_each_candidate_once_and_sum_to_one_within_tolerance() {
    let q = question(AnswerContract::Choice { options: options(2) });
    let good = label_read(&q, &[(0, 0.3), (1, 0.7)]);
    let Read::Answer(a) = good else { panic!("a complete distribution") };
    assert_eq!((a.answer, a.chance_permille), (DecisionAnswer::Choice("option-1".into()), Some(700)));
    let provider = served();
    let pin = ProviderPin { rung: Rung::LabelRead, model: provider.model, version: provider.offer };
    for scores in [
        &[(0, 0.25), (1, 0.75), (2, 0.0)][..],
        &[(0, 0.25), (1, 0.75), (0, 0.25)],
        &[(0, 1.0)],
        &[(0, 0.3), (1, 0.70001)],
        &[(0, 0.3), (1, 0.69999)],
    ] {
        assert_eq!(label_read(&q, scores), Read::Errored { pin: Some(pin.clone()) }, "{scores:?}");
    }
}

#[test]
fn a_yes_no_label_read_requests_both_labels_in_order() {
    let rung = Rung::LabelRead;
    let asked = crate::rung_read::score_request(rung, &noul_q(), &[], 256, "{}", rung.name(), None)
        .unwrap();
    let labels: Vec<_> = asked.messages[1..]
        .iter()
        .map(|message| match message.parts.as_slice() {
            [Part::Text { text, .. }] => text.as_str(),
            _ => panic!("one text part per label"),
        })
        .collect();
    assert_eq!(labels, ["yes", "no"]);
}

#[test]
fn a_yes_no_label_read_reports_the_chance_of_yes_and_breaks_ties_in_its_favour() {
    let read = |yes, no| label_read(&noul_q(), &[(1, no), (0, yes)]);
    for (yes, no, answer, chance) in [(0.25, 0.75, false, 250), (0.5, 0.5, true, 500)] {
        let Read::Answer(r) = read(yes, no) else {
            panic!("a complete yes/no distribution");
        };
        assert_eq!(r.answer, DecisionAnswer::Noul(answer));
        assert_eq!(r.chance_permille, Some(chance));
    }
    assert!(matches!(read(0.25, 0.25), Read::Errored { pin: Some(_) }));
}

#[test]
fn a_head_answers_only_a_unique_best_label_outside_the_band() {
    let band = DecisionBand::default();
    let noul = question(AnswerContract::Noul);
    assert_eq!(read_head(&noul, &[0.9, 0.2], band).0, DecisionAnswer::Noul(true));
    assert_eq!(read_head(&noul, &[0.2, 0.9], band).0, DecisionAnswer::Noul(false));
    assert_eq!(read_head(&noul, &[0.5, 0.3], band).0, DecisionAnswer::Abstain, "P(yes) inside the band");
    assert_eq!(read_head(&noul, &[0.7, 0.7], band).0, DecisionAnswer::Abstain, "a tie answers nothing");
    assert_eq!(read_head(&noul, &[0.2, 0.1], band).0, DecisionAnswer::Abstain, "no is best only when it is the best label");
    assert_eq!(read_head(&noul, &[0.9], band), (DecisionAnswer::Abstain, None), "another width is no reading");
    let accept = DecisionQuestion { accept_type: true, ..noul };
    assert_eq!(read_head(&accept, &[0.1, 0.9], band).0, DecisionAnswer::Abstain, "a confident no on an accept-type question needs a second measurement");
    let choice = question(AnswerContract::Choice { options: options(3) });
    assert_eq!(read_head(&choice, &[0.1, 0.8, 0.3], band).0, DecisionAnswer::Choice("option-1".into()));
    // Through `model.score`: the head's two scores, yes then no.
    let both = scored(&[(0, 0.9), (1, 0.2)]);
    assert!(matches!(read_scores(&noul_q(), &[], 256, band, Rung::Head, &both), Read::Answer(a) if a.answer == DecisionAnswer::Noul(true)));
    let one = scored(&[(0, 0.9)]);
    assert!(matches!(read_scores(&noul_q(), &[], 256, band, Rung::Head, &one), Read::Answer(a) if a.answer == DecisionAnswer::Abstain), "a missing score is no reading");
    assert_eq!(read_head(&choice, &[0.1, 0.3, 0.2], band).0, DecisionAnswer::Abstain, "a choice below the band's low end");
}

fn generated(text: &str) -> CallAnswered {
    CallAnswered { parts: vec![Part::Text { text: text.into(), signature: None }], finish: Finish::Stop, usage: None, served: served(), partial: None }
}

#[test]
fn a_generated_reply_answers_its_heaviest_label_at_its_share_and_never_guesses_a_score() {
    use crate::generated::{generate_request, read_generated};
    let noul = question(AnswerContract::Noul);
    let asked = generate_request(&noul, "{}", "judge.rung.large", None, Some("Does this need more thinking?"), None).expect("a request");
    assert!(asked.schema.as_deref().is_some_and(|s| s.contains("think_more")));
    let read = |q: &DecisionQuestion, t: &str| read_generated(q, Rung::Large, &generated(t));
    let answered = |r: Read| match r { Read::Answer(a) => (a.answer, a.chance_permille, a.think_more_permille), other => panic!("{other:?}") };
    assert_eq!(answered(read(&noul, r#"{"q":{"yes":1,"no":1},"think_more":{"q":0.4}}"#)), (DecisionAnswer::Noul(true), Some(500), Some(400)), "a tie reads yes");
    assert_eq!(answered(read(&noul, r#"{"q":{"yes":1,"no":3}}"#)), (DecisionAnswer::Noul(false), Some(250), None), "P(yes) whichever way it reads");
    assert_eq!(answered(read(&noul, r#"{"q":{"yes":-1,"no":0}}"#)).0, DecisionAnswer::Abstain, "no weight abstains");
    let score = question(AnswerContract::Score { min: 0.0, max: 10.0 });
    assert_eq!(answered(read(&score, r#"{"q":{"score":7.5,"probability":0.8}}"#)).0, DecisionAnswer::Score(7.5));
    assert_eq!(answered(read(&score, r#"{"q":{"score":11,"probability":0.8}}"#)).0, DecisionAnswer::Abstain, "out of range is never guessed");
    let capped = CallAnswered { finish: Finish::Length, ..generated("{}") };
    assert!(matches!(read_generated(&noul, Rung::Large, &capped), Read::TokenCap { .. }));
}

#[test]
fn the_generating_rung_asks_the_person_question_last_and_its_chance_of_yes_is_the_ask_up_reading() {
    use crate::generated::{ASK_UP_KEY, generate_request, read_generated};
    let noul = question(AnswerContract::Noul);
    let asked = generate_request(&noul, "{}", "judge.rung.large", None, None, Some("Should a person decide this?")).expect("a request");
    let Part::Text { text, .. } = &asked.messages[0].parts[0] else { panic!("one text turn") };
    let turn: serde_json::Value = serde_json::from_str(text).unwrap();
    assert_eq!(turn["questions"].as_array().map(Vec::len), Some(2));
    assert_eq!((&turn["questions"][0]["id"], &turn["questions"][1]["id"]), (&serde_json::json!("q"), &serde_json::json!(ASK_UP_KEY)), "the person question is last");
    assert!(asked.schema.as_deref().is_some_and(|s| s.contains(ASK_UP_KEY)));
    let without = generate_request(&noul, "{}", "judge.rung.large", None, None, None).expect("a request");
    assert!(without.schema.as_deref().is_some_and(|s| !s.contains(ASK_UP_KEY)), "not asked, not in the reply's schema");
    let reading = |t: &str| match read_generated(&noul, Rung::Large, &generated(t)) { Read::Answer(a) => a.ask_up_permille, other => panic!("{other:?}") };
    assert_eq!(reading(r#"{"q":{"yes":9,"no":1},"ask_up":{"yes":0.95,"no":0.05}}"#), Some(950));
    assert_eq!(reading(r#"{"q":{"yes":9,"no":1}}"#), None, "no reading is not P(yes) = 0");
    assert_eq!(reading(r#"{"q":{"yes":9,"no":1},"ask_up":{"yes":0,"no":0}}"#), None, "no weight is no reading");
    assert_eq!(reading(r#"{"ask_up":{"yes":1,"no":3}}"#), Some(250), "the reading stays a reading when the question itself got no answer");
    // The reading reaches the walk: at `ask_up_permille` (today 900) the answer is an abstention with its reason.
    let read = read_generated(&noul, Rung::Large, &generated(r#"{"q":{"yes":9,"no":1},"ask_up":{"yes":0.95,"no":0.05}}"#));
    let mut s = script(&[Rung::Large], vec![read]);
    let w = walk(&LIST, &noul, &policy(), &mut s);
    assert_eq!((w.answer, w.abstained), (DecisionAnswer::Abstain, Some(AbstainWhy::AskUp)));
}

#[test]
fn a_generated_reply_that_is_not_json_fails_the_rung_as_every_rungs_error_does() {
    use crate::generated::read_generated;
    let noul = question(AnswerContract::Noul);
    let read = read_generated(&noul, Rung::Large, &generated("not json"));
    assert!(matches!(&read, Read::Errored { pin: Some(p) } if p.model == "stand-in-model"));
    fails_walk(&noul, Rung::Large, read);
}

#[test]
fn a_call_answered_in_part_fails_the_rung_never_answers_from_the_scores_given() {
    use crate::generated::read_generated;
    use crate::model_forms::{Failure, FailureClass};
    let failure = Failure { class: FailureClass::Timeout, retry_after_secs: None, resets_at: vec![], spent: None, detail: "one option".into() };
    let choice = question(AnswerContract::Choice { options: options(3) });
    let in_part = CallAnswered { partial: Some(failure.clone()), ..scored(&[(1, 0.9)]) };
    for rung in [Rung::Head, Rung::DecisionWire, Rung::Large, Rung::LabelRead] {
        let read = read_scores(&choice, &[], 256, DecisionBand::default(), rung, &in_part);
        fails_walk(&choice, rung, read);
    }
    let noul = question(AnswerContract::Noul);
    let reply = CallAnswered { partial: Some(failure), ..generated(r#"{"q":{"yes":9,"no":1}}"#) };
    fails_walk(&noul, Rung::Large, read_generated(&noul, Rung::Large, &reply));
}

#[test]
fn a_refused_model_call_fails_the_rung_never_decides() {
    use crate::rung_read::read_call;
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::{AnswerNotAtHand, InnerCall};
    let noul = question(AnswerContract::Noul);
    let read = |call: &InnerCall| read_call(call, |a| read_scores(&noul, &[], 256, DecisionBand::default(), Rung::DecisionWire, a));
    assert_eq!(read(&InnerCall::Held(core_pack_api::HeldAct(Id::of(T, &[b"held"])))), None);
    let refused = InnerCall::Refused(Refusal::new(Name::new("model.no_offer"), "no offer is able"));
    assert_eq!(read(&refused), Some(Read::Errored { pin: None }));
    assert_eq!(read(&InnerCall::DoneNotAtHand(AnswerNotAtHand::Withheld)), Some(Read::Errored { pin: None }));
    assert_eq!(read(&InnerCall::Done(vec![0xff])), Some(Read::Errored { pin: None }), "an answer that does not decode");
    let scored = scored(&[(0, 0.9)]);
    assert!(matches!(read(&InnerCall::Done(postcard::to_allocvec(&scored).unwrap())), Some(Read::Answer(a)) if a.answer == DecisionAnswer::Noul(true)));
}

#[test]
fn a_label_whose_weight_is_missing_or_negative_makes_the_generated_read_abstain_never_count_as_zero() {
    use crate::generated::read_generated;
    let read = |q: &DecisionQuestion, t: &str| match read_generated(q, Rung::Large, &generated(t)) {
        Read::Answer(a) => (a.answer, a.ask_up_permille),
        other => panic!("{other:?}"),
    };
    let noul = question(AnswerContract::Noul);
    assert_eq!(read(&noul, r#"{"q":{"yes":0.2}}"#).0, DecisionAnswer::Abstain, "no weight for no");
    assert_eq!(read(&noul, r#"{"q":{"yes":0.2,"no":-0.1}}"#).0, DecisionAnswer::Abstain, "a negative weight");
    assert_eq!(read(&noul, r#"{"q":{"yes":0.2,"no":"0.8"}}"#).0, DecisionAnswer::Abstain, "a weight that is not a number");
    let choice = question(AnswerContract::Choice { options: options(3) });
    assert_eq!(read(&choice, r#"{"q":{"option-0":0.1,"option-1":0.9}}"#).0, DecisionAnswer::Abstain, "one option of three has no weight");
    assert_eq!(read(&choice, r#"{"q":{"option-0":0.1,"option-1":0.9,"option-2":0}}"#).0, DecisionAnswer::Choice("option-1".into()), "0 is a weight");
    let ask_up = |t: &str| read(&noul, t).1;
    assert_eq!(ask_up(r#"{"q":{"yes":9,"no":1},"ask_up":{"yes":0.01}}"#), None, "only yes weighed");
    assert_eq!(ask_up(r#"{"q":{"yes":9,"no":1},"ask_up":{"no":1}}"#), None, "only no weighed");
    assert_eq!(ask_up(r#"{"q":{"yes":9,"no":1},"ask_up":{"yes":0.01,"no":-1}}"#), None, "a negative weight");
    assert_eq!(ask_up(r#"{"q":{"yes":9,"no":1},"ask_up":{"yes":0,"no":1}}"#), Some(0), "a weight of 0 for yes is a reading of 0");
}

#[test]
fn the_requests_to_the_hub_are_made_and_the_able_offer_is_read_from_its_whole_answer() {
    use crate::model_forms::{CooldownWhy, OfferAble, OffersShown, PaidBy, PassedOver, Unable};
    use forms_model_call::{OfferRoute, OffersShownOnRoutes, OffersWithContexts};
    let (noul, role) = (question(AnswerContract::Noul), "judge.rung.large");
    let deadline = Some(Moment(300));
    let score = crate::rung_read::score_request(Rung::Large, &noul, &[], 256, "{}", role, deadline);
    assert!(score.is_some(), "a request of model.score");
    let (more, person) = (Some("more?"), Some("a person?"));
    let generate = crate::generated::generate_request(&noul, "{}", role, deadline, more, person);
    assert!(generate.is_some(), "a request of model.generate");
    let able = OfferAble {
        offer: "plan".into(),
        model: "m".into(),
        provider: "p".into(),
        locality: Locality::OwnServer,
        paid: PaidBy::Plan,
    };
    let passed_over = |offer: &str, why: Unable| PassedOver {
        offer: offer.into(),
        why,
    };
    let resting = Unable::Cooling {
        until: Moment(9),
        why: CooldownWhy::Recovered,
    };
    let shown = OffersShown {
        role: role.into(),
        able: vec![able.clone()],
        unable: vec![
            passed_over("paid", Unable::PaidNotCarried),
            passed_over("kept", Unable::AnswerKept),
            passed_over("rest", resting),
            passed_over("outside", Unable::OutsideAgent),
        ],
    };
    let route = OfferRoute {
        offer: "plan".into(),
        route_name: "plan".into(),
        host: None,
    };
    let answer = OffersWithContexts {
        offers: OffersShownOnRoutes {
            offers: shown,
            routes: vec![route],
        },
        contexts: vec![100_000],
    };
    assert_eq!(
        crate::model_forms::able_offers(&postcard::to_allocvec(&answer).unwrap()),
        Some(vec![able]),
        "judge.rungs reads this rung as seated"
    );
}

fn labelled(i: u32, label: bool, chance: u16) -> LabelledAnswer {
    LabelledAnswer {
        question: "example.question.is_spam".into(),
        version: 1,
        answer: Id::of(T, &[b"answer", &i.to_le_bytes()]),
        fact: Id::of(T, &[b"fact", &i.to_le_bytes()]),
        label,
        weight_permille: 1000,
        chance_permille: chance,
        route: AnswerRoute::Direct { rung: Rung::DecisionWire },
        model: Id::of(T, &[b"model"]),
        policy: 1,
        yes_no: Some(true),
    }
}

/// An "enough" somebody hands the rule; the job itself hands in the structural floor (`fit::MIN_FIT_PAIRS`).
const FIT_PAIRS_ENOUGH: usize = 50;

/// The job's own number: a group far under the old bar of 50 is fitted, and the fit says how many pairs it rests on.
#[test]
fn a_group_of_a_dozen_labelled_answers_is_fitted_by_the_structural_floor() {
    let dozen: Vec<_> = (0..12u32)
        .map(|i| labelled(i, i % 3 != 0, (i * 80) as u16))
        .collect();
    let rows = fit::fit_all(&dozen, fit::MIN_FIT_PAIRS, Moment(5));
    assert_eq!(
        rows.iter()
            .map(|row| row.fit_pairs + row.check_pairs)
            .sum::<u32>(),
        12
    );
}

#[test]
fn only_contributing_pairs_count_towards_the_fit_floor_and_the_reported_count() {
    let low = labelled(0, false, 100);
    let high = labelled(1, true, 900);
    let weightless = LabelledAnswer {
        weight_permille: 0,
        ..labelled(2, false, 500)
    };
    let fit = |members: &[(&LabelledAnswer, bool)]| {
        fit::fit_group(fit::key_of(&low), members, Moment(5))
    };
    assert!(fit(&[(&low, true), (&weightless, true)]).is_none());
    let both = fit(&[(&low, true), (&high, true)]).unwrap();
    let mixed = fit(&[(&low, true), (&weightless, true), (&high, true)]).unwrap();
    assert_eq!(mixed.fit_pairs, 2);
    assert_eq!(mixed.knots, both.knots);
}

#[test]
fn a_fit_needs_enough_labelled_answers_and_keeps_no_id_of_them() {
    let few: Vec<_> = (0..FIT_PAIRS_ENOUGH as u32 - 1).map(|i| labelled(i, i % 2 == 0, (i * 20) as u16)).collect();
    assert!(fit::fit_all(&few, FIT_PAIRS_ENOUGH, Moment(5)).is_empty());
    let enough: Vec<_> = (0..200u32).map(|i| labelled(i, i % 3 != 0, (i * 5) as u16)).collect();
    let rows = fit::fit_all(&enough, FIT_PAIRS_ENOUGH, Moment(5));
    assert_eq!(rows.len(), 1);
    let bytes = postcard::to_allocvec(&rows[0]).unwrap();
    for pair in &enough {
        for id in [pair.answer, pair.fact] {
            assert!(!bytes.windows(32).any(|w| w == id.as_bytes()), "a fit row keeps no key of a labelled row");
        }
    }
}

/// "Enough" is counted for the group that is fitted (one question, version, route, model, policy): a thin route
/// beside a full one of the same question gets no map (old `route_calibration.rs` fits each route group on its own).
#[test]
fn enough_labelled_answers_is_counted_for_the_group_that_is_fitted_not_for_the_question() {
    let thin_route = AnswerRoute::SteppedUp { rung: Rung::Large };
    let mut pairs: Vec<_> = (0..200u32).map(|i| labelled(i, i % 3 != 0, (i * 5) as u16)).collect();
    // Twelve pairs of a second route: under "enough", though more than the two a fit half needs.
    pairs.extend((200..212u32).map(|i| LabelledAnswer { route: thin_route, ..labelled(i, i % 2 == 0, (i * 4) as u16) }));
    let rows = fit::fit_all(&pairs, FIT_PAIRS_ENOUGH, Moment(5));
    let routes: Vec<AnswerRoute> = rows.iter().map(|r| r.key.route).collect();
    assert_eq!(routes, vec![AnswerRoute::Direct { rung: Rung::DecisionWire }], "the thin route is not fitted");
    // And a question whose pairs are enough only when its routes are added together fits nothing.
    let split: Vec<_> = (0..60u32).map(|i| LabelledAnswer { route: if i % 2 == 0 { thin_route } else { AnswerRoute::Rule }, ..labelled(i, i % 3 == 0, (i * 16) as u16) }).collect();
    assert!(fit::fit_all(&split, FIT_PAIRS_ENOUGH, Moment(5)).is_empty());
}

#[test]
fn joining_two_cases_uses_the_least_row_even_when_the_bridge_arrives_last() {
    let mut seen = [false; 2];
    for i in 0..32 {
        let a = labelled(2 * i, true, 780);
        let b = labelled(2 * i + 1, false, 270);
        let question = &a.question;
        let side = |rows: &[LabelledAnswer]| fit::fit_sides(question, rows);
        let left = side(std::slice::from_ref(&a))[0];
        let right = side(std::slice::from_ref(&b))[0];
        assert_eq!(side(&[a.clone(), b.clone()]), [left, right]);
        seen[left as usize] = true;
        let expected = if a.answer.min(a.fact) < b.answer.min(b.fact) { left } else { right };
        let bridge = LabelledAnswer {
            answer: b.answer,
            fact: a.fact,
            route: AnswerRoute::Rule,
            ..labelled(100 + i, true, 500)
        };
        let mut chain = [a.clone(), b, bridge];
        for _ in 0..3 {
            assert_eq!(side(&chain), [expected; 3], "case {i}");
            chain.rotate_left(1);
        }
    }
    assert_eq!(seen, [true, true]);
}

#[test]
fn the_walk_distinguishes_a_capped_read_a_late_reply_and_an_empty_ladder() {
    use Rung::{DecisionWire, Head, Large};
    let question = question(AnswerContract::Noul);
    let list = [Head, DecisionWire, Large];
    let cap = Read::TokenCap { pin: pin(Head) };
    let late = Read::Cut { pin: Some(pin(Head)) };
    let answer = said(DecisionWire, DecisionAnswer::Noul(false), 70);
    let mut stepped = said(Head, DecisionAnswer::Noul(true), 900);
    if let Read::Answer(ref mut a) = stepped {
        a.think_more_permille = Some(policy().more_thought_permille);
    }
    for first in [cap.clone(), stepped] {
        let mut reader = script(&list, vec![first, answer.clone()]);
        let result = walk(&list, &question, &policy(), &mut reader);
        assert_eq!(reader.asked, [Head, DecisionWire]);
        assert_eq!(result.pins, [pin(Head), pin(DecisionWire)]);
        assert_eq!(result.answer, DecisionAnswer::Noul(false));
        assert_eq!(result.answered, Some(DecisionWire));
    }
    for (read, why, stop) in [
        (cap, AbstainWhy::RungRefused, StopCause::TokenCap),
        (late, AbstainWhy::Late, StopCause::Deadline),
    ] {
        let result = walk(&list, &question, &policy(), &mut script(&[Head], vec![read]));
        assert_eq!(result.answer, DecisionAnswer::Abstain);
        assert_eq!((result.abstained, result.stop), (Some(why), stop));
        assert_eq!(result.pins, [pin(Head)]);
    }
    let result = walk(&list, &question, &policy(), &mut script(&[], vec![]));
    assert_eq!(result.abstained, Some(AbstainWhy::NoRungFits));
    assert!(result.pins.is_empty());
}

fn points() -> impl Strategy<Value = Vec<Point>> {
    prop::collection::vec((0u16..=1000, any::<bool>(), 0u16..=1000), 0..60)
        .prop_map(|v| v.into_iter().map(|(p, l, w)| (f64::from(p) / 1000.0, l, f64::from(w) / 1000.0)).collect())
}

#[test]
fn a_note_is_the_templates_when_its_budget_does_not_fit_or_the_model_writes_nothing() {
    let template = || "the template's words".to_string();
    assert_eq!(note(template(), 2_999, 3_000, |_| Some("a model's note".into())), "the template's words");
    assert_eq!(note(template(), 3_000, 3_000, |_| Some("a model's note".into())), "a model's note");
    assert_eq!(note(template(), 9_000, 3_000, |_| Some("  ".into())), "the template's words");
    assert_eq!(note(template(), 9_000, 3_000, |_| None), "the template's words");
}

fn a_read() -> impl Strategy<Value = Read> {
    prop_oneof![
        4 => (any::<bool>(), 0u16..=1000, prop::option::of(0u16..=1000), prop::option::of(0u16..=1000)).prop_map(|(yes, p, think, ask)| {
            Read::Answer(RungAnswer { answer: DecisionAnswer::Noul(yes), chance_permille: Some(p), pin: pin(Rung::Large), think_more_permille: think, ask_up_permille: ask })
        }),
        2 => Just(said(Rung::Large, DecisionAnswer::Abstain, 0)),
        1 => Just(Read::TokenCap { pin: pin(Rung::Large) }),
        1 => Just(Read::Cut { pin: Some(pin(Rung::Large)) }),
        1 => Just(Read::Errored { pin: Some(pin(Rung::Large)) }),
        1 => Just(Read::NotStarted),
    ]
}

proptest! {
    #[test]
    fn unseated_rungs_after_the_last_taking_rung_cannot_change_the_walk(
        p in 0u16..=1000,
        suffix in prop::sample::subsequence(LIST[2..].to_vec(), 1..=3),
    ) {
        let policy = policy();
        let mut list = vec![Rung::Head];
        list.extend(suffix);
        for think_more_permille in [None, Some(policy.more_thought_permille)] {
            let mut first = answer(Rung::Head, DecisionAnswer::Noul(p >= 500), p);
            first.think_more_permille = think_more_permille;
            let read = Read::Answer(first);
            let run = |rungs: &[Rung]| {
                let mut reader = script(&[Rung::Head], vec![read.clone()]);
                walk(rungs, &noul_q(), &policy, &mut reader)
            };
            let last = run(&[Rung::Head]);
            if think_more_permille.is_some() {
                prop_assert_eq!(last.abstained, Some(AbstainWhy::NoRungFits));
                prop_assert_eq!(last.reasoning, Reasoning::Skipped(ReasoningCause::PairedHigh));
            } else {
                prop_assert_eq!(last.answered, Some(Rung::Head));
            }
            prop_assert_eq!(run(&list), last);
        }
    }

    #[test]
    fn the_walk_steps_up_once_in_order_and_never_takes_a_cut_one_way_answer(
        seated in prop::sample::subsequence(LIST.to_vec(), 0..=5),
        reads in prop::collection::vec(a_read(), 0..6),
        one_way in any::<bool>(),
        band_enforced in any::<bool>(),
        spent_after in 0usize..=6,
    ) {
        let mut s = Script { spent_after, ..script(&seated, reads.clone()) };
        // A script that runs dry answers an abstention.
        s.reads.extend(std::iter::repeat_n(said(Rung::Large, DecisionAnswer::Abstain, 0), 6));
        let w = walk(&LIST, &question(AnswerContract::Noul), &Policy { one_way, band_enforced, ..policy() }, &mut s);
        prop_assert!(s.asked.len() <= spent_after);
        let at: Vec<usize> = s.asked.iter().map(|r| LIST.iter().position(|l| l == r).unwrap()).collect();
        prop_assert!(at.windows(2).all(|p| p[0] < p[1]), "in order, each once: {:?}", s.asked);
        prop_assert!(s.asked.iter().all(|r| seated.contains(r)), "only seated rungs are read");
        let given = &reads[..s.asked.len().min(reads.len())];
        let real: Vec<&RungAnswer> = given.iter().filter_map(|r| match r { Read::Answer(a) if a.answer != DecisionAnswer::Abstain => Some(a), _ => None }).collect();
        prop_assert!(real.len() <= 2, "one step up at most: {} real answers", real.len());
        if w.stop == StopCause::Deadline && one_way {
            prop_assert_eq!(&w.answer, &DecisionAnswer::Abstain);
        }
        if w.answer != DecisionAnswer::Abstain {
            prop_assert!(question(AnswerContract::Noul).contract.accepts(&w.answer));
            prop_assert_eq!(Some(&w.answer), real.last().map(|a| &a.answer));
        }
        if real.iter().any(|a| a.ask_up_permille.is_some_and(|p| p >= 900)) {
            prop_assert_eq!(w.abstained, Some(AbstainWhy::AskUp));
        }
        // A failure is the last read of the walk: with time left it ends the call, with none it is the cut.
        if let Some(at) = given.iter().position(|r| matches!(r, Read::Errored { .. })) {
            prop_assert_eq!(at + 1, given.len(), "no rung is read after a failure");
            prop_assert_eq!(&w.answer, &DecisionAnswer::Abstain);
            prop_assert_eq!(w.abstained, Some(if given.len() < spent_after { AbstainWhy::RungRefused } else { AbstainWhy::Late }));
        }
        // In shadow mode a first answer with no side reading at its threshold is never stepped past.
        if !band_enforced && real.len() == 2 {
            prop_assert!(real[0].think_more_permille.is_some_and(|p| p >= 277), "shadow mode steps up on the side reading only");
        }
    }

    /// CHOICE[fit-shadow]: scores do not change until `judge.fit.use` is true.
    #[test]
    fn a_fit_changes_no_chance_until_its_use_is_switched_on(raw in 0u16..=1000, seed in 0u32..50) {
        let pairs: Vec<_> = (0..120u32).map(|i| labelled(i + seed, (i * 7 + seed) % 3 != 0, ((i * 9) % 1001) as u16)).collect();
        let rows = fit::fit_all(&pairs, FIT_PAIRS_ENOUGH, Moment(5));
        let row = rows.first().expect("120 pairs of one group are enough");
        prop_assert_eq!(fit::chance_in_use(false, Some(row), raw), raw);
        // Switched on: exactly the row's map at the raw chance, and with no row the raw chance.
        prop_assert_eq!(fit::chance_in_use(true, Some(row), raw), fit::apply_permille(&row.knots, raw));
        prop_assert_eq!(fit::chance_in_use(true, None, raw), raw);
    }

    #[test]
    fn a_fit_switched_on_moves_an_overconfident_chance(extra in 0u32..3) {
        let pairs: Vec<_> = (0..(160 + extra)).map(|i| labelled(i, i % 4 == 0, 900)).collect();
        let rows = fit::fit_all(&pairs, FIT_PAIRS_ENOUGH, Moment(5));
        let row = rows.first().expect("one group, enough pairs");
        let used = fit::chance_in_use(true, Some(row), 900);
        prop_assert!((150..=350).contains(&used), "one label in four holds: {used}");
        prop_assert_eq!(fit::chance_in_use(false, Some(row), 900), 900);
    }

    #[test]
    fn the_isotonic_map_does_not_decrease_and_stays_a_chance(points in points()) {
        let knots = fit::isotonic(&points);
        for pair in knots.windows(2) {
            prop_assert!(pair[0].raw < pair[1].raw);
            prop_assert!(pair[0].fitted <= pair[1].fitted);
        }
        for k in &knots {
            prop_assert!((0.0..=1.0).contains(&k.fitted));
        }
        let mut last = -1.0;
        for raw in 0..=20 {
            let f = fit::apply(&knots, f64::from(raw) / 20.0);
            prop_assert!(f >= last);
            last = f;
        }
    }

    #[test]
    fn the_isotonic_map_does_not_hang_on_the_order_points_are_read_in(points in points()) {
        let forward = fit::isotonic(&points);
        let reversed: Vec<_> = points.into_iter().rev().collect();
        prop_assert_eq!(forward, fit::isotonic(&reversed));
    }

    #[test]
    fn a_state_over_its_size_is_cut_to_fit_not_refused(items in 0usize..40, text in 0usize..4000, budget in 64usize..2000) {
        let build = |kept: usize, cut: Option<usize>| vec![0u8; kept * 50 + cut.unwrap_or(text)];
        let (state, cut) = fit_reserve_state(items, text, budget, build);
        if build(items.min(1), Some(0)).len() <= budget {
            prop_assert!(state.len() <= budget);
        }
        if let Some(c) = cut {
            prop_assert!(c.kept <= c.of);
            prop_assert!(c.kept >= (items.min(1)) as u64);
        }
    }

    #[test]
    fn a_text_is_cut_on_a_character_boundary(text in "\\PC{0,40}", at in 0usize..200) {
        let cut = cut_text(&text, Some(at));
        prop_assert!(cut.len() <= at);
        prop_assert!(text.starts_with(cut));
    }

    #[test]
    fn a_tournament_answers_one_of_its_options(n in 2usize..300, bound in 2usize..80, pick in any::<u32>()) {
        let q = question(AnswerContract::Choice { options: options(n) });
        let mut read = |q: &DecisionQuestion| {
            let AnswerContract::Choice { options } = &q.contract else { unreachable!() };
            said(Rung::Large, DecisionAnswer::Choice(options[pick as usize % options.len()].clone()), 600)
        };
        let r = tournament(&q, bound, &|| true, &mut read, &mut Vec::new());
        let Read::Answer(a) = r else { panic!("an answer") };
        prop_assert!(q.contract.accepts(&a.answer));
    }
}

#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.3.0 629fc5db0efc1a3f635bb180808dd4bb67f4502d30cf0cbbbc74dd563c9ccba6");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
