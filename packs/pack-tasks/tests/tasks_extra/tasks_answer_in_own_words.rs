//! An ask may be answered in the answerer's own words, which settle it as an option would, up to the moment it was
//! asked until; and callers that send only an option and evidence are answered as before.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use laboratory::*;
use pack_tasks::ask_rule::ASK_LIMITS;
use pack_tasks::forms::*;
use pack_tasks::{jobs, verbs, words};
use proofs_host::{decode, holds};

const OPTIONS: [&str; 3] = ["A", "B", "C"];
const TEXT: &str = "option C, with notes";

/// How an ask settled, its words, and the closing answer its asker reads.
fn settled(t: &mut Tasks, ask: Id) -> (Option<Settled>, Vec<WordSeen>, Option<QuestionAnswer>) {
    let seen = t.get(ask);
    assert_eq!(seen.state, TaskState::Settled);
    let (asker, open_only) = (None, false);
    let all: QuestionsSeen = t.call(None, verbs::QUESTIONS, &QuestionsArgs { asker, open_only });
    let own = all
        .questions
        .into_iter()
        .find(|one| one.ask == ask)
        .unwrap();
    let ask = seen.ask.unwrap();
    (ask.settlement, ask.words, own.answer)
}

#[test]
fn tasks_answer_in_own_words() {
    let mut t = Tasks::open();
    let (iris, remy) = (t.member("Iris"), t.member("Remy"));
    let by = who(&iris);
    let first = || Some(Decide::First);
    let until = Some(Moment(t.v.now() + HOUR));
    let ask = t.ask(question(&OPTIONS, &[by], first(), until));
    let args = says(ask, "", vec![ask], Some(TEXT));
    let long = "é".repeat(ASK_LIMITS.text_bytes / 2 + 1);
    let before = t.stored();
    for (who, bad, word) in [
        (&remy, args.clone(), words::NOT_ASKED),
        (
            &iris,
            says(ask, "", vec![], Some("   ")),
            words::INPUT_UNREADABLE,
        ),
        (
            &iris,
            says(ask, "", vec![], Some(&long)),
            words::INPUT_TOO_LARGE,
        ),
        (
            &iris,
            says(ask, "C", vec![], Some(TEXT)),
            words::ASK_MALFORMED,
        ),
    ] {
        assert_eq!(t.no(Some(who), verbs::ANSWER, &bad), word);
    }
    assert_eq!(t.stored(), before);
    let told: Answered = t.call(Some(&iris), verbs::ANSWER, &args);
    let answer = QuestionAnswer {
        text: TEXT.into(),
        by,
        at: Moment(t.v.now()),
    };
    assert!(told.counted && told.state == TaskState::Settled);
    let (how, said, closing) = settled(&mut t, ask);
    assert_eq!(
        (how, closing.as_ref()),
        (Some(Settled::InWords), Some(&answer))
    );
    assert_eq!(
        (said.len(), &said[0].evidence, said[0].counted),
        (1, &vec![ask], true)
    );
    // The cutoff of a settled ask is not due any more.
    let cutoff = jobs::ASK_CUTOFF;
    let due = t.v.rows_and_reopen();
    assert!(
        due.iter()
            .all(|(key, _)| key.table.as_str() != "schedule.due"
                || !holds(&key.key, cutoff.as_str().as_bytes()))
    );
    // A later word is kept and changes nothing.
    let later: Answered = t.call(
        Some(&iris),
        verbs::ANSWER,
        &says(ask, "", vec![], Some("or not")),
    );
    let (how, said, closing) = settled(&mut t, ask);
    assert_eq!(
        (later.counted, how, said.len(), closing),
        (false, Some(Settled::InWords), 2, Some(answer))
    );

    // Own words settle a first answer alone, and never a consult or a withdrawn ask.
    let all = Some(Decide::All { answer: "A".into() });
    let most = Some(Decide::AtLeast {
        count: 1,
        answer: "B".into(),
    });
    for decide in [all, most, None] {
        let ask = t.ask(question(&OPTIONS, &[by], decide, until));
        let own = says(ask, "", vec![], Some(TEXT));
        assert_eq!(
            t.no(Some(&iris), verbs::ANSWER, &own),
            words::NO_SUCH_OPTION
        );
    }
    let what = "which?".into();
    let consult = ConsultArgs {
        task: None,
        what,
        context: vec![],
        who: by,
        until: None,
    };
    let consult: Asked = t.call(None, verbs::CONSULT, &consult);
    let own = says(consult.ask, "", vec![], Some(TEXT));
    assert_eq!(
        t.no(Some(&iris), verbs::ANSWER, &own),
        words::NO_SUCH_OPTION
    );
    let gone = t.ask(question(&OPTIONS, &[by], first(), until));
    t.moved(None, verbs::ASK_WITHDRAW, &of(gone));
    let own = says(gone, "", vec![], Some(TEXT));
    assert_eq!(
        t.no(Some(&iris), verbs::ANSWER, &own),
        words::NOT_IN_THAT_STATE
    );

    // The Owner's answer for them: his words, and the one option where there is no other.
    for (options, option, how) in [
        (&["A"][..], "A", Settled::Decided { option: "A".into() }),
        (&OPTIONS, "", Settled::InWords),
    ] {
        let ask = t.ask(question(options, &[by], first(), until));
        t.steer(&SteerArgs::Answer {
            ask,
            text: TEXT.into(),
        });
        let (told, said, closing) = settled(&mut t, ask);
        assert_eq!((told, said[0].option.as_str()), (Some(how), option));
        assert_eq!(closing.unwrap().text, TEXT);
    }

    // The three fields of an older caller: an option and its evidence, with no closing text.
    let ask = t.ask(question(&OPTIONS, &[by], first(), until));
    let old = (ask, "B".to_string(), vec![ask]);
    let now = says(ask, "B", vec![ask], None);
    assert_eq!(
        (decode::<AnswerArgs>(&bytes(&old)), bytes(&old)),
        (now.clone(), bytes(&now))
    );
    let _: Answered = t.call(Some(&iris), verbs::ANSWER, &old);
    let (how, _, closing) = settled(&mut t, ask);
    assert_eq!(
        (how, closing),
        (Some(Settled::Decided { option: "B".into() }), None)
    );
}

/// At its very "until" an answer counts; a millisecond later the ask settles by its default and the word is kept
/// uncounted, though the cutoff's job has not run.
#[test]
fn tasks_answer_own_words_respects_until_cutoff() {
    let mut t = Tasks::open();
    let iris = t.member("Iris");
    let branch = DefaultBranch::Hold;
    for (late, how) in [(0, Settled::InWords), (1, Settled::ByDefault { branch })] {
        let until = Moment(t.v.now() + HOUR);
        let ask = t.ask(question(
            &OPTIONS,
            &[who(&iris)],
            Some(Decide::First),
            Some(until),
        ));
        // The call moves the clock ten milliseconds on.
        t.v.machine.at(until.0 + late - 10);
        let own = says(ask, "", vec![ask], Some(TEXT));
        let told: Answered = t.call(Some(&iris), verbs::ANSWER, &own);
        assert_eq!((told.state, told.counted), (TaskState::Settled, late == 0));
        let (settled, said, closing) = settled(&mut t, ask);
        assert_eq!((settled, said[0].counted), (Some(how), late == 0));
        assert_eq!(
            closing.map(|one| one.text),
            (late == 0).then(|| TEXT.to_string())
        );
        let before = t.stored();
        t.v.tick_after(HOUR);
        assert_eq!(t.stored(), before);
    }
}
