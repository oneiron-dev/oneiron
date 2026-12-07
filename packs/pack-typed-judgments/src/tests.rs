//! The pure parts and the declaration. Each ported rule of an old file is a case here; the numbered fix comments of
//! the old files are properties.

use crate::declaration::{FIT_PAIRS_ENOUGH, declaration};
use crate::fit::{self, Point};
use crate::forms::{AnswerRoute, LabelledAnswer};
use crate::model_forms::{CallAnswered, Finish, Locality, Part, ServedBy};
use crate::rung_read::{RuleRow, level_score, read_head, read_distribution, read_rules, read_scores};
use crate::state::{cut_text, fit_reserve_state};
use crate::tournament::{chunks, round_sizes, tournament};
use crate::values::*;
use crate::walk::{AbstainWhy, Clock, Policy, Read, Reader, RungAnswer, walk};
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

fn said(rung: Rung, answer: DecisionAnswer, chance: u16) -> Read {
    Read::Answer(RungAnswer { answer, chance_permille: Some(chance), pin: pin(rung), think_more_permille: None, ask_up_permille: None })
}

/// Rungs that answer from a script, in the order they are read; every rung of `seated` takes the question.
struct Script {
    seated: Vec<Rung>,
    reads: VecDeque<Read>,
    asked: Vec<Rung>,
    time_left: bool,
    /// The work time is spent once this many reads went out.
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
        self.time_left && self.asked.len() < self.spent_after
    }
}

fn policy() -> Policy {
    // Today's policy: the band in shadow mode (old `crates/oneiron-store/src/model_decision/policy.rs`).
    Policy { band: DecisionBand::default(), band_enforced: crate::declaration::defaults::BAND_ENFORCED, more_thought_permille: 277, ask_up_permille: 900, one_way: false }
}

const LIST: [Rung; 5] = [Rung::Rule, Rung::Head, Rung::DecisionWire, Rung::LabelRead, Rung::Large];

fn script(seated: &[Rung], reads: Vec<Read>) -> Script {
    Script { seated: seated.to_vec(), reads: reads.into(), asked: Vec::new(), time_left: true, spent_after: usize::MAX }
}

#[test]
fn the_declaration_names_only_the_keys_something_reads_and_marks_none_risky() {
    let d = declaration();
    // A key that nothing reads is not declared (the guide, part 3): the walk's keys wait for the filler's entry.
    let declared: Vec<&str> = d.keys.iter().map(|k| k.name.as_str()).collect();
    assert_eq!(declared, [keys::RUNGS.as_str(), keys::HEAD.as_str(), keys::FIT_EVERY.as_str()]);
    assert!(d.keys.iter().all(|k| k.set_by == core_pack_api::decls::setting::SetBy::Normal));
    assert!(!crate::declaration::defaults::BAND_ENFORCED, "today's band mode is shadow");
    // Brief section 2: a fit stays on the machine that fitted it.
    assert!(matches!(&d.kinds[..], [fit] if matches!(fit.travel, core_pack_api::rows::store::Travel::StaysOnOneMachine { .. })));
    let run = d.verbs.iter().find(|v| v.name == verbs::FIT_RUN).expect("the job's verb");
    let reversible = core_pack_api::Access::Write { class: core_pack_api::decls::checkin::classes::REVERSIBLE_WORK, undo: core_pack_api::Undo::Unstated };
    assert_eq!(run.access, reversible);
    assert!(run.money.is_none(), "no verb of this pack declares money");
    assert_eq!(declaration().pin(), d.pin(), "the pin is stable");
}

/// The Grant the pack asks for itself names only what its body uses: the job's own verb, the read `standq.labels` of
/// the real `standing-questions` with the core's read power (without it the job's scope has no sight and the read is
/// served empty: every fit deleted), and the hub's verbs its body calls.
#[test]
fn the_grant_the_pack_asks_names_its_jobs_verb_the_labels_read_with_the_cores_read_and_the_hubs_verbs() {
    use pack_model_routing::verbs as hub;
    let powers: std::collections::BTreeSet<_> = declaration().grant_asked.powers.into_iter().collect();
    let named = [crate::JOB_FIT_RUN, pack_standing_questions::verbs::LABELS, core_pack_api::decls::grant::powers::READ, hub::OFFERS, hub::SCORE, hub::GENERATE, hub::BIND, hub::ATTEMPT_FREE];
    assert_eq!(powers, named.into_iter().collect(), "no paid attempt (MW-1), no twin off the record");
}

/// Old `R/tests.rs` `provenance_and_invalid_provider_output_fail_before_queue_or_receipt` and the copied validators.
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
    let p = pin(Rung::Large);
    let reading = |question: &str, version| PairedReading { provider: p.clone(), question: question.into(), question_version: version, chance_permille: 400 };
    assert!(PairedReading::rows_valid(&[reading("example.question.think_more", 1)], "example.question.is_spam", std::slice::from_ref(&p)));
    assert!(!PairedReading::rows_valid(&[reading("example.question.is_spam", 1)], "example.question.is_spam", std::slice::from_ref(&p)), "a side reading reads another question");
    assert!(!PairedReading::rows_valid(&[reading("example.question.think_more", 0)], "example.question.is_spam", std::slice::from_ref(&p)), "at a real version");
    let twice = [reading("example.question.think_more", 1), reading("example.question.other", 1)];
    assert!(!PairedReading::rows_valid(&twice, "example.question.is_spam", std::slice::from_ref(&p)), "one per measuring provider");
}

#[test]
fn a_clear_first_answer_stands_and_no_rung_above_is_read() {
    let mut s = script(&[Rung::DecisionWire, Rung::Large], vec![said(Rung::DecisionWire, DecisionAnswer::Noul(true), 920)]);
    let w = walk(&LIST, &question(AnswerContract::Noul), &policy(), &mut s);
    assert_eq!((w.answer, w.answered, w.reasoning), (DecisionAnswer::Noul(true), Some(Rung::DecisionWire), Reasoning::NotNeeded));
    assert_eq!(s.asked, vec![Rung::DecisionWire], "an unseated rung is skipped and nothing above is read");
}

/// Old `ladder/mod.rs` `step_cause`: a small margin steps up only under `BandMode::Enforce`; in shadow mode (today's
/// policy) the answer inside the band stands, the band is noted, and no second read goes out.
#[test]
fn an_answer_inside_the_band_stands_in_shadow_mode_and_no_stronger_rung_is_read() {
    let reads = vec![said(Rung::DecisionWire, DecisionAnswer::Noul(true), 500), said(Rung::Large, DecisionAnswer::Noul(false), 400)];
    let mut s = script(&[Rung::DecisionWire, Rung::Large], reads);
    let w = walk(&LIST, &question(AnswerContract::Noul), &policy(), &mut s);
    assert_eq!(s.asked, vec![Rung::DecisionWire], "shadow mode: no second paid read for an answer inside the band");
    assert_eq!((w.answer, w.answered, w.reasoning), (DecisionAnswer::Noul(true), Some(Rung::DecisionWire), Reasoning::NotNeeded));
    assert!(w.in_band, "the band is still measured and noted");
}

/// Old `ladder/mod.rs` `take`: a failure with work time left fails the call (`Err(error) => return Err(error)`); only
/// a token cap and a cut are passed over. Once the work time is spent the failure is the cut.
#[test]
fn a_rungs_error_with_time_left_ends_the_walk_as_refused_and_no_rung_above_is_read() {
    let failed = || Read::Errored { pin: Some(pin(Rung::DecisionWire)) };
    let mut s = script(&[Rung::DecisionWire, Rung::Large], vec![failed(), said(Rung::Large, DecisionAnswer::Noul(true), 990)]);
    let w = walk(&LIST, &question(AnswerContract::Noul), &policy(), &mut s);
    assert_eq!(s.asked, vec![Rung::DecisionWire], "the rung above is not read after an error");
    assert_eq!((w.answer, w.abstained, w.stop), (DecisionAnswer::Abstain, Some(AbstainWhy::RungRefused), StopCause::ProviderFailure));
    assert_eq!(w.pins, vec![pin(Rung::DecisionWire)], "the read that went out stays pinned");
    // A first answer that stepped up does not stand when the stronger rung fails: the old call failed whole.
    let first = Read::Answer(RungAnswer { answer: DecisionAnswer::Noul(true), chance_permille: Some(950), pin: pin(Rung::Head), think_more_permille: Some(300), ask_up_permille: None });
    let mut s = script(&[Rung::Head, Rung::Large], vec![first, Read::Errored { pin: None }]);
    let w = walk(&LIST, &question(AnswerContract::Noul), &policy(), &mut s);
    assert_eq!((w.answer, w.abstained), (DecisionAnswer::Abstain, Some(AbstainWhy::RungRefused)));
    // A failure that comes back once the work time is spent is the cut, and its pin stays.
    let mut late = Script { spent_after: 1, ..script(&[Rung::DecisionWire, Rung::Large], vec![failed()]) };
    let w = walk(&LIST, &question(AnswerContract::Noul), &policy(), &mut late);
    assert_eq!((w.abstained, w.stop, w.pins.len()), (Some(AbstainWhy::Late), StopCause::Deadline, 1));
}

/// Old `runner.rs` `read`: no read starts once the work time is spent, the first one included.
#[test]
fn no_read_starts_once_the_work_time_is_spent_the_first_included() {
    let mut s = Script { time_left: false, ..script(&[Rung::DecisionWire, Rung::Large], vec![said(Rung::DecisionWire, DecisionAnswer::Noul(true), 990)]) };
    let w = walk(&LIST, &question(AnswerContract::Noul), &policy(), &mut s);
    assert!(s.asked.is_empty(), "nothing went out: {:?}", s.asked);
    assert_eq!((w.answer, w.abstained, w.stop), (DecisionAnswer::Abstain, Some(AbstainWhy::Late), StopCause::Deadline));
    assert!(w.pins.is_empty());
}

/// Old `read.rs` ("malformed decision read") and old `ladder/mod.rs` `take` (`answer.validate(question)?`): a label
/// read that is no distribution, and a rule row whose answer its contract does not accept or whose chance is over
/// one, are failed reads that end the walk, not abstentions that pass the question on.
#[test]
fn a_malformed_label_read_and_a_rule_row_that_is_not_valid_are_failed_reads_not_abstentions() {
    let q = question(AnswerContract::Choice { options: options(2) });
    let scored = CallAnswered { parts: vec![Part::Score { index: 0, score: 0.5 }, Part::Score { index: 1, score: 0.4 }], finish: Finish::Stop, usage: None, served: served(), partial: None };
    let read = read_scores(&q, &[], 256, DecisionBand::default(), Rung::LabelRead, &scored);
    assert!(matches!(&read, Read::Errored { pin: Some(pin) } if pin.rung == Rung::LabelRead), "{read:?}");
    let mut s = script(&[Rung::LabelRead, Rung::Large], vec![read, said(Rung::Large, DecisionAnswer::Choice("option-0".into()), 990)]);
    let w = walk(&LIST, &q, &policy(), &mut s);
    assert_eq!((s.asked.clone(), w.abstained), (vec![Rung::LabelRead], Some(AbstainWhy::RungRefused)));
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

#[test]
fn an_answer_inside_an_enforced_band_steps_up_once_and_the_stronger_answer_stands() {
    let reads = vec![said(Rung::DecisionWire, DecisionAnswer::Noul(true), 500), said(Rung::Large, DecisionAnswer::Noul(false), 400)];
    let mut s = script(&[Rung::DecisionWire, Rung::Large], reads);
    let w = walk(&LIST, &question(AnswerContract::Noul), &Policy { band_enforced: true, ..policy() }, &mut s);
    // The second answer is inside the band too, and is not weighed again: one step up only.
    assert_eq!((w.answer, w.answered), (DecisionAnswer::Noul(false), Some(Rung::Large)));
    assert_eq!(w.reasoning, Reasoning::Ran(ReasoningCause::SmallMargin));
    assert_eq!(w.pins.len(), 2, "every read is pinned");
}

#[test]
fn the_think_more_reading_at_its_threshold_steps_up() {
    let first = Read::Answer(RungAnswer {
        answer: DecisionAnswer::Noul(true),
        chance_permille: Some(950),
        pin: pin(Rung::Head),
        think_more_permille: Some(277),
        ask_up_permille: None,
    });
    let mut s = script(&[Rung::Head, Rung::Large], vec![first, said(Rung::Large, DecisionAnswer::Noul(true), 990)]);
    let w = walk(&LIST, &question(AnswerContract::Noul), &policy(), &mut s);
    assert_eq!(w.reasoning, Reasoning::Ran(ReasoningCause::PairedHigh));
    assert_eq!(w.answered, Some(Rung::Large));
}

#[test]
fn a_rung_that_abstains_passes_the_question_on_and_all_abstaining_is_unsure() {
    let reads = vec![said(Rung::Rule, DecisionAnswer::Abstain, 0), said(Rung::Large, DecisionAnswer::Abstain, 0)];
    let mut s = script(&[Rung::Rule, Rung::Large], reads);
    let w = walk(&LIST, &question(AnswerContract::Noul), &policy(), &mut s);
    assert_eq!((w.answer, w.abstained), (DecisionAnswer::Abstain, Some(AbstainWhy::Unsure)));
    assert_eq!(s.asked, vec![Rung::Rule, Rung::Large]);
}

#[test]
fn no_rung_seated_abstains_with_no_rung_fits() {
    let mut s = script(&[], vec![]);
    let w = walk(&LIST, &question(AnswerContract::Noul), &policy(), &mut s);
    assert_eq!(w.abstained, Some(AbstainWhy::NoRungFits));
}

#[test]
fn a_cut_step_of_a_one_way_act_abstains_and_a_reversible_one_keeps_its_answer() {
    for (one_way, expect) in [(true, DecisionAnswer::Abstain), (false, DecisionAnswer::Noul(true))] {
        let first = Read::Answer(RungAnswer {
            answer: DecisionAnswer::Noul(true),
            chance_permille: Some(800),
            pin: pin(Rung::DecisionWire),
            think_more_permille: Some(500),
            ask_up_permille: None,
        });
        let mut s = script(&[Rung::DecisionWire, Rung::Large], vec![first, Read::Cut { pin: Some(pin(Rung::Large)) }]);
        let w = walk(&LIST, &question(AnswerContract::Noul), &Policy { one_way, ..policy() }, &mut s);
        assert_eq!(w.answer, expect, "one way: {one_way}");
        assert_eq!(w.stop, StopCause::Deadline);
        assert_eq!(w.pins.len(), 2, "the cut read's pin stays, its answer is dropped");
    }
}

#[test]
fn a_token_cap_reads_as_no_answer_and_the_question_goes_on() {
    let reads = vec![Read::TokenCap { pin: pin(Rung::DecisionWire) }, said(Rung::Large, DecisionAnswer::Noul(false), 90)];
    let mut s = script(&[Rung::DecisionWire, Rung::Large], reads);
    let w = walk(&LIST, &question(AnswerContract::Noul), &policy(), &mut s);
    assert_eq!((w.answer, w.stop), (DecisionAnswer::Noul(false), StopCause::Done));
}

#[test]
fn the_ask_up_reading_at_its_threshold_abstains_so_the_core_asks() {
    let first = Read::Answer(RungAnswer {
        answer: DecisionAnswer::Noul(true),
        chance_permille: Some(990),
        pin: pin(Rung::Large),
        think_more_permille: None,
        ask_up_permille: Some(900),
    });
    let mut s = script(&[Rung::Large], vec![first]);
    let w = walk(&LIST, &question(AnswerContract::Noul), &policy(), &mut s);
    assert_eq!((w.answer, w.abstained), (DecisionAnswer::Abstain, Some(AbstainWhy::AskUp)));
}

#[test]
fn the_last_quarter_of_the_time_is_the_answers() {
    let c = Clock { started: Moment(1_000), due: Moment(2_000) };
    assert!(c.may_start(Moment(1_749)) && !c.may_start(Moment(1_750)));
    assert!(!c.answer_due(Moment(1_999)) && c.answer_due(Moment(2_000)));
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
    let parts = vec![Part::Score { index: 0, score: 0.2 }, Part::Score { index: 2, score: 0.7 }, Part::Score { index: 9, score: 0.99 }];
    let a = CallAnswered { parts, finish: Finish::Stop, usage: None, served: served(), partial: None };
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

/// Old `read.rs` `DISTRIBUTION_TOLERANCE`: a label read's scores sum to one within 1e-6 and are not divided back to
/// one. The wire's f32 scores hold it: 0.3 and 0.7 as f32 answer; a sum 1e-5 off is a malformed read, which fails.
#[test]
fn a_label_reads_scores_off_one_by_more_than_the_old_tolerance_are_a_failed_read() {
    let q = question(AnswerContract::Choice { options: options(2) });
    let scored = |a: f32, b: f32| CallAnswered { parts: vec![Part::Score { index: 0, score: a }, Part::Score { index: 1, score: b }], finish: Finish::Stop, usage: None, served: served(), partial: None };
    let read = |a, b| read_scores(&q, &[], 256, DecisionBand::default(), Rung::LabelRead, &scored(a, b));
    assert!(matches!(read(0.3, 0.7), Read::Answer(r) if (r.answer.clone(), r.chance_permille) == (DecisionAnswer::Choice("option-1".into()), Some(700))));
    assert!(matches!(read(0.3, 0.70001), Read::Errored { .. }), "1e-5 over one is not a distribution");
    assert!(matches!(read(0.3, 0.69999), Read::Errored { .. }), "1e-5 under one is not a distribution");
}

fn noul_q() -> DecisionQuestion {
    question(AnswerContract::Noul)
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
    let scored = |parts| CallAnswered { parts, finish: Finish::Stop, usage: None, served: served(), partial: None };
    let both = scored(vec![Part::Score { index: 0, score: 0.9 }, Part::Score { index: 1, score: 0.2 }]);
    assert!(matches!(read_scores(&noul_q(), &[], 256, band, Rung::Head, &both), Read::Answer(a) if a.answer == DecisionAnswer::Noul(true)));
    let one = scored(vec![Part::Score { index: 0, score: 0.9 }]);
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

/// Old `ladder/mod.rs` `asked`, `joined` and `asks_person`: the person question is asked last as a yes/no question of
/// its own; its P(yes) is the answer's ask-up reading; at the threshold the walk abstains so that the core asks; a
/// reply without it is no reading, never P(yes) = 0.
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

/// Old `generated.rs` `answers` (its line 615, `invalid("generated decision read is not JSON")`) and old `ladder/mod.rs`
/// `take`: a reply that is not JSON fails the read, and the failure follows the rule of every rung's error: with work
/// time left it ends the walk and no rung after it is read; once the work time is spent it is the cut.
#[test]
fn a_generated_reply_that_is_not_json_fails_the_rung_as_every_rungs_error_does() {
    use crate::generated::read_generated;
    let noul = question(AnswerContract::Noul);
    let read = read_generated(&noul, Rung::Large, &generated("not json"));
    assert!(matches!(&read, Read::Errored { pin: Some(p) } if p.rung == Rung::Large && p.model == "stand-in-model"), "{read:?}");
    let mut s = script(&[Rung::LabelRead, Rung::Large], vec![read.clone(), said(Rung::LabelRead, DecisionAnswer::Noul(true), 990)]);
    let w = walk(&[Rung::Large, Rung::LabelRead], &noul, &policy(), &mut s);
    assert_eq!((w.answer, w.abstained, w.stop), (DecisionAnswer::Abstain, Some(AbstainWhy::RungRefused), StopCause::ProviderFailure));
    assert_eq!(s.asked, vec![Rung::Large], "no rung after it is read");
    let mut late = Script { spent_after: 1, ..script(&[Rung::Large], vec![read]) };
    let w = walk(&LIST, &noul, &policy(), &mut late);
    assert_eq!((w.abstained, w.stop, w.pins.len()), (Some(AbstainWhy::Late), StopCause::Deadline, 1));
}

/// `model.score` and `model.generate` answer `Done` with `partial: Some(failure)` when a part of the call failed, and
/// only the scores that answered. Old `read.rs` failed a readout that was not of its width ("malformed decision
/// read"); the lead's ruling for every rung: an answer in part is a FAILED rung, never a choice among the options that
/// answered, and the walk takes it as every rung's error (it ends the walk with work time left).
#[test]
fn a_call_answered_in_part_fails_the_rung_never_answers_from_the_scores_given() {
    use crate::generated::read_generated;
    use crate::model_forms::{Failure, FailureClass};
    let failure = Failure { class: FailureClass::Timeout, retry_after_secs: None, resets_at: vec![], spent: None, detail: "one option".into() };
    let choice = question(AnswerContract::Choice { options: options(3) });
    let in_part = CallAnswered { parts: vec![Part::Score { index: 1, score: 0.9 }], finish: Finish::Stop, usage: None, served: served(), partial: Some(failure.clone()) };
    for rung in [Rung::DecisionWire, Rung::Large, Rung::LabelRead] {
        let read = read_scores(&choice, &[], 256, DecisionBand::default(), rung, &in_part);
        assert!(matches!(&read, Read::Errored { pin: Some(p) } if p.rung == rung), "{rung:?}: {read:?}");
    }
    let read = read_scores(&choice, &[], 256, DecisionBand::default(), Rung::DecisionWire, &in_part);
    let mut s = script(&[Rung::DecisionWire, Rung::Large], vec![read, said(Rung::Large, DecisionAnswer::Choice("option-0".into()), 990)]);
    let w = walk(&[Rung::DecisionWire, Rung::Large], &choice, &policy(), &mut s);
    assert_eq!((w.answer, w.abstained, w.stop), (DecisionAnswer::Abstain, Some(AbstainWhy::RungRefused), StopCause::ProviderFailure));
    let noul = question(AnswerContract::Noul);
    let reply = CallAnswered { partial: Some(failure), ..generated(r#"{"q":{"yes":9,"no":1}}"#) };
    assert!(matches!(read_generated(&noul, Rung::Large, &reply), Read::Errored { pin: Some(_) }), "a generated reply in part");
}

/// The lead's ruling: a model call that is REFUSED (or done with its answer not at hand, or with an answer that does
/// not decode) is a failed rung, never a decision and never an abstention; a call held is waited on.
#[test]
fn a_refused_model_call_fails_the_rung_never_decides() {
    use crate::rung_read::read_call;
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::{AnswerNotAtHand, InnerCall};
    let noul = question(AnswerContract::Noul);
    let read = |call: &InnerCall| read_call(call, |a| read_scores(&noul, &[], 256, DecisionBand::default(), Rung::DecisionWire, a));
    let refused = InnerCall::Refused(Refusal::new(Name::new("model.no_offer"), "no offer is able"));
    assert_eq!(read(&refused), Some(Read::Errored { pin: None }));
    assert_eq!(read(&InnerCall::DoneNotAtHand(AnswerNotAtHand::Withheld)), Some(Read::Errored { pin: None }));
    assert_eq!(read(&InnerCall::Done(vec![0xff])), Some(Read::Errored { pin: None }), "an answer that does not decode");
    let scored = CallAnswered { parts: vec![Part::Score { index: 0, score: 0.9 }], finish: Finish::Stop, usage: None, served: served(), partial: None };
    assert!(matches!(read(&InnerCall::Done(postcard::to_allocvec(&scored).unwrap())), Some(Read::Answer(a)) if a.answer == DecisionAnswer::Noul(true)));
}

/// Old `generated.rs` `answers` (its lines 636 to 646): the weights of the labels shown are collected into an `Option`,
/// so one label whose weight is missing, negative or not a number makes the read abstain; the person question is read
/// the same way and a reply that weighs only one of its labels gives no reading (old `ladder/mod.rs` `joined`). A
/// missing weight never counts as 0.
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

/// The guide's mistake 15: another pack's forms are spelt from its published names and compared byte for byte with
/// that pack's own crate (landed, a dev-dependency): one request and one answer of each verb this pack calls, each
/// written by one side and read and written again by the other. The answers carry what was added at the ends of the
/// forms (`partial`, `model_answered`, the ninth part `ImageMask`) and the two refusals added at the end of `Unable`.
#[test]
fn the_forms_of_model_routing_read_byte_for_byte_as_its_own_crate_writes_them() {
    use crate::model_forms as ours;
    use pack_model_routing::forms as theirs;
    use serde::{Serialize, de::DeserializeOwned};
    fn same<A: Serialize + DeserializeOwned, B: Serialize + DeserializeOwned>(a: &A, form: &str) -> Vec<u8> {
        let bytes = postcard::to_allocvec(a).unwrap();
        let read: B = postcard::from_bytes(&bytes).unwrap_or_else(|e| panic!("{form} does not read on the other side: {e}"));
        assert_eq!(postcard::to_allocvec(&read).unwrap(), bytes, "{form}");
        bytes
    }
    // The requests, as this pack writes them: `model.score`, `model.generate` (both `CallAsked`), `model.offers`.
    let score = crate::rung_read::score_request(Rung::Large, &question(AnswerContract::Noul), &[], 256, "{}", "judge.rung.large", Some(Moment(300))).expect("a request");
    same::<ours::CallAsked, theirs::CallAsked>(&score, "model.score's request");
    let generate = crate::generated::generate_request(&question(AnswerContract::Noul), "{}", "judge.rung.large", Some(Moment(300)), Some("more?"), Some("a person?")).expect("a request");
    same::<ours::CallAsked, theirs::CallAsked>(&generate, "model.generate's request");
    let offers = ours::OffersAsked { bind: ours::Bind::Role("judge.rung.large".into()), kind: ours::CallKind::Score };
    same::<ours::OffersAsked, theirs::OffersAsked>(&offers, "model.offers' request");
    let by_purpose = ours::OffersAsked { bind: ours::Bind::Purpose("extraction".into()), kind: ours::CallKind::Generate };
    same::<ours::OffersAsked, theirs::OffersAsked>(&by_purpose, "model.offers' request by purpose");
    // The answers, as that pack writes them.
    let failure = theirs::Failure { class: theirs::FailureClass::Timeout, retry_after_secs: Some(3), resets_at: vec![7], spent: Some(theirs::SpentKind::Credit), detail: "stage".into() };
    let served = theirs::ServedBy { offer: "o".into(), model: "m".into(), locality: theirs::Locality::OnDevice, passed_over: vec![theirs::PassedOver { offer: "x".into(), why: theirs::Unable::PaidNotCarried }], cost: None, attempt: Id::of(T, &[b"attempt"]), model_answered: Some("m-echo".into()) };
    let parts = vec![
        theirs::Part::Score { index: 1, score: 0.5 },
        theirs::Part::Text { text: r#"{"q":{"yes":1,"no":0}}"#.into(), signature: None },
        theirs::Part::ImageMask { media_type: "image/png".into(), image: theirs::ImageContent::Url { url: "u".into() } },
    ];
    let answered = theirs::CallAnswered { parts, finish: theirs::Finish::Stop, usage: None, served, partial: Some(failure) };
    let bytes = same::<theirs::CallAnswered, ours::CallAnswered>(&answered, "model.score's and model.generate's answer");
    let ours_answered: ours::CallAnswered = postcard::from_bytes(&bytes).unwrap();
    assert_eq!((ours_answered.served.model_answered.as_deref(), ours_answered.partial.map(|f| f.class)), (Some("m-echo"), Some(ours::FailureClass::Timeout)));
    // An answer stopped at the token cap, with its usage, served by a third party's offer.
    let usage = theirs::Usage { input: theirs::InputUsage { total: 9, cache_read: 2, cache_write: 1 }, output: theirs::OutputUsage { total: 5, text: 3, reasoning: 2 } };
    let at_cap = theirs::CallAnswered {
        parts: vec![],
        finish: theirs::Finish::Length,
        usage: Some(usage),
        served: theirs::ServedBy { offer: "o".into(), model: "m".into(), locality: theirs::Locality::ThirdParty, passed_over: vec![], cost: None, attempt: Id::of(T, &[b"attempt"]), model_answered: None },
        partial: None,
    };
    let bytes = same::<theirs::CallAnswered, ours::CallAnswered>(&at_cap, "an answer at the token cap");
    let ours_at_cap: ours::CallAnswered = postcard::from_bytes(&bytes).unwrap();
    assert_eq!((ours_at_cap.finish, ours_at_cap.served.locality, ours_at_cap.usage.map(|u| u.output.reasoning)), (ours::Finish::Length, ours::Locality::ThirdParty, Some(2)));
    // `model.offers` of a role bound to a paid offer and to one that keeps answers only: both refusals read, and the
    // rung reads "not seated" (no offer able), not a form that does not decode.
    let shown = theirs::OffersShown {
        role: "judge.rung.large".into(),
        able: vec![theirs::OfferAble { offer: "plan".into(), model: "m".into(), provider: "p".into(), locality: theirs::Locality::OwnServer, paid: theirs::PaidBy::Plan }],
        unable: vec![
            theirs::PassedOver { offer: "paid".into(), why: theirs::Unable::PaidNotCarried },
            theirs::PassedOver { offer: "kept".into(), why: theirs::Unable::AnswerKept },
            theirs::PassedOver { offer: "rest".into(), why: theirs::Unable::Cooling { until: Moment(9), why: theirs::CooldownWhy::Recovered } },
        ],
    };
    let bytes = same::<theirs::OffersShown, ours::OffersShown>(&shown, "model.offers' answer");
    let ours_shown: ours::OffersShown = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(ours_shown.unable.iter().map(|p| p.why.clone()).take(2).collect::<Vec<_>>(), [ours::Unable::PaidNotCarried, ours::Unable::AnswerKept]);
    let able = ours::OfferAble { offer: "plan".into(), model: "m".into(), provider: "p".into(), locality: ours::Locality::OwnServer, paid: ours::PaidBy::Plan };
    assert_eq!(ours_shown.able, [able.clone()]);
    assert_eq!(ours::able_offers(&bytes), Some(vec![able]), "judge.rungs reads this rung as seated");
}

/// model-routing's published names (its commit b28203ca): an offer marked as an outside agent is passed over with the
/// eleventh reason `Unable::OutsideAgent`. An answer of `model.offers` that holds it beside an able offer seats the
/// rung on the able one; so does an answer with a reason added after this copy (a twelfth), which `OffersShown` whole
/// does not read: `judge.rungs` reads the able offers only, never the whole list of offers passed over.
#[test]
fn an_offer_passed_over_for_a_reason_this_copy_cannot_read_hides_no_able_offer() {
    use crate::model_forms::*;
    let able = OfferAble { offer: "able".into(), model: "m".into(), provider: "p".into(), locality: Locality::OnDevice, paid: PaidBy::Free };
    let shown = OffersShown { role: "judge.rung.large".into(), able: vec![able.clone()], unable: vec![PassedOver { offer: "agent".into(), why: Unable::OutsideAgent }] };
    let mut bytes = postcard::to_allocvec(&shown).unwrap();
    assert_eq!(bytes.last(), Some(&10), "OutsideAgent is the eleventh variant, index 10");
    assert_eq!(able_offers(&bytes), Some(vec![able.clone()]), "seated on the able offer");
    *bytes.last_mut().unwrap() = 11;
    assert!(postcard::from_bytes::<OffersShown>(&bytes).is_err(), "the whole answer does not read");
    assert_eq!(able_offers(&bytes), Some(vec![able]), "still seated on the able offer");
    assert_eq!(able_offers(&[0xff]), None, "an answer that does not read seats nothing");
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
fn pairs_that_share_an_answer_or_a_fact_fall_on_one_side() {
    let mut pairs: Vec<_> = (0..40u32).map(|i| labelled(i, true, 500)).collect();
    pairs[7].fact = pairs[3].fact;
    pairs[9].answer = pairs[3].answer;
    let sides = fit::fit_sides("example.question.is_spam", &pairs);
    assert_eq!(sides[3], sides[7]);
    assert_eq!(sides[3], sides[9]);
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
    /// The walk, against the old route's rules: each rung read at most once and in the list's order; at most two real
    /// answers (the first, and its one step up); a cut one-way act never answers; an answer that stands is one the
    /// contract accepts and the last real answer read; an ask-up reading at its threshold always abstains.
    #[test]
    fn the_walk_steps_up_once_in_order_and_never_takes_a_cut_one_way_answer(
        seated in prop::sample::subsequence(LIST.to_vec(), 0..=5),
        reads in prop::collection::vec(a_read(), 0..6),
        one_way in any::<bool>(),
        band_enforced in any::<bool>(),
        time_left in any::<bool>(),
    ) {
        let mut s = Script { seated: seated.clone(), reads: reads.clone().into(), asked: Vec::new(), time_left, spent_after: usize::MAX };
        // A script that runs dry answers an abstention.
        s.reads.extend(std::iter::repeat_n(said(Rung::Large, DecisionAnswer::Abstain, 0), 6));
        let w = walk(&LIST, &question(AnswerContract::Noul), &Policy { one_way, band_enforced, ..policy() }, &mut s);
        let at: Vec<usize> = s.asked.iter().map(|r| LIST.iter().position(|l| l == r).unwrap()).collect();
        prop_assert!(at.windows(2).all(|p| p[0] < p[1]), "in order, each once: {:?}", s.asked);
        prop_assert!(s.asked.iter().all(|r| seated.contains(r)), "only seated rungs are read");
        let given: Vec<&Read> = reads.iter().take(s.asked.len()).collect();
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
            prop_assert_eq!(w.abstained, Some(if time_left { AbstainWhy::RungRefused } else { AbstainWhy::Late }));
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

    /// One fixed case where the fit, switched on, changes the chance: labels that hold one time in four under a raw
    /// chance of 0.9 fit that chance down.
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
        let mut reversed = points.clone();
        reversed.reverse();
        prop_assert_eq!(fit::isotonic(&points), fit::isotonic(&reversed));
    }

    /// FIX 1326: the state fits whenever its smallest form fits, and no item is kept that the cut did not need to drop.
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

// ---------------------------------------------------------------------------------------------------------------
// The body's fit on rows that EXIST, as values: a stand-in view stands where the Gate will stand and takes the body's
// batch as the Gate would. The labelled answers are handed to `fit_from` as the read verb of `standing-questions`
// will answer them (NAMES[standing-questions]; here they are kept as rows of a table of the test's own). Through the
// Gate these three wait for that read verb.
// ---------------------------------------------------------------------------------------------------------------

mod on_rows {
    use super::{T, labelled};
    use crate::body::{JudgeBody, LabelsRead};
    use crate::forms::{FitAsked, FitRow, FitsRun, FitsShown, LabelledAnswer, LabelsShown};
    use crate::{PACK, kinds};
    use core_pack_api::ActContext;
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::base::register::Name;
    use core_pack_api::decls::grant::{Holder, pack_holder};
    use core_pack_api::rows::scope::{Axis, Moment, Place, ScopeValue};
    use core_pack_api::rows::store::{Row, RowKey, Stamp, View, Want};
    use std::collections::BTreeMap;

    /// Where the test keeps the labelled answers it hands to the fit: a table of its own, not another pack's.
    const TABLE_LABEL: Name = Name::new("judge.test.labelled_answer");

    #[derive(Default)]
    struct Rows(BTreeMap<RowKey, Row>);

    impl View for Rows {
        fn get(&self, key: &RowKey) -> Option<Row> {
            self.0.get(key).cloned()
        }
        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            self.0.iter().filter(|(k, _)| &k.table == table && k.key.starts_with(prefix)).map(|(k, r)| (k.key.clone(), r.clone())).collect()
        }
        fn seq(&self) -> u64 {
            0
        }
    }

    /// The whole of the world `name`; "home/desk" is the project `desk` inside the world `home`.
    fn place(name: &str) -> Place {
        match name.split_once('/') {
            Some((world, project)) => Place { project: Axis::One(Id::of(T, &[project.as_bytes()])), ..place(world) },
            None => Place::whole_world(Id::of(T, &[name.as_bytes()])),
        }
    }

    fn stamp(at: u64) -> Stamp {
        Stamp { who: Id::of(T, &[b"who"]), when: Moment(at), basis: Id::of(T, &[b"act"]), machine: Id::of(T, &[b"machine"]) }
    }

    fn label_key(pair: &LabelledAnswer) -> RowKey {
        RowKey::by_id(TABLE_LABEL, pair.answer)
    }

    impl Rows {
        /// `count` label rows at `at`, numbered from `from` (the ids of two places never meet).
        fn seed(&mut self, at: &str, from: u32, count: u32) {
            for i in from..from + count {
                let pair = labelled(i, i % 3 != 0, ((i * 37) % 1001) as u16);
                self.0.insert(label_key(&pair), Row::new(TABLE_LABEL, place(at), stamp(1), postcard::to_allocvec(&pair).unwrap()));
            }
        }

        /// One run of `judge.fit.run` by `actor` at `at` whose read of the labels answered, its batch taken as the Gate
        /// takes it.
        fn run(&mut self, body: &JudgeBody, actor: Holder, at: &str, moment: u64) -> FitsRun {
            self.run_read(body, actor, at, moment, true)
        }

        /// One run whose read of the labels answered (`answered`) or did not.
        fn run_read(&mut self, body: &JudgeBody, actor: Holder, at: &str, moment: u64, answered: bool) -> FitsRun {
            let labels = if answered { LabelsRead::Served(self.0.iter().filter(|(k, _)| k.table == TABLE_LABEL).map(|(_, r)| (r.place, r.read::<LabelledAnswer>())).collect()) } else { LabelsRead::NotServed };
            self.run_labels(body, actor, at, moment, labels).0
        }

        /// One run handed `labels`: its answer and the word its receipt ends in.
        fn run_labels(&mut self, body: &JudgeBody, actor: Holder, at: &str, moment: u64, labels: LabelsRead) -> (FitsRun, Option<Name>) {
            let cx = ActContext { actor, for_whom: actor, place: place(at), settings: Default::default(), at: Moment(moment), act: Id::of(T, &[b"act"]), scope: ScopeValue::nothing(actor.id, Moment(moment)) };
            let answer = body.fit_from(&cx, self, labels).expect("the run answers");
            for want in answer.batch.wants {
                match want {
                    Want::Put(draft) => {
                        self.0.insert(draft.key, Row::new(draft.kind, draft.place, stamp(moment), draft.body));
                    }
                    Want::Delete(key) => {
                        self.0.remove(&key);
                    }
                    Want::Owe { .. } => panic!("the fit owes no work"),
                }
            }
            (postcard::from_bytes(&answer.output).expect("the run's form"), answer.ends_in)
        }

        /// The stored fits: the place each sits at and the labels it was fitted and checked on.
        fn fits(&self) -> Vec<(Place, u32)> {
            let mut fits: Vec<(Place, u32)> = self.0.iter().filter(|(k, _)| k.table == kinds::TABLE_FIT).map(|(_, r)| (r.place, r.read_in_form::<FitRow>().map(|f| f.fit_pairs + f.check_pairs).expect("a fit row in its form"))).collect();
            fits.sort();
            fits
        }

        fn read(&self, body: &JudgeBody, at: &str) -> Vec<u32> {
            let who = Holder::person(Id::of(T, &[b"reader"]));
            let cx = ActContext { actor: who, for_whom: who, place: place(at), settings: Default::default(), at: Moment(9), act: Id::of(T, &[b"read"]), scope: ScopeValue::nothing(who.id, Moment(9)) };
            let asked = FitAsked { question: "example.question.is_spam".into(), version: None };
            let shown: FitsShown = postcard::from_bytes(&body.fit_read(&cx, self, asked).expect("the read answers").output).unwrap();
            shown.fits.iter().map(|f| f.fit_pairs + f.check_pairs).collect()
        }
    }

    fn sorted(mut fits: Vec<(Place, u32)>) -> Vec<(Place, u32)> {
        fits.sort();
        fits
    }

    fn person() -> Holder {
        Holder::person(Id::of(T, &[b"a person"]))
    }

    /// Rule 4 of the core's five: a fit is fitted from the labels of ONE place and sits at that place. The job, judged
    /// for the whole vault, writes each at the place of its labels; a run by hand touches only the place it runs at;
    /// a read is cut to the call's place, and a fit of another place reads as one that is not there.
    #[test]
    fn the_job_writes_each_fit_at_the_place_of_its_labels_and_a_read_is_cut_to_the_calls_place() {
        let body = JudgeBody::new();
        let mut rows = Rows::default();
        rows.seed("home", 0, 60);
        rows.seed("elsewhere", 1_000, 80);
        let out = rows.run(&body, pack_holder(&PACK), "the vault", 5);
        assert_eq!(out, FitsRun { written: 2, removed: 0, unreadable: 0 });
        assert_eq!(rows.fits(), sorted(vec![(place("home"), 60), (place("elsewhere"), 80)]), "no fit mixes the labels of two places, and none sits at the vault");
        assert_eq!((rows.read(&body, "home"), rows.read(&body, "elsewhere")), (vec![60], vec![80]));
        assert!(rows.read(&body, "the vault").is_empty(), "a fit at another place reads as one that is not there");
        // The next firing puts each row again where it stands: the same keys, no row beside them.
        assert_eq!(rows.run(&body, pack_holder(&PACK), "the vault", 6), FitsRun { written: 2, removed: 0, unreadable: 0 });
        assert_eq!(rows.fits().len(), 2);
        // A run by hand touches only the rows of the place it runs at, also when it reads none there.
        assert_eq!(rows.run(&body, person(), "home", 7), FitsRun { written: 1, removed: 0, unreadable: 0 });
        assert_eq!(rows.run(&body, person(), "the vault", 8), FitsRun::default(), "a run by hand at the vault is not the job's");
        assert_eq!(rows.fits().len(), 2, "and it deleted no fit of another place");
        // A project inside home: its labels are fitted apart, its fit sits at the project, a read at home does not
        // show it (its labels may be closed to a reader of home), and a run by hand at home leaves it alone.
        rows.seed("home/desk", 2_000, 70);
        assert_eq!(rows.run(&body, pack_holder(&PACK), "the vault", 9), FitsRun { written: 3, removed: 0, unreadable: 0 });
        assert_eq!(rows.fits(), sorted(vec![(place("home"), 60), (place("elsewhere"), 80), (place("home/desk"), 70)]));
        assert_eq!((rows.read(&body, "home"), rows.read(&body, "home/desk")), (vec![60], vec![70]));
        rows.0.retain(|k, r| k.table != TABLE_LABEL || r.place != place("home"));
        assert_eq!(rows.run(&body, person(), "home", 10), FitsRun { written: 0, removed: 1, unreadable: 0 }, "home's labels are gone: a run at home takes home's fit");
        assert_eq!(rows.run(&body, pack_holder(&PACK), "the vault", 11), FitsRun { written: 2, removed: 0, unreadable: 0 }, "and the job takes no other");
        assert_eq!(rows.fits(), sorted(vec![(place("elsewhere"), 80), (place("home/desk"), 70)]));
    }

    /// The fit holds numbers only and goes with no erase; the next run fits without the erased label, and the row of
    /// a group that is no longer fitted is deleted, by the job and at that place only.
    #[test]
    fn the_next_run_fits_without_an_erased_label_and_a_fit_keeps_no_byte_of_a_label() {
        let body = JudgeBody::new();
        let mut rows = Rows::default();
        rows.seed("home", 0, 50);
        rows.seed("elsewhere", 1_000, 80);
        rows.run(&body, pack_holder(&PACK), "the vault", 5);
        assert_eq!(rows.fits().len(), 2);
        let ids: Vec<Id> = (0..50).chain(1_000..1_080).flat_map(|i| { let p = labelled(i, true, 0); [p.answer, p.fact] }).collect();
        for (key, row) in rows.0.iter().filter(|(k, _)| k.table == kinds::TABLE_FIT) {
            assert!(!ids.iter().any(|id| row.body.windows(32).any(|w| w == id.as_bytes()) || key.key.windows(32).any(|w| w == id.as_bytes())), "a fit row keeps no id of a labelled row");
        }
        // The erase took one label of home (the core's erase; here the row is gone from the view): 49 stand.
        rows.0.remove(&label_key(&labelled(7, true, 0)));
        assert_eq!(rows.run(&body, person(), "elsewhere", 6), FitsRun { written: 1, removed: 0, unreadable: 0 }, "a run by hand elsewhere leaves home's fit");
        assert_eq!(rows.run(&body, pack_holder(&PACK), "the vault", 7), FitsRun { written: 1, removed: 1, unreadable: 0 });
        assert_eq!(rows.fits(), vec![(place("elsewhere"), 80)]);
    }

    /// A label row that does not read as its form is counted in the answer and its place keeps its fits (as when the
    /// real rows land in another form than the one built against); a read that did not answer deletes no fit.
    #[test]
    fn a_label_row_that_does_not_read_is_counted_and_keeps_its_places_fits_and_an_unanswered_read_deletes_none() {
        let body = JudgeBody::new();
        let mut rows = Rows::default();
        rows.seed("home", 0, 60);
        rows.seed("elsewhere", 1_000, 50);
        rows.run(&body, pack_holder(&PACK), "the vault", 5);
        let garble = |rows: &mut Rows, i: u32| {
            let key = label_key(&labelled(i, true, 0));
            let at = rows.0.get(&key).map_or(place("home"), |r| r.place);
            rows.0.insert(key, Row::new(TABLE_LABEL, at, stamp(2), vec![0xFF]));
        };
        // One row of elsewhere stops reading: 49 read there, yet its fit is kept, because a row there did not read.
        garble(&mut rows, 1_003);
        assert_eq!(rows.run(&body, pack_holder(&PACK), "the vault", 6), FitsRun { written: 1, removed: 0, unreadable: 1 });
        assert_eq!(rows.fits().len(), 2);
        // Every label row stops reading: the run reads none, says how many, and deletes nothing.
        (0..60).chain(1_000..1_050).for_each(|i| garble(&mut rows, i));
        assert_eq!(rows.run(&body, pack_holder(&PACK), "the vault", 7), FitsRun { written: 0, removed: 0, unreadable: 110 });
        assert_eq!(rows.fits().len(), 2);
        // The read of the labels did not answer (today: no read verb): nothing is deleted.
        assert_eq!(rows.run_read(&body, pack_holder(&PACK), "the vault", 8, false), FitsRun::default());
        assert_eq!(rows.fits().len(), 2);
    }

    /// Mend run 4 (the reading's first MED): only a read that was SERVED deletes fits. A read refused, held, done with
    /// its answer not at hand or whose answer does not decode deletes nothing, and the run's receipt ends in
    /// `judge.labels_not_served`; the same read served with no label deletes the fits it no longer holds.
    #[test]
    fn a_read_of_the_labels_that_was_not_served_deletes_no_fit_and_says_so() {
        use crate::words;
        use core_pack_api::base::register::Refusal;
        use core_pack_api::{AnswerNotAtHand, InnerCall};
        let body = JudgeBody::new();
        let mut rows = Rows::default();
        rows.seed("home", 0, 60);
        rows.run(&body, pack_holder(&PACK), "the vault", 5);
        assert_eq!(rows.fits().len(), 1);
        let page = |next: Option<Vec<u8>>| InnerCall::Done(postcard::to_allocvec(&LabelsShown { labels: Vec::new(), next }).unwrap());
        let not_served = [
            InnerCall::Refused(Refusal::new(Name::new("gate.power_missing"), "the job holds no read power")),
            InnerCall::DoneNotAtHand(AnswerNotAtHand::Withheld),
            InnerCall::Done(vec![0xff]),
            // A page that names itself as the next: the cursor does not move on, and the read would never end.
            page(Some(vec![1])),
        ];
        for (i, call) in not_served.iter().enumerate() {
            let (run, word) = rows.run_labels(&body, pack_holder(&PACK), "the vault", 6 + i as u64, LabelsRead::paged(|_| call.clone()));
            assert_eq!((run, word), (FitsRun::default(), Some(words::LABELS_NOT_SERVED)), "{call:?}");
            assert_eq!(rows.fits().len(), 1, "{call:?} deletes no fit");
        }
        let (run, word) = rows.run_labels(&body, pack_holder(&PACK), "the vault", 10, LabelsRead::paged(|_| page(None)));
        assert_eq!((run.removed, word), (1, None), "a read served with no label deletes the fit");
    }

    /// A fit no longer fitted is deleted at every place the read answered for, also when that read answered no label
    /// at all: an erase of every label takes every fit, and a place whose labels are all gone loses its fit to a run
    /// at that place whatever stands at another place.
    #[test]
    fn an_erase_of_every_label_takes_every_fit_whatever_stands_at_another_place() {
        let body = JudgeBody::new();
        let mut rows = Rows::default();
        rows.seed("home", 0, 60);
        rows.seed("elsewhere", 1_000, 80);
        rows.run(&body, pack_holder(&PACK), "the vault", 5);
        assert_eq!(rows.fits().len(), 2);
        rows.0.retain(|k, r| k.table != TABLE_LABEL || r.place != place("home"));
        assert_eq!(rows.run(&body, person(), "home", 6), FitsRun { written: 0, removed: 1, unreadable: 0 }, "a run at home that reads no label of home");
        assert_eq!(rows.fits(), vec![(place("elsewhere"), 80)]);
        rows.0.retain(|k, _| k.table != TABLE_LABEL);
        assert_eq!(rows.run(&body, pack_holder(&PACK), "the vault", 7), FitsRun { written: 0, removed: 1, unreadable: 0 }, "the job, after an erase of every label");
        assert!(rows.fits().is_empty());
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 87ab42c1307e4ce538942eca44223f1095013b2810f524cbdf092c42c984644d");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
