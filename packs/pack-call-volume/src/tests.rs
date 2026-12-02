//! The declaration and the pure rules (the old `wire_health.rs` and `evidence.rs` hold no test module; their cases
//! are the states of a check: reported, passed by rule, answered, asked of a person, labelled), and the forms of
//! `tasks` this pack spells again, compared with that pack's own byte for byte.

use crate::declaration::{self, PER_CALLER, PER_VERB};
use crate::forms::tasks::{AskArgs, Asked, Settled};
use crate::forms::{AnsweredBy, Earlier, Label, Named, QuestionState, ReportArgs, Subject, Verdict};
use crate::ladder::{self, Rung, Thresholds};
use crate::{crossing, declaration as decl, keys, outside, question_key, verbs};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::{Access, AnswerNotAtHand, InnerCall, Undo};
use proptest::prelude::*;

const TEST: Purpose = Purpose::new("volume.unit_test");
const SPEND: Name = Name::new("spend.past_the_line");

fn id(n: u8) -> Id {
    Id::of(TEST, &[&[n]])
}

fn caller(n: u8) -> Subject {
    Subject::Caller(id(n))
}

fn t() -> Thresholds {
    Thresholds { window_seconds: 60, per_verb: PER_VERB as u64, per_caller: PER_CALLER as u64, covers_seconds: 3_600, max_names: 16 }
}

fn report(subject: Subject, tally: u64) -> ReportArgs {
    ReportArgs { subject, kind: crossing::CALLS, tally, machine: None, names: Vec::new() }
}

fn bytes<T: serde::Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

#[test]
fn the_declaration_is_stable_every_key_is_normal_and_it_asks_only_what_its_code_uses() {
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
    // The Grant it asks for itself: its job's act, that act's one nested call, the read of the settlement.
    let asked: Vec<Name> = d.grant_asked.powers.iter().cloned().collect();
    let mut owed = vec![verbs::SWEEP, outside::TASKS_ASK, core_pack_api::decls::grant::powers::READ, core_pack_api::decls::grant::powers::WORK];
    owed.sort();
    assert_eq!(asked, owed, "no power that no code of the pack uses");
    assert!(d.words.receipt_words.is_empty(), "no receipt word is declared: no act ends in one");
    // A label cannot be taken back to none: it states no undo.
    assert!(d.verbs.iter().filter(|v| v.name == verbs::LABEL).all(|v| matches!(&v.access, Access::Write { undo: Undo::Unstated, .. })));
}

#[test]
fn a_tally_at_the_threshold_crosses_one_below_does_not_and_a_threshold_of_zero_reads_as_the_default() {
    assert!(ladder::crosses(&caller(1), &crossing::CALLS, 1_000_000, &t()));
    assert!(!ladder::crosses(&caller(1), &crossing::CALLS, 999_999, &t()));
    let verb = Subject::Verb(Name::new("mail.send"));
    assert!(!ladder::crosses(&verb, &crossing::CALLS, 1_000_000, &t()), "a verb's tally is held to per_verb");
    assert!(ladder::crosses(&verb, &crossing::CALLS, 50_000_000, &t()));
    // A crossing of another kind was judged by its owner: it opens its question at any tally.
    assert!(ladder::crosses(&caller(1), &SPEND, 1, &t()));
    // Old `verbs/wire_health.rs` refused a threshold of 0; until a key has a range (G207) it reads as the default.
    assert_eq!(ladder::threshold_or_default(0, PER_CALLER), 1_000_000);
    assert_eq!(ladder::threshold_or_default(-7, PER_VERB), 50_000_000);
    assert_eq!(ladder::threshold_or_default(12, PER_CALLER), 12);
}

/// Old `evidence.rs`: a spend or an own-rate crossing is not cleared by the Grant rule; one check per subject AND
/// kind, so an answer to one kind covers no other.
#[test]
fn the_grant_rule_answers_a_crossing_of_calls_alone_and_each_kind_has_its_own_question() {
    assert_eq!(ladder::rung(&crossing::CALLS, true), Rung::Rule);
    assert_eq!(ladder::rung(&crossing::CALLS, false), Rung::Person);
    assert_eq!(ladder::rung(&SPEND, true), Rung::Person, "a Grant clears no spend");
    let (calls, spend) = (question_key(&id(1), &crossing::CALLS), question_key(&id(1), &SPEND));
    assert_ne!(calls, spend, "one question per subject and kind");
    assert_eq!(calls, question_key(&id(1), &crossing::CALLS));
    // Both stand under the subject's whole id and a part that begins with `/`: a caller's go with its erase.
    assert!([&calls, &spend].iter().all(|k| k.key.starts_with(&[id(1).to_stored().as_slice(), b"/"].concat())));
}

/// The ask to a person says about whom it is: the subject's id, the kind, the tally, the window and the kept
/// names as ids. Its request and the answer of `tasks.ask` are the forms of `tasks`, byte for byte.
#[test]
fn the_ask_says_about_whom_it_is_and_its_forms_are_those_of_tasks_byte_for_byte() {
    let mut args = report(caller(4), 2_000_000);
    args.names = vec![Named { name: Subject::Verb(Name::new("notes.note.put")), count: 1_999_000 }, Named { name: caller(9), count: 7 }];
    let (row, _) = ladder::fold(None, &args, Moment(5), &t());
    let spec = ladder::ask_spec(&row, vec![id(7)]);
    for said in [id(4).to_hex(), String::from("2000000"), String::from("60 seconds"), crossing::CALLS.to_string(), Subject::Verb(Name::new("notes.note.put")).id().to_hex(), id(9).to_hex(), String::from("(1999000)")] {
        assert!(spec.what.contains(&said), "the ask names {said}: {}", spec.what);
    }
    assert!(!spec.what.contains("notes.note.put"), "names are told as ids");
    assert_ne!(spec.what, ladder::ask_spec(&ladder::fold(None, &report(caller(5), 2_000_000), Moment(5), &t()).0, vec![id(7)]).what, "two callers, two asks");
    assert!(spec.what.len() <= pack_tasks::ask_rule::ASK_LIMITS.text_bytes);
    // The request: this pack's `AskArgs` and the one of `tasks`, the same bytes.
    use pack_tasks::forms as theirs;
    let option = |o: &crate::forms::tasks::AskOption| theirs::AskOption { id: o.id.clone(), then: o.then.clone() };
    let their_spec = theirs::AskSpec {
        what: spec.what.clone(),
        options: spec.options.iter().map(option).collect(),
        rec: None,
        who: spec.who.clone(),
        need: spec.need,
        decide: None,
        until: None,
        default: theirs::DefaultBranch::AskMe,
        consult: false,
    };
    assert_eq!(pack_tasks::ask_rule::check(&their_spec, &pack_tasks::ask_rule::ASK_LIMITS), Ok(()), "the ask holds together under the rule of tasks");
    assert_eq!(bytes(&AskArgs { task: None, spec }), bytes(&theirs::AskArgs { task: None, spec: their_spec }));
    // The answer: what `tasks.ask` answers reads as this pack's `Asked`, and writes back the same bytes.
    let answer = bytes(&theirs::Asked { ask: id(8), state: theirs::TaskState::Asked });
    let read: Asked = postcard::from_bytes(&answer).unwrap();
    assert_eq!((read.ask, bytes(&read)), (id(8), answer.clone()));
    // An ask that was made is never left open: with its id when the answer reads back, without it when not.
    assert_eq!(ladder::asked(&InnerCall::Done(answer)), QuestionState::Asked { ask: Some(id(8)) });
    assert_eq!(ladder::asked(&InnerCall::Done(vec![0xff, 0xff])), QuestionState::Asked { ask: None });
    assert_eq!(ladder::asked(&InnerCall::DoneNotAtHand(AnswerNotAtHand::NotKept)), QuestionState::Asked { ask: None });
}

/// One of the two answers, by a person, answers the question at the settlement's moment; every other settlement
/// puts it back to open. Each settlement of `tasks` reads in this pack's form from the bytes of its own.
#[test]
fn a_settlement_with_one_of_the_two_answers_answers_and_every_other_puts_the_question_back_to_open() {
    use pack_tasks::forms::Settled as Theirs;
    let mine = |theirs: Theirs| -> Settled {
        let read: Settled = postcard::from_bytes(&bytes(&theirs)).unwrap();
        assert_eq!(bytes(&read), bytes(&theirs));
        read
    };
    let collected = |option: &str| mine(Theirs::Collected { words: vec![(id(3), option.to_string())] });
    assert_eq!(ladder::after_settlement(&collected("bot"), Moment(40)), QuestionState::Answered { verdict: Verdict::ABot, by: AnsweredBy::Person(id(3)), at: Moment(40) });
    assert_eq!(ladder::after_settlement(&collected("valid_burst"), Moment(41)), QuestionState::Answered { verdict: Verdict::ValidBurst, by: AnsweredBy::Person(id(3)), at: Moment(41) });
    let others = [
        collected("a third option"),
        mine(Theirs::Decided { option: "bot".into() }),
        mine(Theirs::ByDefault { branch: pack_tasks::forms::DefaultBranch::AskMe }),
        mine(Theirs::NoAnswer),
        mine(Theirs::No),
        mine(Theirs::Conflict),
    ];
    assert!(others.iter().all(|how| ladder::after_settlement(how, Moment(42)) == QuestionState::Open));
}

/// Old FIX 3520: a question folds without an actor an erase took. The name of an erased caller is dropped with its
/// count; an answer and a label an erased person gave stand without the id; nothing of another id changes.
#[test]
fn a_question_without_an_erased_id_drops_its_name_and_keeps_the_answers_without_the_id() {
    let mut args = report(Subject::Verb(Name::new("mail.send")), 60_000_000);
    args.names = vec![Named { name: caller(1), count: 9 }, Named { name: caller(2), count: 5 }];
    let (mut row, _) = ladder::fold(None, &args, Moment(1), &t());
    row.state = QuestionState::Answered { verdict: Verdict::ABot, by: AnsweredBy::Person(id(1)), at: Moment(2) };
    row.label = Some(Label { verdict: Verdict::ValidBurst, by: Some(id(1)), at: Moment(3) });
    row.earlier = Some(Earlier { verdict: Verdict::ABot, by: AnsweredBy::Person(id(1)), at: Moment(0), label: row.label });
    assert_eq!(ladder::without(row.clone(), &[id(7)]), row, "another id's erase changes nothing");
    let clean = ladder::without(row.clone(), &[id(1)]);
    assert_eq!(clean.names, vec![Named { name: caller(2), count: 5 }]);
    assert_eq!(clean.tally, 60_000_000, "the subject's own tally stays");
    assert_eq!(clean.state, QuestionState::Answered { verdict: Verdict::ABot, by: AnsweredBy::ErasedPerson, at: Moment(2) });
    let unsigned = Some(Label { verdict: Verdict::ValidBurst, by: None, at: Moment(3) });
    assert_eq!((clean.label, clean.earlier), (unsigned, Some(Earlier { verdict: Verdict::ABot, by: AnsweredBy::ErasedPerson, at: Moment(0), label: unsigned })));
    assert!(!postcard::to_allocvec(&clean).unwrap().windows(33).any(|w| w == id(1).to_stored()), "no byte of the id is left in the row");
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
    /// of its answer and its last crossing; past that, the crossing opens a new question in its place, and the
    /// answer, the answerer and the label of the question before are kept on it (the old decision "outlives the
    /// check").
    #[test]
    fn an_answer_covers_the_next_crossing_for_its_seconds_and_is_kept_when_a_new_question_opens(answered in 0u64..1_000_000_000, after in 0u64..10_000_000) {
        let (mut row, _) = ladder::fold(None, &report(caller(2), 2_000_000), Moment(answered), &t());
        let label = Some(Label { verdict: Verdict::ABot, by: Some(id(6)), at: Moment(answered) });
        row.state = QuestionState::Answered { verdict: Verdict::ValidBurst, by: AnsweredBy::Person(id(5)), at: Moment(answered) };
        row.label = label;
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
            prop_assert_eq!(next.label, None);
            prop_assert_eq!(next.earlier, Some(Earlier { verdict: Verdict::ValidBurst, by: AnsweredBy::Person(id(5)), at: Moment(answered), label }));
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

    /// Old `OUTCOME_HORIZON_SECS`, counted from the decision: a label may be written until the horizon after the
    /// answer's moment (however late the answer came), and after the first crossing while there is no answer.
    #[test]
    fn a_label_is_in_horizon_until_its_seconds_after_the_answer(first in 0u64..1_000_000_000, until_answer in 0u64..9_000_000_000, after in 0u64..5_000_000_000) {
        let (mut row, _) = ladder::fold(None, &report(caller(3), 2_000_000), Moment(first), &t());
        prop_assert_eq!(ladder::label_in_horizon(&row, Moment(first + after), 2_592_000), after <= 2_592_000_000);
        row.state = QuestionState::Answered { verdict: Verdict::ABot, by: AnsweredBy::Rule, at: Moment(first + until_answer) };
        prop_assert_eq!(ladder::label_in_horizon(&row, Moment(first + until_answer + after), 2_592_000), after <= 2_592_000_000);
    }

    /// The sweep keeps its place (old FIX 10866: every check is read, a page at a time): each sweep takes a page
    /// from after the last key taken, round to the first, so every open question is taken within the sweeps a
    /// whole round needs, however many wait.
    #[test]
    fn a_sweep_that_starts_after_its_last_key_takes_every_open_question_within_one_round(n in 1usize..40, page in 1usize..12) {
        let keys: Vec<Vec<u8>> = (0..n).map(|i| vec![i as u8]).collect();
        let slices: Vec<&[u8]> = keys.iter().map(|k| k.as_slice()).collect();
        let mut last: Vec<u8> = Vec::new();
        let mut taken = std::collections::BTreeSet::new();
        for _ in 0..n.div_ceil(page) {
            let positions = ladder::page_after(&slices, &last, page);
            prop_assert_eq!(positions.len(), page.min(n));
            last = keys[*positions.last().unwrap()].clone();
            taken.extend(positions);
        }
        prop_assert_eq!(taken.len(), n);
    }
}
