//! The lane's legacy questions in the vault (row record-and-project-lane-questions). A q-numbered question of the
//! lane's table, kept as a task the way `tools/m2/lane.sh import` writes one (its line the row's id, its brief's
//! objective the question, its limits what it is about, its done means the default and the answer, held for nobody),
//! goes through its ask, an accepted edit, its answer in ONE act of `tasks.steer` (`AnswerLegacyQuestion`, the form's
//! tag 10) against the brief revision the answering seat read, a reopen and a reopen of the vault: its asker, its
//! answering seat, what it is about, its order, its default and its answer whole are kept, and each event once. The
//! genuine asks are read apart, with `tasks.questions` in the order of their ids, and never stand in the build list.
//! The repository's side of it is the dormant adapter tools/m2/lane_questions.py, which projects the vault's reads of
//! these onto a private copy of the lane's table (the vault the record: accepted facts only, each event once, a stop
//! at any ambiguity, the lane's table never written); tools/m2/check-vault-questions.sh checks it on a q204-shaped copy.

use core_gate::types::ReceiptEnd;
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Row, RowKey};
use pack_tasks::forms::*;
use pack_tasks::{body, declaration, kinds, verbs, words};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use serde::Serialize;

const QUESTION: &str =
    "Which bearing goes into the row parts?\nSteel holds the load; ceramic runs cooler.";
const EDITED: &str =
    "Which bearing goes into the row parts, steel or ceramic?\nThe second shift runs them hot.";
const ABOUT: &str =
    "a question of the lane's table about parts: answered by the Owner, never taken";
const DEFAULT: &str = "steel";

fn project() -> Place {
    Place::whole_world(Id::of(
        Purpose::new("tasks.tests.lane_questions"),
        &[b"project"],
    ))
}

/// The vault with the pack, the asker and a builder members of the project, and the seat that steers the table:
/// the power `tasks.dispatch` at the project, given by the Owner.
fn table() -> (Vault, LetIn, LetIn, LetIn) {
    let mut v = Vault::open(Build::default().with_pack(declaration(), body()));
    v.install(&declaration());
    let asker = v.let_in("Asker", Some(project()));
    let seat = v.let_in("Look", Some(project()));
    let builder = v.let_in("Builder", Some(project()));
    v.give(
        Holder::person(seat.person),
        None,
        &[verbs::DISPATCH],
        Reach::At(project()),
    );
    // The seat's steering is done at once, not held for the Owner's word (the lane's seats are not asked either).
    v.never_ask_for_reversible_work();
    (v, asker, seat, builder)
}

/// A q-numbered question of the lane's table as the import writes it: open, never to take, the default its first
/// done means and its answer, empty while it is open, the second; found again by the caller's key of its row.
fn legacy_question(line: &str) -> CreateArgs {
    CreateArgs {
        brief: Brief {
            objective: QUESTION.into(),
            intent: "unblocks step 7".into(),
            limits: vec![ABOUT.into()],
            done_means: vec![DEFAULT.into(), String::new()],
            ..Brief::default()
        },
        open_to_take: Some(false),
        caller_key: Some(format!("lane row {line}").into_bytes()),
        ..CreateArgs::line(line)
    }
}

/// The answer whole: many lines, words of other scripts, well past a line or a screen.
fn full_answer() -> String {
    let mut answer = String::from("ceramic: the row parts run hot under the second shift.\n");
    for line in 1..=60 {
        answer.push_str(&format!(
            "{line}: the ceramic bearing stays; Lager {line} bleibt kühl, 軸受 {line}.\n"
        ));
    }
    answer
}

fn answer(task: Id, expected_revision: u32, answer: &str) -> SteerArgs {
    let answer = answer.to_string();
    SteerArgs::AnswerLegacyQuestion {
        task,
        expected_revision,
        answer,
    }
}

/// The rows and the events as stored: every row of the pack's own tables and every entity row (a task's line, its
/// wiring and its brief's revisions). The vault is open again after.
fn recorded(v: &mut Vault) -> Vec<(RowKey, Row)> {
    let rows = v.stored_rows();
    v.reopen();
    let kept = |key: &RowKey| key.table.as_str().starts_with("tasks.") || key.table == TABLE_ENTITY;
    rows.into_iter().filter(|(key, _)| kept(key)).collect()
}

/// What a reader is given of a question: the task, its history and its newest brief with the task's order.
fn read(v: &mut Vault, task: Id) -> (TaskSeen, TriesSeen, BriefSeen) {
    let seen = v.owner(verbs::GET, &TaskRef { task }, project());
    let history = v.owner(verbs::TRIES, &TaskRef { task }, project());
    (seen, history, brief(v, task, 0))
}

fn brief(v: &mut Vault, task: Id, revision: u32) -> BriefSeen {
    v.owner(verbs::BRIEF, &BriefRef { task, revision }, project())
}

fn steered(v: &mut Vault, who: &LetIn, args: &SteerArgs) -> Steered {
    let (output, receipt) = done(
        v.call_as(&who.key, verbs::STEER, args, project()),
        &verbs::STEER,
    );
    assert_eq!(receipt.end, ReceiptEnd::Applied);
    decode(&output)
}

/// The refusal word of a steering call.
fn steer_refused(v: &mut Vault, who: &LetIn, args: &SteerArgs) -> String {
    refused(v.call_as(&who.key, verbs::STEER, args, project()))
        .word
        .as_str()
        .to_string()
}

/// The tables of the rows `after` holds that `before` did not hold as they are.
fn written(before: &[(RowKey, Row)], after: &[(RowKey, Row)]) -> Vec<String> {
    let mut tables: Vec<String> = after
        .iter()
        .filter(|row| !before.contains(row))
        .map(|(key, _)| key.table.as_str().to_string())
        .collect();
    tables.sort();
    tables
}

#[test]
fn a_legacy_question_keeps_its_ask_edit_answer_reopen_and_authors() {
    let (mut v, asker, seat, builder) = table();
    let (by_asker, by_seat): (Id, Id) = (asker.person.into(), seat.person.into());
    // The ask: the question as the import writes it, its order as the import's second pass sets it.
    let made: Created = v.done_by(
        Some(asker.key),
        verbs::CREATE,
        &legacy_question("q204"),
        project(),
    );
    let q = made.task;
    let order = ReviseArgs {
        priority: Some(3),
        ..ReviseArgs::of(q)
    };
    let ordered: Revised = v.done_by(Some(asker.key), verbs::REVISE, &order, project());
    assert_eq!(ordered.revision, 1);
    // The edit: the asker's accepted edit of the question is the brief's second revision.
    let edit = ReviseArgs {
        objective: Some(EDITED.into()),
        ..ReviseArgs::of(q)
    };
    let edited: Revised = v.done_by(Some(asker.key), verbs::REVISE, &edit, project());
    assert_eq!(edited.revision, 2);
    let asked = read(&mut v, q);
    assert_eq!(
        (asked.2.newest, asked.2.priority, asked.0.state),
        (2, Some(3), TaskState::Open)
    );
    let stood = recorded(&mut v);
    let text = full_answer();

    // Refused, each leaving the question, its answer and its row's events as they stood: one without the steering
    // power; a stale revision (0, and the revision before the edit); a blank answer; and the ask's own answer, which
    // settles an ask and no such task.
    assert_eq!(
        steer_refused(&mut v, &builder, &answer(q, 2, &text)),
        core_grant::words::MISSING_POWER.as_str()
    );
    assert_eq!(
        steer_refused(&mut v, &seat, &answer(q, 0, &text)),
        words::MOVED_SINCE_READ.as_str()
    );
    assert_eq!(
        steer_refused(&mut v, &seat, &answer(q, 1, &text)),
        words::MOVED_SINCE_READ.as_str()
    );
    assert_eq!(
        steer_refused(&mut v, &seat, &answer(q, 2, "  ")),
        words::INPUT_UNREADABLE.as_str()
    );
    let ask_answer = SteerArgs::Answer {
        ask: q,
        text: text.clone(),
    };
    assert_eq!(
        steer_refused(&mut v, &seat, &ask_answer),
        words::NO_SUCH_TASK.as_str()
    );
    assert_eq!(read(&mut v, q), asked);
    assert_eq!(recorded(&mut v), stood);

    // The answer: ONE act writes the brief's next revision (the entity row written again), the result and the Closed
    // fact that make it the task's closing result, and nothing else.
    let reply = steered(&mut v, &seat, &answer(q, 2, &text));
    let at = Moment(v.now());
    assert_eq!(
        reply,
        Steered {
            task: q,
            state: TaskState::Done,
            ordered: vec![]
        }
    );
    let after = recorded(&mut v);
    let mut once = vec![
        TABLE_ENTITY.as_str().to_string(),
        kinds::FACT.as_str().to_string(),
        kinds::RESULT.as_str().to_string(),
    ];
    once.sort();
    assert_eq!(written(&stood, &after), once);
    assert_eq!(
        written(&after, &stood),
        vec![TABLE_ENTITY.as_str().to_string()]
    );
    let new_rows: Vec<&(RowKey, Row)> = after.iter().filter(|row| !stood.contains(row)).collect();
    let basis_of = |table: &str| {
        new_rows
            .iter()
            .find(|(key, _)| key.table.as_str() == table)
            .map(|(_, row)| row.stamp.basis)
            .expect("expected row written in the answering act")
    };
    let entity_basis = basis_of(TABLE_ENTITY.as_str());
    assert_eq!(entity_basis, basis_of(kinds::FACT.as_str()));
    assert_eq!(entity_basis, basis_of(kinds::RESULT.as_str()));

    // The question as edited, what it is about, its default and order are kept, the answer is written whole, under
    // the seat's name, and the asker stays its asker.
    let (seen, history, newest) = read(&mut v, q);
    let mut answered = asked.2.brief.clone();
    answered.done_means = vec![DEFAULT.into(), text.clone()];
    assert_eq!(
        (newest.revision, newest.newest, newest.priority),
        (3, 3, Some(3))
    );
    assert_eq!(newest.brief, answered);
    assert_eq!(
        (answered.objective.as_str(), answered.limits.clone()),
        (EDITED, vec![ABOUT.to_string()])
    );
    assert_eq!(brief(&mut v, q, 2).brief, asked.2.brief);
    assert_eq!(
        (
            seen.line.as_str(),
            seen.state,
            seen.owner,
            seen.open_to_take
        ),
        ("q204", TaskState::Done, Some(by_asker), false)
    );
    let result = ResultSeen {
        outcome: Outcome::Done,
        text: format!("answered: {text}"),
        attempt: None,
        by: by_seat,
        behind: None,
        judged: None,
    };
    assert_eq!(seen.result, Some(result));
    assert_eq!(
        (history.made_by, history.tries.len(), history.results.len()),
        (Some(by_asker), 0, 1)
    );
    let entry = &history.results[0];
    assert_eq!(
        (entry.by, entry.at, entry.closes, entry.text.clone()),
        (by_seat, at, true, format!("answered: {text}"))
    );

    // Answered once: a second answer, even against the newest revision, is refused and writes nothing.
    assert_eq!(
        steer_refused(&mut v, &seat, &answer(q, 3, "ceramic")),
        words::NOT_IN_THAT_STATE.as_str()
    );
    assert_eq!(recorded(&mut v), after);

    // The reopen: the row opens again, its asker, the newest revision with the answer and the answering seat kept;
    // the answer's result is set aside, never changed.
    let left = SteerArgs::Reopen {
        task: q,
        left: "the parts changed: answer again".into(),
    };
    assert_eq!(steered(&mut v, &seat, &left).state, TaskState::Open);
    let (open, reopened, newest) = read(&mut v, q);
    assert_eq!(
        (open.state, open.owner, open.result.clone()),
        (TaskState::Open, Some(by_asker), None)
    );
    assert_eq!(
        (newest.newest, newest.priority, newest.brief.clone()),
        (3, Some(3), answered.clone())
    );
    assert_eq!(reopened.results.len(), 1);
    let kept = &reopened.results[0];
    assert_eq!(
        (kept.by, kept.at, kept.text.clone(), kept.closes),
        (by_seat, at, format!("answered: {text}"), false)
    );
    assert!(kept.set_aside.is_some());

    // A reopen of the vault, then the same read twice: every event once, nothing duplicated.
    let held = recorded(&mut v);
    v.reopen();
    assert_eq!(
        read(&mut v, q),
        (open.clone(), reopened.clone(), newest.clone())
    );
    assert_eq!(read(&mut v, q), (open, reopened, newest));
    assert_eq!(recorded(&mut v), held);

    // Answered again against the newest revision alone: the revision before it is stale now.
    assert_eq!(
        steer_refused(&mut v, &seat, &answer(q, 2, "ceramic")),
        words::MOVED_SINCE_READ.as_str()
    );
    assert_eq!(
        steered(&mut v, &seat, &answer(q, 3, "ceramic, again")).state,
        TaskState::Done
    );
    let (seen, history, newest) = read(&mut v, q);
    assert_eq!(
        (
            newest.newest,
            newest.priority,
            newest.brief.done_means.clone()
        ),
        (
            4,
            Some(3),
            vec![DEFAULT.to_string(), "ceramic, again".to_string()]
        )
    );
    assert_eq!(
        (seen.owner, seen.result.map(|result| result.by)),
        (Some(by_asker), Some(by_seat))
    );
    assert_eq!(
        history
            .results
            .iter()
            .map(|entry| entry.closes)
            .collect::<Vec<_>>(),
        vec![false, true]
    );
}

/// A genuine ask about a row, by the builder, to the Owner.
fn ask(v: &mut Vault, builder: &LetIn, row: Id, what: &str) -> Id {
    let owner = v.owner_person().into();
    let option = AskOption {
        id: "go".into(),
        then: "go on".into(),
    };
    let spec = AskSpec {
        what: what.into(),
        options: vec![option],
        rec: None,
        who: vec![owner],
        need: 0,
        decide: Some(Decide::First),
        until: None,
        default: DefaultBranch::Proceed,
        consult: false,
        about: None,
    };
    let asked: Asked = v.done_by(
        Some(builder.key),
        verbs::ASK,
        &AskArgs {
            task: Some(row),
            spec,
        },
        project(),
    );
    asked.ask
}

#[test]
fn genuine_asks_are_read_apart_in_ask_id_order_and_never_as_build_rows() {
    let (mut v, _, seat, builder) = table();
    let open = |line: &str| CreateArgs {
        open_to_take: Some(true),
        ..CreateArgs::line(line)
    };
    let row: Created = v.owner(verbs::CREATE, &open("parts"), project());
    let frame: Created = v.owner(verbs::CREATE, &open("frame"), project());
    let q: Created = v.owner(verbs::CREATE, &legacy_question("q204"), project());
    // The builder takes its row and asks about it, twice.
    let took: Moved = v.done_by(
        Some(builder.key),
        verbs::TAKE,
        &TaskRef { task: row.task },
        project(),
    );
    assert_eq!(took.state, TaskState::Taken);
    let asks = [
        ask(&mut v, &builder, row.task, "Which way first?"),
        ask(&mut v, &builder, row.task, "And after that?"),
    ];
    let mut by_id = asks.to_vec();
    by_id.sort();

    // The asks alone, in the order of their ids, each with the row it is about and its asker; the legacy question
    // is no ask.
    let all = QuestionsArgs {
        asker: None,
        open_only: false,
    };
    let questions: QuestionsSeen = v.owner(verbs::QUESTIONS, &all, project());
    assert_eq!(
        questions
            .questions
            .iter()
            .map(|seen| seen.ask)
            .collect::<Vec<_>>(),
        by_id
    );
    let builder_id: Id = builder.person.into();
    assert!(
        questions
            .questions
            .iter()
            .all(|seen| seen.row == Some(row.task) && seen.asker == Some(builder_id))
    );
    assert!(
        questions
            .questions
            .iter()
            .all(|seen| seen.row_line.as_deref() == Some("parts"))
    );

    // The build list holds the open build row alone (the other is taken): neither an ask nor the legacy question
    // stands in it.
    let next = ListArgs {
        ready_only: true,
        ..ListArgs::default()
    };
    let list: TasksSeen = v.owner(verbs::LIST, &next, project());
    assert_eq!(
        list.tasks
            .iter()
            .map(|(_, seen)| seen.task)
            .collect::<Vec<_>>(),
        vec![frame.task]
    );

    // The legacy answer settles no ask; the ask's own answer still settles it, and the legacy question stays open.
    assert_eq!(
        steer_refused(&mut v, &seat, &answer(by_id[0], 0, "go")),
        words::NOT_IN_THAT_STATE.as_str()
    );
    let settle = SteerArgs::Answer {
        ask: by_id[0],
        text: "go on, the long way".into(),
    };
    assert_eq!(steered(&mut v, &seat, &settle).state, TaskState::Settled);
    let questions: QuestionsSeen = v.owner(verbs::QUESTIONS, &all, project());
    let first = &questions.questions[0];
    assert_eq!((first.ask, first.state), (by_id[0], TaskState::Settled));
    let settled = first.answer.clone().map(|answer| (answer.text, answer.by));
    assert_eq!(
        settled,
        Some(("go on, the long way".to_string(), seat.person.into()))
    );
    assert_eq!(questions.questions[1].state, TaskState::Asked);
    let still: TaskSeen = v.owner(verbs::GET, &TaskRef { task: q.task }, project());
    assert_eq!((still.state, still.result), (TaskState::Open, None));
}

/// Written as `written` and read back as `args`, byte for byte.
fn same_bytes<T: Serialize>(written: T, args: SteerArgs) {
    let bytes = postcard::to_allocvec(&written).unwrap();
    assert_eq!(postcard::to_allocvec(&args).unwrap(), bytes, "{args:?}");
    assert_eq!(decode::<SteerArgs>(&bytes), args);
}

#[test]
fn the_legacy_answer_is_tag_ten_and_tags_zero_to_nine_stay() {
    let id = |what: &[u8]| Id::of(Purpose::new("tasks.tests.lane_questions"), &[what]);
    let (task, other) = (id(b"task"), id(b"other"));
    let row = SteerRow {
        line: "parts".into(),
        brief: Brief::default(),
        waits_on: vec![other],
        open_to_take: true,
    };
    let change = SteerChange {
        task,
        line: Some("q204".into()),
        objective: None,
        done_means: None,
        waits_on: None,
        open_to_take: Some(false),
    };
    let kind = TryDisposition::Continued;
    let means = vec![DEFAULT.to_string(), "ceramic".to_string()];
    same_bytes((0u8, row.clone()), SteerArgs::Add(row.clone()));
    same_bytes((1u8, change.clone()), SteerArgs::Change(change));
    same_bytes(
        (2u8, task, Placing::After(other)),
        SteerArgs::Order {
            task,
            to: Placing::After(other),
        },
    );
    same_bytes(
        (3u8, task, "closed"),
        SteerArgs::Close {
            task,
            reason: "closed".into(),
        },
    );
    same_bytes(
        (4u8, task, "left"),
        SteerArgs::Reopen {
            task,
            left: "left".into(),
        },
    );
    same_bytes(
        (5u8, other, "go"),
        SteerArgs::Answer {
            ask: other,
            text: "go".into(),
        },
    );
    same_bytes(
        (6u8, row.clone(), Placing::First),
        SteerArgs::AddAt {
            row,
            to: Placing::First,
        },
    );
    same_bytes(
        (7u8, task, other, kind, "go"),
        SteerArgs::DisposeTry {
            task,
            attempt: other,
            kind,
            reason: "go".into(),
        },
    );
    same_bytes((8u8, task, other), SteerArgs::Resume { task, pause: other });
    let close = SteerArgs::CloseWithDone {
        task,
        reason: "answered: ceramic".into(),
        done_means: means.clone(),
    };
    same_bytes((9u8, task, "answered: ceramic", means), close);
    let text = full_answer();
    same_bytes((10u8, task, 2u32, text.as_str()), answer(task, 2, &text));
    same_bytes((10u8, task, 0u32, ""), answer(task, 0, ""));
}

#[test]
fn single_default_and_non_q_task_rules_and_steer_declaration() {
    let decl = declaration();
    let steer = decl
        .verbs
        .iter()
        .find(|v| v.name == verbs::STEER)
        .expect("tasks.steer verb declared");
    assert_eq!(
        (
            steer.name.clone(),
            steer.power.clone(),
            steer.input.clone(),
            steer.output.clone()
        ),
        (
            verbs::STEER,
            verbs::DISPATCH,
            names::STEER_ARGS,
            names::STEERED
        )
    );

    let (mut v, asker, seat, _) = table();
    let single_default = CreateArgs {
        brief: Brief {
            objective: QUESTION.into(),
            limits: vec![ABOUT.into()],
            done_means: vec![DEFAULT.into()],
            ..Brief::default()
        },
        open_to_take: Some(false),
        ..CreateArgs::line("q205")
    };
    let made: Created = v.done_by(Some(asker.key), verbs::CREATE, &single_default, project());
    assert_eq!(
        steered(&mut v, &seat, &answer(made.task, 1, "ceramic")).state,
        TaskState::Done
    );
    assert_eq!(
        brief(&mut v, made.task, 0).brief.done_means,
        vec![DEFAULT.to_string(), "ceramic".to_string()]
    );

    let non_q = CreateArgs {
        brief: Brief {
            objective: QUESTION.into(),
            done_means: vec![DEFAULT.into(), String::new()],
            ..Brief::default()
        },
        open_to_take: Some(false),
        ..CreateArgs::line("parts")
    };
    let other: Created = v.done_by(Some(asker.key), verbs::CREATE, &non_q, project());
    let before = recorded(&mut v);
    assert_eq!(
        steer_refused(&mut v, &seat, &answer(other.task, 1, "ceramic")),
        words::NOT_IN_THAT_STATE.as_str()
    );
    assert_eq!(recorded(&mut v), before);
}
