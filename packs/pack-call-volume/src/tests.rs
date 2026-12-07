//! The declaration and the pure rules (the old `wire_health.rs` and `evidence.rs` hold no test module; their cases
//! are the states of a check: reported, passed by rule, answered, asked of a person, labelled), and the forms of
//! `tasks` this pack spells again, compared with that pack's own byte for byte.

use crate::declaration::{self, PER_CALLER, PER_VERB};
use crate::forms::tasks::{AskArgs, Asked, Settled};
use crate::forms::{AnsweredBy, Earlier, Label, Named, QuestionRow, QuestionState, ReportArgs, Subject, Verdict};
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
    // The Grant it asks for itself: its job's act, that act's nested calls (the ask, its withdrawal, the read of an
    // ask's state), the read of the settlement.
    let asked: Vec<Name> = d.grant_asked.powers.iter().cloned().collect();
    let mut owed = vec![verbs::SWEEP, outside::TASKS_ASK, outside::TASKS_ASK_WITHDRAW, outside::TASKS_GET, core_pack_api::decls::grant::powers::READ, core_pack_api::decls::grant::powers::WORK];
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

/// The ask to a person says what it is about (a caller, or the verb by its name), the kind, the tally, the window
/// and the kept names with their counts, and names no caller: no id of the subject or of a kept name (the lead's
/// ruling on ASK-ABOUT-ERASED, part a). A caller's ask is `about` that caller; a verb's is about nobody, in the
/// bytes of the first form. Its request and the answer of `tasks.ask` are the forms of `tasks`, byte for byte.
#[test]
fn the_ask_names_no_callers_id_and_its_forms_are_those_of_tasks_byte_for_byte() {
    let mut args = report(caller(4), 2_000_000);
    args.names = vec![Named { name: Subject::Verb(Name::new("notes.note.put")), count: 1_999_000 }, Named { name: caller(9), count: 7 }];
    let (row, _) = ladder::fold(None, &args, Moment(5), &t());
    let spec = ladder::ask_spec(&row, vec![id(7)]);
    for said in ["About a caller", "2000000", "60 seconds", crossing::CALLS.as_str(), "the verb notes.note.put (1999000)", "a caller (7)", "volume.questions"] {
        assert!(spec.what.contains(said), "the ask says {said}: {}", spec.what);
    }
    for id_said in [id(4).to_hex(), id(9).to_hex()] {
        assert!(!spec.what.contains(&id_said), "the ask's text names no caller's id: {}", spec.what);
    }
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
        about: spec.about,
    };
    assert_eq!(spec.about, Some(id(4)), "the ask of a caller's question is about that caller: it goes with its erase");
    assert_eq!(pack_tasks::ask_rule::check(&their_spec, &pack_tasks::ask_rule::ASK_LIMITS), Ok(()), "the ask holds together under the rule of tasks");
    assert_eq!(bytes(&AskArgs { task: None, spec }), bytes(&theirs::AskArgs { task: None, spec: their_spec }));
    // A verb's question names several callers: its ask is about nobody, in the bytes of the first form of `tasks`.
    let mut verb_args = report(Subject::Verb(Name::new("mail.send")), 60_000_000);
    verb_args.names = vec![Named { name: caller(1), count: 9 }, Named { name: caller(2), count: 5 }];
    let (verb_row, _) = ladder::fold(None, &verb_args, Moment(5), &t());
    let verb_spec = ladder::ask_spec(&verb_row, vec![id(7)]);
    assert_eq!(verb_spec.about, None, "a verb's ask is about nobody");
    assert!(![id(1).to_hex(), id(2).to_hex()].iter().any(|said| verb_spec.what.contains(said)), "a verb's ask names no caller's id");
    let first = theirs::AskSpecFirst { what: verb_spec.what.clone(), options: verb_spec.options.iter().map(option).collect(), rec: None, who: verb_spec.who.clone(), need: 1, decide: None, until: None, default: theirs::DefaultBranch::AskMe, consult: false };
    assert_eq!(bytes(&verb_spec), bytes(&first), "an ask about nobody is written in the bytes of the first form");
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

/// One hour of `volume.answer.covers_seconds`, in ms.
const HOUR: u64 = 3_600_000;

/// ASK-NO-ID: a question asked with no id read back waits on nobody: it covers later crossings until
/// `covers_seconds` after its last crossing, and the next crossing after that opens a new question, which carries
/// the answer before it (the last answer only).
#[test]
fn a_question_asked_with_no_id_lapses_its_seconds_after_its_last_crossing() {
    let (mut row, _) = ladder::fold(None, &report(caller(1), 2_000_000), Moment(0), &t());
    row.state = QuestionState::Asked { ask: None };
    row.earlier = Some(Earlier { verdict: Verdict::ABot, by: AnsweredBy::Rule, at: Moment(0), label: None });
    assert!(ladder::waits_on_nobody(&row) && !ladder::due(&row, Moment(HOUR * 9), 3_600), "nobody is asked again");
    let (covered, new) = ladder::fold(Some(row.clone()), &report(caller(1), 2_000_000), Moment(HOUR), &t());
    assert!(!new && covered.crossings == 2 && covered.last_raised == Moment(HOUR), "inside its seconds it counts the crossing");
    let (fresh, new) = ladder::fold(Some(covered), &report(caller(1), 2_000_000), Moment(2 * HOUR + 1), &t());
    assert!(new, "past its seconds after the last crossing the next crossing opens a new question");
    assert_eq!((fresh.state, fresh.crossings, fresh.earlier), (QuestionState::Open, 1, row.earlier), "open, and the last answer carried");
}

/// A settlement that is no answer is asked again ONCE, `covers_seconds` after the first ask (not at the next
/// sweep, 15 seconds on); a second such settlement leaves the question to a label, and it lapses like an answer.
#[test]
fn a_question_settled_with_no_answer_is_asked_again_once_after_its_seconds_then_left_to_a_label() {
    let (row, _) = ladder::fold(None, &report(caller(1), 2_000_000), Moment(0), &t());
    assert!(ladder::due(&row, Moment(0), 3_600), "a new question is asked at once");
    let asked = ladder::moved(&row, QuestionState::Asked { ask: Some(id(8)) }, Moment(10));
    assert_eq!((asked.asks, asked.last_asked), (1, Some(Moment(10))), "the row keeps how often and when it was asked");
    assert!(ladder::due(&asked, Moment(25), 3_600), "its settlement is read");
    let no = ladder::moved(&asked, ladder::after_settlement(&Settled::No, Moment(20)), Moment(25));
    assert_eq!((no.state.clone(), no.asks), (QuestionState::Open, 1));
    assert!(!ladder::due(&no, Moment(15_025), 3_600), "not asked again 15 seconds on");
    assert!(!ladder::due(&no, Moment(10 + HOUR), 3_600) && ladder::due(&no, Moment(11 + HOUR), 3_600), "asked again once its seconds are past");
    let again = ladder::moved(&no, QuestionState::Asked { ask: Some(id(9)) }, Moment(11 + HOUR));
    let left = ladder::moved(&again, ladder::after_settlement(&Settled::NoAnswer, Moment(12 + HOUR)), Moment(13 + HOUR));
    assert_eq!(left.asks, ladder::ASKS_AT_MOST);
    assert!(!ladder::due(&left, Moment(100 * HOUR), 3_600), "a third time never");
    assert!(ladder::covers(&left, Moment(HOUR), 3_600) && !ladder::covers(&left, Moment(HOUR + 1), 3_600), "it lapses its seconds after its last crossing");
}

/// Old FIX 10868 and FIX 9531: a covered crossing folds the report's names into the kept ones; a caller the
/// question did not name before makes it a new check, open again and asked afresh, its answer kept as the earlier.
#[test]
fn a_covered_crossing_folds_its_names_in_and_a_caller_not_named_before_opens_the_question_again() {
    let verb = Subject::Verb(Name::new("mail.send"));
    let mut first = report(verb.clone(), 60_000_000);
    first.names = vec![Named { name: caller(1), count: 9 }];
    let (mut row, _) = ladder::fold(None, &first, Moment(0), &t());
    row.state = QuestionState::Answered { verdict: Verdict::ValidBurst, by: AnsweredBy::Rule, at: Moment(5) };
    let mut same = report(verb.clone(), 60_000_000);
    same.names = vec![Named { name: caller(1), count: 12 }];
    let (kept, new) = ladder::fold(Some(row.clone()), &same, Moment(6), &t());
    assert!(!new);
    assert_eq!((kept.names.clone(), kept.state.clone()), (vec![Named { name: caller(1), count: 12 }], row.state.clone()), "the same caller: its count folds in, the answer stands");
    let mut joined = report(verb, 60_000_000);
    joined.names = vec![Named { name: caller(2), count: 3 }];
    let (reopened, new) = ladder::fold(Some(kept), &joined, Moment(7), &t());
    assert!(!new, "the same row");
    assert_eq!(reopened.names, vec![Named { name: caller(1), count: 12 }, Named { name: caller(2), count: 3 }]);
    assert_eq!((reopened.state.clone(), reopened.asks, reopened.crossings), (QuestionState::Open, 0, 3), "a caller not named before: open again");
    assert_eq!(reopened.earlier, Some(Earlier { verdict: Verdict::ValidBurst, by: AnsweredBy::Rule, at: Moment(5), label: None }));
    // Asked with its id known: a caller not named before keeps the ask's id on the row, owed a withdrawal, and
    // does not reset the count of asks (old `Superseded { question, unit }`).
    let asked = ladder::moved(&reopened, QuestionState::Asked { ask: Some(id(8)) }, Moment(8));
    let mut third = report(Subject::Verb(Name::new("mail.send")), 60_000_000);
    third.names = vec![Named { name: caller(3), count: 4 }];
    let (superseded, new) = ladder::fold(Some(asked), &third, Moment(9), &t());
    assert!(!new);
    assert_eq!((superseded.state, superseded.asks, superseded.last_asked), (QuestionState::Withdrawing { ask: id(8) }, 1, Some(Moment(8))));
}

/// The sweep's step on one question, as the body takes it, with a person who never answers: an owed ask is
/// withdrawn (done: `ladder::reopened` with no answer, the body's own step) and the question is asked again in the
/// same act while `ladder::may_ask` allows. Answers the row, the ask that went out and the ask that was withdrawn.
fn a_sweep_step(row: QuestionRow, at: Moment, next_ask: Id) -> (QuestionRow, Option<Id>, Option<Id>) {
    if !ladder::due(&row, at, t().covers_seconds) {
        return (row, None, None);
    }
    let mut row = row;
    let mut withdrawn = None;
    if let QuestionState::Withdrawing { ask } = row.state {
        (row, withdrawn) = (ladder::reopened(row, QuestionState::Open), Some(ask));
    }
    if ladder::may_ask(&row) {
        return (ladder::moved(&row, QuestionState::Asked { ask: Some(next_ask) }, at), Some(next_ask), withdrawn);
    }
    (row, None, withdrawn)
}

/// A verb's flood whose callers churn through the kept names, swept every 15 s (the reader's case, the seed: one
/// new caller on every report, a sweep after each): no more than `ASKS_AT_MOST` asks go out for the question, and
/// at no moment do two of its asks stand at once.
fn a_churning_flood(newcomers: &[(u8, bool)]) -> Result<(), TestCaseError> {
    let verb = Subject::Verb(Name::new("mail.send"));
    let (mut row, mut out, mut standing) = (None::<QuestionRow>, 0u32, Vec::<Id>::new());
    for (step, (newcomer, sweep)) in newcomers.iter().enumerate() {
        let at = Moment(step as u64 * 5_000);
        let mut args = report(verb.clone(), 60_000_000);
        args.names = vec![Named { name: caller(*newcomer), count: 1 + u64::from(*newcomer) }];
        let (folded, _) = ladder::fold(row.take(), &args, at, &t());
        prop_assert_eq!(folded.first_raised, Moment(0), "a steady flood keeps one question");
        let (next, asked, withdrawn) = if *sweep { a_sweep_step(folded, at, Id::of(TEST, &[b"ask", &[step as u8]])) } else { (folded, None, None) };
        standing.retain(|a| Some(*a) != withdrawn);
        if let Some(a) = asked {
            prop_assert!(standing.is_empty(), "an ask goes out only once the one before is withdrawn");
            (out, standing) = (out + 1, vec![a]);
        }
        prop_assert!(out <= ladder::ASKS_AT_MOST, "asks out: {}", out);
        row = Some(next);
    }
    Ok(())
}

#[test]
fn a_flood_whose_callers_churn_through_the_kept_names_is_asked_at_most_twice_and_never_twice_at_once() {
    let seed: Vec<(u8, bool)> = (0..200u8).map(|n| (n, true)).collect();
    a_churning_flood(&seed).expect("the reader's case");
}

proptest! {
    #[test]
    fn under_any_churn_of_callers_a_question_is_asked_at_most_twice_and_never_twice_at_once(newcomers in proptest::collection::vec((0u8..40, any::<bool>()), 1..300)) {
        a_churning_flood(&newcomers)?;
    }
}

/// Old `wire_health.rs` (FIX 3520): an erase marks the queued ask of each ASKED question whose kept names held the
/// erased id as owed a withdrawal, over the scrubbed row; no other question's ask is touched. The owed question is
/// still asked (one ask stands, its count kept) and the sweep takes it.
#[test]
fn an_erase_marks_the_ask_of_each_asked_question_that_named_the_id_owed_a_withdrawal_and_no_other() {
    let mut args = report(Subject::Verb(Name::new("mail.send")), 60_000_000);
    args.names = vec![Named { name: caller(1), count: 9 }, Named { name: caller(2), count: 5 }];
    let (open, _) = ladder::fold(None, &args, Moment(0), &t());
    let asked = ladder::moved(&open, QuestionState::Asked { ask: Some(id(8)) }, Moment(1));
    assert_eq!(ladder::ask_to_withdraw(&asked, &[id(1)]), Some(id(8)));
    assert_eq!(ladder::ask_to_withdraw(&asked, &[id(7)]), None, "an ask that named no erased id stays");
    assert_eq!(ladder::ask_to_withdraw(&open, &[id(1)]), None, "an open question has no ask");
    assert_eq!(ladder::ask_to_withdraw(&QuestionRow { state: QuestionState::Asked { ask: None }, ..asked.clone() }, &[id(1)]), None, "no id, nothing to withdraw");
    let owed = ladder::owed(ladder::without(asked, &[id(1)]), id(8));
    assert_eq!((owed.state.clone(), owed.asks, owed.names.clone()), (QuestionState::Withdrawing { ask: id(8) }, 1, vec![Named { name: caller(2), count: 5 }]));
    assert!(ladder::due(&owed, Moment(2), 3_600) && ladder::is_open(&owed.state), "the next sweep withdraws it");
    assert!(!ladder::may_ask(&owed), "no second ask while the first is owed a withdrawal");
}

/// The sweep's place holds a fingerprint of the whole key swept, never the caller's id: the same key gives the
/// same order, and no 33 bytes of the id stand in it.
#[test]
fn the_sweep_order_of_a_question_is_a_fingerprint_of_its_whole_key_with_no_byte_of_the_id() {
    let key = question_key(&id(1), &crossing::CALLS).key;
    let order = ladder::sweep_order(&key);
    assert_eq!(order, ladder::sweep_order(&key));
    assert_ne!(order, ladder::sweep_order(&question_key(&id(1), &SPEND).key), "a fingerprint of the whole key, not of the id alone");
    assert!(!order.windows(33).any(|w| w == id(1).to_stored()));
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

/// The words `tasks` refuses a withdrawal with when the ask no longer stands, and the number of its state
/// Withdrawn, are the real pack's (the fourth reading's MED 1 (a) and (c)).
#[test]
fn the_words_of_an_ask_that_ended_and_the_number_of_withdrawn_are_those_of_the_real_tasks() {
    assert_eq!(crate::outside::TASKS_ASK_ENDED, [pack_tasks::words::NOT_IN_THAT_STATE, pack_tasks::words::NO_SUCH_TASK]);
    assert_eq!(crate::forms::tasks::WITHDRAWN, pack_tasks::state::TaskState::Withdrawn as u32);
    assert_eq!(crate::outside::TASKS_GET, pack_tasks::verbs::GET);
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 f63d05a723ff7bfa5326cee7a4dfa169aca39c6f636db3aa631839aec2d04c06");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
