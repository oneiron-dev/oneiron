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
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use pack_tasks::forms::*;
use pack_tasks::{body, declaration, verbs};
use proofs_host::{Build, LetIn, Vault, decode, done};
use serde::Serialize;

const QUESTION: &str =
    "Which bearing goes into the row parts?\nSteel holds the load; ceramic runs cooler.";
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
