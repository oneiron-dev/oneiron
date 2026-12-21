//! Answering through the Gate, including old callers that send only an option and evidence.
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Row, RowKey};
use pack_tasks::ask_rule::ASK_LIMITS;
use pack_tasks::forms::{
    AnswerArgs, Answered, AskArgs, AskOption, AskSpec, Asked, ConsultArgs, Decide, DefaultBranch,
    Moved, QuestionAnswer, QuestionsArgs, QuestionsSeen, Settled, SteerArgs, Steered, TaskRef,
    TaskSeen, TaskState, WordSeen,
};
use pack_tasks::{body, declaration, jobs, kinds, receipts, verbs, words};
use proofs_host::{Build, LetIn, Vault};
use std::collections::BTreeMap;

fn project() -> Place {
    Place::whole_world(Id::of(Purpose::new("tasks.tests"), &[b"answers"]))
}

fn ask(v: &mut Vault, who: Id, options: &[&str], decide: Option<Decide>) -> Id {
    let spec = AskSpec {
        what: "Which route?".into(),
        options: options
            .iter()
            .map(|&id| AskOption {
                id: id.into(),
                then: format!("take {id}"),
            })
            .collect(),
        rec: None,
        who: vec![who],
        need: 0,
        decide,
        until: Some(Moment(v.now() + 60_000)),
        default: DefaultBranch::Hold,
        consult: false,
        about: None,
    };
    let asked: Asked = v.owner(verbs::ASK, &AskArgs { task: None, spec }, project());
    assert_eq!(asked.state, TaskState::Asked);
    asked.ask
}

fn settled(v: &mut Vault, task: Id, how: Settled) -> Vec<WordSeen> {
    let seen: TaskSeen = v.owner(verbs::GET, &TaskRef { task }, project());
    assert_eq!(seen.state, TaskState::Settled);
    let ask = seen.ask.unwrap();
    assert_eq!(ask.settlement, Some(how));
    ask.words
}

fn answer(v: &mut Vault, ask: Id) -> Option<QuestionAnswer> {
    let args = QuestionsArgs {
        asker: None,
        open_only: false,
    };
    let seen: QuestionsSeen = v.owner(verbs::QUESTIONS, &args, project());
    seen.questions
        .into_iter()
        .find(|q| q.ask == ask)
        .unwrap()
        .answer
}

fn cutoff(key: &RowKey) -> bool {
    key.table.as_str() == "schedule.due"
        && key.key.split(|&byte| byte == 0).next() == Some(jobs::ASK_CUTOFF.as_str().as_bytes())
}

fn rows(v: &mut Vault) -> BTreeMap<RowKey, Row> {
    let stored = v.stored_rows();
    v.reopen();
    stored
        .into_iter()
        .filter(|(key, _)| {
            key.table == TABLE_ENTITY || key.table.as_str().starts_with("tasks.") || cutoff(key)
        })
        .collect()
}

fn refused(v: &mut Vault, caller: LetIn, args: &AnswerArgs, expected: Name) {
    let before = rows(v);
    match v.call_as(&caller.key, verbs::ANSWER, args, project()) {
        CallAnswer::Refused { refusal, .. } => assert_eq!(refusal.word, expected),
        other => panic!("expected {expected}, got {other:?}"),
    }
    assert_eq!(rows(v), before);
}

#[test]
fn tasks_answer_in_own_words() {
    let mut v = Vault::open(Build::default().with_pack(declaration(), body()));
    v.install(&declaration());
    let invited = v.let_in("Iris", Some(project()));
    let other = v.let_in("Remy", Some(project()));
    let by: Id = invited.person.into();
    let owner: Id = v.owner_person().into();
    let options = &["A", "B", "C"];
    let first = ask(&mut v, by, options, Some(Decide::First));
    let text = "use option C with notes";
    let in_words = |ask, text: &str| AnswerArgs {
        ask,
        option: String::new(),
        evidence: Vec::new(),
        text: Some(text.into()),
    };
    let args = AnswerArgs {
        evidence: vec![first, owner],
        ..in_words(first, text)
    };
    let encoded = postcard::to_allocvec(&args).unwrap();
    assert_eq!(postcard::from_bytes::<AnswerArgs>(&encoded).unwrap(), args);
    assert_eq!(postcard::to_allocvec(&Settled::InWords).unwrap(), [6]);

    refused(&mut v, other, &args, words::NOT_ASKED);
    refused(
        &mut v,
        invited,
        &in_words(first, "   "),
        words::INPUT_UNREADABLE,
    );
    let too_long = format!("{}é", "x".repeat(ASK_LIMITS.text_bytes - 1));
    refused(
        &mut v,
        invited,
        &in_words(first, &too_long),
        words::INPUT_TOO_LARGE,
    );
    let both = AnswerArgs {
        option: "C".into(),
        ..args.clone()
    };
    refused(&mut v, invited, &both, words::ASK_MALFORMED);

    let before = rows(&mut v);
    assert!(before.keys().any(cutoff));
    let call = v.call_as(&invited.key, verbs::ANSWER, &args, project());
    let at = Moment(v.now());
    let CallAnswer::Done { output, receipt } = call else {
        panic!("{call:?}")
    };
    assert_eq!(receipt.word, Some(receipts::SETTLED));
    let counted = Answered {
        ask: first,
        state: TaskState::Settled,
        counted: true,
    };
    assert_eq!(postcard::from_bytes::<Answered>(&output).unwrap(), counted);
    let closed = rows(&mut v);
    assert!(!closed.keys().any(cutoff));
    let added: Vec<_> = closed
        .iter()
        .filter(|(key, _)| !before.contains_key(*key))
        .collect();
    assert_eq!(added.len(), 4);
    for kind in [kinds::ANSWER, kinds::RESULT, kinds::FACT, kinds::SETTLEMENT] {
        assert!(
            added
                .iter()
                .any(|(key, row)| key.table == kind && row.stamp.basis == added[0].1.stamp.basis)
        );
    }
    let word = WordSeen {
        by,
        option: String::new(),
        evidence: args.evidence,
        counted: true,
    };
    assert_eq!(settled(&mut v, first, Settled::InWords), [word.clone()]);
    let closing = Some(QuestionAnswer {
        text: text.into(),
        by,
        at,
    });
    assert_eq!(answer(&mut v, first), closing);

    let later: Answered = v.done_by(
        Some(invited.key),
        verbs::ANSWER,
        &in_words(first, "on second thought"),
        project(),
    );
    assert_eq!(
        later,
        Answered {
            counted: false,
            ..counted
        }
    );
    let after = rows(&mut v);
    assert_eq!(after.len(), closed.len() + 1);
    assert!(closed.iter().all(|(key, row)| after.get(key) == Some(row)));
    let said = settled(&mut v, first, Settled::InWords);
    assert_eq!(said.len(), 2);
    assert!(said.contains(&word));
    assert!(said.contains(&WordSeen {
        counted: false,
        evidence: vec![],
        ..word
    }));
    assert_eq!(answer(&mut v, first), closing);

    for decide in [
        Some(Decide::All { answer: "A".into() }),
        Some(Decide::AtLeast {
            count: 1,
            answer: "B".into(),
        }),
        None,
    ] {
        let id = ask(&mut v, by, options, decide);
        refused(&mut v, invited, &in_words(id, text), words::NO_SUCH_OPTION);
    }
    let consult = ConsultArgs {
        task: None,
        what: "Which route?".into(),
        context: vec![],
        who: by,
        until: None,
    };
    let asked: Asked = v.owner(verbs::CONSULT, &consult, project());
    refused(
        &mut v,
        invited,
        &in_words(asked.ask, text),
        words::NO_SUCH_OPTION,
    );
    let task = ask(&mut v, by, options, Some(Decide::First));
    let _: Moved = v.owner(verbs::ASK_WITHDRAW, &TaskRef { task }, project());
    refused(
        &mut v,
        invited,
        &in_words(task, text),
        words::NOT_IN_THAT_STATE,
    );

    for (ids, option, how) in [
        (&["A"][..], "A", Settled::Decided { option: "A".into() }),
        (&options[..], "", Settled::InWords),
    ] {
        let id = ask(&mut v, by, ids, Some(Decide::First));
        let steer = SteerArgs::Answer {
            ask: id,
            text: text.into(),
        };
        let steered: Steered = v.owner(verbs::STEER, &steer, project());
        let at = Moment(v.now());
        assert_eq!((steered.task, steered.state), (id, TaskState::Settled));
        assert_eq!(
            settled(&mut v, id, how),
            [WordSeen {
                by: owner,
                option: option.into(),
                evidence: vec![],
                counted: true
            }]
        );
        assert_eq!(
            answer(&mut v, id),
            Some(QuestionAnswer {
                text: text.into(),
                by: owner,
                at
            })
        );
    }

    // The three-field encoding still goes through the Gate as an option, with no closing text.
    let id = ask(&mut v, by, options, Some(Decide::First));
    let old = (id, String::from("B"), vec![first]);
    let bytes = postcard::to_allocvec(&old).unwrap();
    let current = AnswerArgs {
        ask: id,
        option: "B".into(),
        evidence: vec![first],
        text: None,
    };
    assert_eq!(postcard::from_bytes::<AnswerArgs>(&bytes).unwrap(), current);
    assert_eq!(postcard::to_allocvec(&current).unwrap(), bytes);
    let reply: Answered = v.done_by(Some(invited.key), verbs::ANSWER, &old, project());
    assert_eq!(reply, Answered { ask: id, ..counted });
    assert_eq!(
        settled(&mut v, id, Settled::Decided { option: "B".into() }),
        [WordSeen {
            by,
            option: "B".into(),
            evidence: vec![first],
            counted: true
        }]
    );
    assert_eq!(answer(&mut v, id), None);
}
