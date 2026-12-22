//! The task table's cut `T` and the evidence `tasks.steer` `Carry` keeps, through the installed declaration, the
//! host's walked forms and the Gate, on a fresh disposable vault that reaches no outside service.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::{ActInput, CompiledBody, FormNames};
use host_home as _;
use host_node::forms::Forms;
use pack_tasks::forms::*;
use pack_tasks::{body, declaration, kinds, verbs, words};
use proofs_host::{Build, Vault, decode, done, refused};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// The source's detail as canonical JSON text: every non-native fact, its numbers exactly as the source wrote them.
const DETAIL: &str = concat!(
    r#"{"aliases":[{"name":"old-name","person":"Ann","unit":"north"}],"answered_by":"Bea","#,
    r#""asked_by":"Zed","attempt":"A","branch":"row/41","commit":"after","#,
    r#""created":"2024-10-27T03:33:20Z","default":"hold","head":"before","notes":["note"],"#,
    r#""position":0.0000000000000000000210,"refused_start":"late","retained_holder":"Ann","#,
    r#""session":"winter","session_id":"s","steps":9007199254740993,"take_first":true,"#,
    r#""task_kind":"build","updated":"2024-10-27T03:33:21Z"}"#,
);

fn id(label: &[u8]) -> Id {
    Id::of(Purpose::new("tasks.test.evidence"), &[label])
}

fn place() -> Place {
    Place::whole_world(id(b"table"))
}

/// The source of the first task's history: an id bound to its import manifest.
fn source() -> Id {
    id(b"manifest kit-41")
}

fn keys(value: &Value) -> BTreeSet<&str> {
    value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect()
}

fn installed() -> (Vault, Forms) {
    let decl = declaration();
    assert_eq!(decl.pin(), body().pin());
    let mut names = FormNames::default();
    pack_tasks::forms(&mut names);
    names.against(&decl).unwrap();
    let core = core_gate::tables::core_decl().unwrap();
    let forms = Forms::of(&core, std::slice::from_ref(&decl), &[pack_tasks::forms]);
    let mut v = Vault::open(Build::default().with_pack(decl.clone(), body()));
    v.install(&decl);
    v.close();
    let view = v.machine.closed_store().snapshot();
    core_gate::tables::build_tables(&core, &[decl], &view).unwrap();
    v.reopen();
    (v, forms)
}

/// A call whose JSON and positional forms agree both ways.
fn named<T: Serialize, R: DeserializeOwned + Serialize>(
    v: &mut Vault,
    forms: &Forms,
    verb: Name,
    arg: &T,
) -> R {
    let json = serde_json::to_string(arg).unwrap();
    let args = forms.args(&verb, &json, None).unwrap().unwrap();
    assert_eq!(args, postcard::to_allocvec(arg).unwrap());
    let frame = ActInput {
        args,
        ..Default::default()
    };
    let (output, _) = done(v.owner_frame(verb.clone(), frame, place()), &verb);
    let reply: R = decode(&output);
    assert_eq!(forms.output(&verb, &output).unwrap(), json!(reply));
    reply
}

/// A call as a line at the door: its JSON arguments in, its output's JSON out.
fn line(v: &mut Vault, forms: &Forms, verb: &Name, args: Value) -> Value {
    let args = forms.args(verb, &args.to_string(), None).unwrap().unwrap();
    let frame = ActInput {
        args,
        ..Default::default()
    };
    let (output, _) = done(v.owner_frame(verb.clone(), frame, place()), verb);
    forms.output(verb, &output).unwrap()
}

/// `tasks.list` as a line, unfiltered: the ordinary page, and the cut beside it when asked for.
fn listed(v: &mut Vault, forms: &Forms, cut: bool, count: u32, after: Value) -> Value {
    let args = json!({
        "asked": null, "origin": null, "role": null, "live_only": false,
        "ready_only": false, "count": count, "after": after, "cut": cut
    });
    let page = line(v, forms, &verbs::LIST, args);
    let expected = BTreeSet::from(["tasks", "more", "unreadable", "next", "cut"]);
    assert_eq!(keys(&page), expected);
    assert_eq!(page["cut"].is_null(), !cut);
    page
}

/// The peer's stamp-only read: the cut alone, no page.
fn cut(v: &mut Vault) -> TableCut {
    let read: ListSeen = v.owner(
        verbs::LIST,
        &ListQuery {
            stamp_only: true,
            ..Default::default()
        },
        place(),
    );
    assert!(read.tasks.is_empty());
    read.cut.unwrap()
}

fn create(v: &mut Vault, at: Place) -> Id {
    let args = CreateArgs {
        open_to_take: Some(true),
        ..CreateArgs::line("Keep the table")
    };
    let created: Created = v.owner(verbs::CREATE, &args, at);
    created.task
}

fn first_spec(v: &mut Vault, text: &str) -> AskSpecFirst {
    AskSpecFirst {
        what: text.into(),
        options: vec![AskOption {
            id: "yes".into(),
            then: "continue".into(),
        }],
        rec: None,
        who: vec![v.owner_person().into()],
        need: 1,
        decide: Some(Decide::First),
        until: None,
        default: DefaultBranch::Hold,
        consult: false,
    }
}

/// A real Ask on the task, in today's form.
fn question(v: &mut Vault, task: Id, text: &str) -> Id {
    let spec = first_spec(v, text).into();
    let args = AskArgs {
        task: Some(task),
        spec,
    };
    let asked: Asked = v.owner(verbs::ASK, &args, place());
    asked.ask
}

/// A question in the first published form of an ask, answered at the table.
fn first_ask(v: &mut Vault, task: Id) -> Id {
    #[derive(Serialize)]
    struct FirstAskArgs {
        task: Option<Id>,
        spec: AskSpecFirst,
    }
    let spec = first_spec(v, "What about the old route?");
    let args = FirstAskArgs {
        task: Some(task),
        spec,
    };
    let asked: Asked = v.owner(verbs::ASK, &args, place());
    let answer = SteerArgs::Answer {
        ask: asked.ask,
        text: "leave it".into(),
    };
    let _: Steered = v.owner(verbs::STEER, &answer, place());
    asked.ask
}

/// A legacy question is an ordinary task, not an Ask in an earlier wire format.
fn legacy_question(v: &mut Vault, forms: &Forms) -> Id {
    let args = CreateArgs {
        brief: Brief {
            objective: "Keep the old route?".into(),
            done_means: vec!["hold".into()],
            ..Brief::default()
        },
        open_to_take: Some(false),
        ..CreateArgs::line("q41")
    };
    let created: Created = named(v, forms, verbs::CREATE, &args);
    created.task
}

fn answer_legacy(v: &mut Vault, forms: &Forms, task: Id, before: TableCut) {
    let head = BriefRef { task, revision: 0 };
    let first: BriefSeen = named(v, forms, verbs::BRIEF, &head);
    let answer = SteerArgs::AnswerLegacyQuestion {
        task,
        expected_revision: first.newest,
        answer: "take the new route".into(),
    };
    let _: Steered = named(v, forms, verbs::STEER, &answer);
    let answered: BriefSeen = named(v, forms, verbs::BRIEF, &head);
    assert_eq!(answered.brief.done_means, ["hold", "take the new route"]);
    assert_ne!(cut(v).stamp, before.stamp);
}

/// Every task of the ordinary list, page by page through the line form.
fn walk_pages(v: &mut Vault, forms: &Forms, expected: TableCut) -> Vec<Id> {
    let (mut all, mut after) = (Vec::new(), Value::Null);
    loop {
        let page = listed(v, forms, true, 1, after);
        let cut: TableCut = serde_json::from_value(page["cut"].clone()).unwrap();
        assert_eq!(cut, expected);
        assert_eq!(
            keys(&page["cut"]),
            BTreeSet::from(["stamp", "revision", "through"])
        );
        let seen: Vec<(u32, TaskSeen)> = serde_json::from_value(page["tasks"].clone()).unwrap();
        all.extend(seen.iter().map(|(_, task)| task.task));
        if page["more"] == json!(false) {
            assert!(page["next"].is_null());
            return all;
        }
        assert_eq!(page["next"], json!(all.last().unwrap()));
        after = page["next"].clone();
    }
}

/// Ordinals are source labels, not local indexes. Neither the times nor a
/// different place's receipt can change the order, even beyond exact f64 integers.
fn project_segment(v: &mut Vault, at: Place, task: Id) {
    let query = ListQuery {
        cut: true,
        ..Default::default()
    };
    let read: ListSeen = v.owner(verbs::LIST, &query, at);
    assert_eq!(read.tasks[0].1.task, task);
    let current = read.cut.unwrap();
    let seed = |events| SteerArgs::Carry {
        task,
        expected: current,
        source: id(b"project manifest"),
        events,
    };
    let pause = Event {
        action: "pause".into(),
        ..event(1)
    };
    let refusal = refused(v.owner_answer(verbs::STEER, &seed(vec![pause]), at));
    assert_eq!(refusal.word, words::NOT_IN_THAT_STATE);
    let first = Event {
        seq: 9_007_199_254_740_993,
        at: u64::MAX,
        ..event(1)
    };
    let second = Event {
        seq: first.seq + 1,
        by: id(b"new-name"),
        ..event(2)
    };
    let events = vec![first, second];
    let _: Steered = v.owner(verbs::STEER, &seed(events.clone()), at);
    let seen: TriesSeen = v.owner(verbs::TRIES, &TaskRef { task }, at);
    for (entry, event) in seen.entries.iter().zip(&events) {
        assert_eq!(
            (entry.seq, entry.at, entry.by),
            (event.seq, event.at, event.by)
        );
    }
    assert_eq!(seen.entries.len(), events.len());
}

fn populate(v: &mut Vault, forms: &Forms) -> Id {
    let empty = cut(v);
    let peer: ListSeen = named(
        v,
        forms,
        verbs::LIST,
        &ListQuery {
            stamp_only: true,
            ..Default::default()
        },
    );
    assert!(peer.tasks.is_empty() && peer.cut == Some(empty));
    let page = listed(v, forms, true, 0, Value::Null);
    assert_eq!(page["cut"], json!(empty));
    assert_eq!(page["tasks"], json!([]));
    let nested = v.start_project("nested", place().world);
    let inner = create(v, nested);
    project_segment(v, nested, inner);
    assert_eq!(cut(v), empty);
    let wrong_place =
        refused(v.owner_answer(verbs::STEER, &carry(inner, empty, vec![event(1)]), place()));
    assert_eq!(wrong_place.word, words::NO_SUCH_TASK);
    let task = create(v, place());
    let before = cut(v);
    assert_ne!(empty.stamp, before.stamp);
    let ask = question(v, task, "Use the first route?");
    let asked = cut(v);
    assert_ne!(asked.stamp, before.stamp);
    let old_ask = first_ask(v, task);
    let legacy = legacy_question(v, forms);
    let populated = cut(v);
    assert_ne!(populated.stamp, asked.stamp);
    // The page beside a cut is the ordinary page: it also lists the nested
    // place's task, in ascending stored id; the cut covers the exact place.
    let mut expected = [task, ask, old_ask, legacy, inner];
    expected.sort_by_key(|task| task.to_stored());
    assert_eq!(walk_pages(v, forms, populated), expected);
    compatible(v, forms, task, ask, old_ask);
    answer_legacy(v, forms, legacy, populated);
    let before_answer = cut(v);
    v.ticks(2);
    assert_eq!(cut(v), before_answer);
    let _: Answered = v.owner(
        verbs::ANSWER,
        &AnswerArgs {
            ask,
            option: "yes".into(),
            evidence: vec![],
            text: None,
        },
        place(),
    );
    assert_ne!(cut(v).stamp, before_answer.stamp);
    task
}

/// The published forms read as before, and none of these reads moves the cut.
fn compatible(v: &mut Vault, forms: &Forms, task: Id, ask: Id, old_ask: Id) {
    let before = cut(v);
    let ordinary = done(
        v.owner_answer(verbs::LIST, &ListArgsFirst::default(), place()),
        &verbs::LIST,
    )
    .0;
    let seen: TasksSeen = decode(&ordinary);
    assert_eq!(postcard::to_allocvec(&seen).unwrap(), ordinary);
    let plain = ListSeen {
        tasks: seen.tasks.clone(),
        more: seen.more,
        unreadable: seen.unreadable,
        next: seen.next,
        cut: None,
    };
    assert_eq!(postcard::to_allocvec(&plain).unwrap(), ordinary);
    let prior = ListArgs {
        asked: None,
        origin: None,
        role: None,
        live_only: false,
        count: 0,
        after: None,
        ready_only: false,
    };
    let old_page: ListSeen = named(v, forms, verbs::LIST, &prior);
    assert_eq!(old_page, plain);
    let page = listed(v, forms, false, 0, Value::Null);
    assert_eq!(page, json!(plain));
    assert!(
        seen.tasks
            .iter()
            .any(|(_, t)| t.task == task && t.state == TaskState::Open)
    );
    let questions: QuestionsSeen = named(
        v,
        forms,
        verbs::QUESTIONS,
        &QuestionsArgs {
            asker: None,
            open_only: false,
        },
    );
    let old = questions
        .questions
        .iter()
        .find(|q| q.ask == old_ask)
        .unwrap();
    assert_eq!(old.answer.as_ref().unwrap().text, "leave it");
    assert!(
        questions
            .questions
            .iter()
            .any(|q| q.ask == ask && q.answer.is_none())
    );
    let raw = done(
        v.owner_answer(verbs::TRIES, &TaskRef { task }, place()),
        &verbs::TRIES,
    )
    .0;
    let native: TriesSeen = decode(&raw);
    let tries: TriesSeen =
        serde_json::from_value(forms.output(&verbs::TRIES, &raw).unwrap()).unwrap();
    assert_eq!(postcard::to_allocvec(&native).unwrap(), raw);
    assert_eq!(json!(native), json!(tries));
    assert!(tries.tries.is_empty() && tries.entries.is_empty());
    let original = (
        tries.task,
        tries.state,
        &tries.tries,
        tries.made_by,
        tries.made_at,
        &tries.results,
        &tries.declined,
        &tries.dispositions,
        &tries.pauses,
        &tries.prior_check,
    );
    assert_eq!(raw, postcard::to_allocvec(&original).unwrap());
    assert_eq!(
        forms.output(&verbs::TRIES, &raw).unwrap()["entries"],
        json!([])
    );
    let _: TaskSeen = v.owner(verbs::GET, &TaskRef { task }, place());
    assert_eq!(cut(v), before);
}

fn event(seq: u64) -> Event {
    Event {
        seq,
        at: 1_730_000_000_000 + seq,
        action: "accepted".into(),
        by: id(b"old-name"),
        detail: DETAIL.into(),
    }
}

fn carry(task: Id, expected: TableCut, events: Vec<Event>) -> SteerArgs {
    SteerArgs::Carry {
        task,
        expected,
        source: source(),
        events,
    }
}

fn entries(v: &mut Vault, task: Id) -> Vec<Entry> {
    let page: TriesSeen = v.owner(verbs::TRIES, &TaskRef { task }, place());
    assert!(page.next.is_none());
    page.entries
}

fn entry_of(source: Id, event: Event) -> Entry {
    let Event {
        seq,
        at,
        action,
        by,
        detail,
    } = event;
    Entry {
        source,
        seq,
        at,
        action,
        by,
        detail,
    }
}

/// The carried segment as a line: exactly the five fields of an event.
fn carried_line(task: Id, expected: TableCut, events: &[Event]) -> Value {
    let line = json!(carry(task, expected, events.to_vec()));
    let carried = &line["Carry"];
    let fields = BTreeSet::from(["task", "expected", "source", "events"]);
    assert_eq!(keys(carried), fields);
    for event in carried["events"].as_array().unwrap() {
        let fields = BTreeSet::from(["seq", "at", "action", "by", "detail"]);
        assert_eq!(keys(event), fields);
    }
    line
}

fn import(v: &mut Vault, forms: &Forms, task: Id) -> Vec<Entry> {
    let first = event(1);
    let second = Event {
        action: "result".into(),
        ..event(2)
    };
    let before = cut(v);
    assert!(entries(v, task).is_empty());
    let seed = carry(task, before, vec![first.clone(), second.clone()]);
    let line_form = carried_line(task, before, &[first.clone(), second.clone()]);
    assert_eq!(
        serde_json::from_value::<SteerArgs>(line_form).unwrap(),
        seed
    );
    let saved: Steered = named(v, forms, verbs::STEER, &seed);
    assert_eq!(saved.state, TaskState::Open);
    let current = cut(v);
    assert_ne!(current.stamp, before.stamp);
    assert_eq!(current.through, 2);
    let stale = refused(v.owner_answer(verbs::STEER, &seed, place()));
    assert_eq!(stale.word, words::MOVED_SINCE_READ);
    let initial = entries(v, task);
    let expected = [
        entry_of(source(), first.clone()),
        entry_of(source(), second.clone()),
    ];
    assert_eq!(initial, expected);
    tries_line(v, forms, task, &initial);
    let retry = carry(task, current, vec![first.clone(), second.clone()]);
    let (_, receipt) = done(v.owner_answer(verbs::STEER, &retry, place()), &verbs::STEER);
    assert!(!receipt.changed.iter().any(|key| key.table == kinds::ENTRY));
    assert_eq!(cut(v), current);
    assert_eq!(entries(v, task), initial);
    let third = Event {
        action: "answer".into(),
        ..event(3)
    };
    let extension = carry(task, current, vec![second, third.clone()]);
    let (_, receipt) = done(
        v.owner_answer(verbs::STEER, &extension, place()),
        &verbs::STEER,
    );
    // Beside the Gate's own record of the act, the one new entry: no fact,
    // result, answer, settlement or task row is written.
    let table = ["tasks.", "memory."];
    let written: Vec<_> = (receipt.changed.iter())
        .filter(|key| table.iter().any(|t| key.table.as_str().starts_with(t)))
        .collect();
    assert_eq!(written, [&entry_key(task, 3)]);
    let all = entries(v, task);
    assert!(all.starts_with(&initial));
    assert_eq!(all.last(), Some(&entry_of(source(), third)));
    assert_eq!(cut(v).through, 3);
    stored_keys(v, task, 3);
    paged(v, forms, task, &all);
    // Evidence only: no try, result, answer or holder, and the state is the native one.
    let native: TriesSeen = v.owner(verbs::TRIES, &TaskRef { task }, place());
    assert!(native.tries.is_empty() && native.results.is_empty());
    let live: TaskSeen = v.owner(verbs::GET, &TaskRef { task }, place());
    assert_eq!((live.state, live.holder), (TaskState::Open, None));
    assert!(live.result.is_none());
    all
}

/// `tasks.tries` as a line: the published keys, and each entry's six fields verbatim.
fn tries_line(v: &mut Vault, forms: &Forms, task: Id, expected: &[Entry]) {
    let seen = line(v, forms, &verbs::TRIES, json!({ "task": task }));
    let positional = done(
        v.owner_answer(verbs::TRIES, &TaskRef { task }, place()),
        &verbs::TRIES,
    )
    .0;
    let decoded: TriesSeen = postcard::from_bytes(&positional).unwrap();
    assert_eq!(decoded.entries, expected);
    assert_eq!(json!(decoded), seen);
    assert_eq!(postcard::to_allocvec(&decoded).unwrap(), positional);
    assert_eq!(
        serde_json::from_value::<TriesSeen>(seen.clone()).unwrap(),
        decoded
    );
    let published = [
        "task",
        "made_by",
        "tries",
        "dispositions",
        "pauses",
        "results",
        "prior_check",
        "entries",
    ];
    assert!(
        published.iter().all(|key| seen.get(key).is_some()),
        "{seen}"
    );
    assert_eq!(seen["task"], json!(task));
    assert_eq!(seen["entries"], json!(expected));
    for entry in seen["entries"].as_array().unwrap() {
        let fields = BTreeSet::from(["source", "seq", "at", "action", "by", "detail"]);
        assert_eq!(keys(entry), fields);
        assert_eq!(entry["detail"], json!(DETAIL));
        assert_eq!(entry["source"], json!(source()));
    }
}

/// One row of the new kind's table per ordinal, under the task's stored id.
/// A close and a reopen of the vault do not move the cut.
fn stored_keys(v: &mut Vault, task: Id, count: u64) {
    let before = cut(v);
    let rows: Vec<_> = v
        .stored_rows()
        .into_iter()
        .filter(|(key, _)| key.table == kinds::ENTRY && key.key.starts_with(&task.to_stored()))
        .collect();
    v.reopen();
    assert_eq!(cut(v), before);
    let wanted: Vec<_> = (1..=count).map(|seq| entry_key(task, seq)).collect();
    assert_eq!(
        rows.iter().map(|(key, _)| key.clone()).collect::<Vec<_>>(),
        wanted
    );
    for (key, row) in rows {
        assert_eq!(row.kind, kinds::ENTRY);
        assert_eq!(row.place, place());
        let stored: EntryRow = row.read_in_form().unwrap();
        assert_eq!((stored.task, stored.source), (task, source()));
        assert_eq!(key, entry_key(task, stored.event.seq));
    }
}

fn entry_key(task: Id, seq: u64) -> core_pack_api::rows::store::RowKey {
    let key = [task.to_stored().as_slice(), b"/", &seq.to_be_bytes()].concat();
    core_pack_api::rows::store::RowKey::new(kinds::ENTRY, key)
}

/// The opt-in page, one entry at a time, drops nothing.
fn paged(v: &mut Vault, forms: &Forms, task: Id, all: &[Entry]) {
    let mut after = None;
    let mut paged = vec![];
    for _ in 0..all.len() {
        let req = TriesArgs {
            task,
            page: Some(EntryPage { after, count: 1 }),
        };
        let page: TriesSeen = named(v, forms, verbs::TRIES, &req);
        paged.extend(page.entries);
        after = page.next;
    }
    assert_eq!(paged, all);
    assert_eq!(after, None);
}

/// The cut moved since `last`, and still reads whole.
fn moved(v: &mut Vault, last: &mut TableCut) {
    let now = cut(v);
    assert_ne!(now.stamp, last.stamp);
    *last = now;
}

/// An assignment, a try, a report with what it waits on and the table's order
/// are rows of the table too: each moves the cut.
fn more_rows(v: &mut Vault, forms: &Forms, task: Id) -> Id {
    let third = create(v, place());
    let mut last = cut(v);
    let to = v.owner_person().into();
    let _: Moved = named(v, forms, verbs::ASSIGN, &AssignArgs { task: third, to });
    moved(v, &mut last);
    let _: Moved = v.owner(verbs::ACCEPT, &TaskRef { task: third }, place());
    moved(v, &mut last);
    let report = ReportArgs {
        task: third,
        text: "waits on the first".into(),
        blocked_on: vec![task],
    };
    let _: Moved = named(v, forms, verbs::REPORT, &report);
    moved(v, &mut last);
    let order = SteerArgs::Order {
        task: third,
        to: Placing::First,
    };
    let _: Steered = named(v, forms, verbs::STEER, &order);
    moved(v, &mut last);
    third
}

fn bad_segments(v: &mut Vault, task: Id, other: Id) {
    let current = cut(v);
    let conflicting = Event {
        detail: "changed".into(),
        ..event(3)
    };
    for bad in [
        vec![],
        vec![conflicting, event(4)],
        vec![event(4), event(4)],
        vec![event(5)],
        vec![event(0)],
    ] {
        let refusal = refused(v.owner_answer(verbs::STEER, &carry(task, current, bad), place()));
        assert_eq!(refusal.word, words::INPUT_UNREADABLE);
    }
    let large = Event {
        detail: "x".repeat(16_385),
        ..event(4)
    };
    let refusal =
        refused(v.owner_answer(verbs::STEER, &carry(task, current, vec![large]), place()));
    assert_eq!(refusal.word, words::INPUT_TOO_LARGE);
    // The task is bound to its source, and the source to its task.
    let swapped = SteerArgs::Carry {
        task,
        expected: current,
        source: id(b"manifest kit-99"),
        events: vec![event(4)],
    };
    refused(v.owner_answer(verbs::STEER, &swapped, place()));
    refused(v.owner_answer(
        verbs::STEER,
        &carry(other, current, vec![event(1)]),
        place(),
    ));
    let missing = carry(id(b"missing"), current, vec![event(1)]);
    let refusal = refused(v.owner_answer(verbs::STEER, &missing, place()));
    assert_eq!(refusal.word, words::NO_SUCH_TASK);
    let elsewhere = Place::whole_world(id(b"elsewhere"));
    refused(v.owner_answer(
        verbs::STEER,
        &carry(task, current, vec![event(4)]),
        elsewhere,
    ));
    assert_eq!(cut(v), current);
}

fn pause(v: &mut Vault, forms: &Forms, task: Id, attempt: Id) {
    let pause = PauseArgs {
        task,
        attempt,
        reason: "blocked".into(),
        head: "ab".repeat(20),
        session: "build".into(),
        session_id: "s2".into(),
        via: "kit/pause".into(),
        hand_in_seq: None,
    };
    let _: Moved = named(v, forms, verbs::PAUSE, &pause);
}

/// A seed whose source says the row was resumed does not make a paused row claimable.
/// This source numbers its events from zero.
fn seed_paused(v: &mut Vault, forms: &Forms, task: Id) {
    let taken: Moved = v.owner(verbs::TAKE, &TaskRef { task }, place());
    let held = cut(v);
    pause(v, forms, task, taken.attempt.unwrap());
    let paused: TaskSeen = v.owner(verbs::GET, &TaskRef { task }, place());
    let resume = Event {
        action: "resumed".into(),
        detail: r#"{"admission":"open_to_take","resume":"source resume"}"#.into(),
        ..event(0)
    };
    let pause = Event {
        action: "paused".into(),
        detail: r#"{"pause":"source pause"}"#.into(),
        ..event(1)
    };
    let seed = |expected, events| SteerArgs::Carry {
        task,
        expected,
        source: id(b"manifest kit-42"),
        events,
    };
    let stale = seed(held, vec![resume.clone()]);
    let stale = refused(v.owner_answer(verbs::STEER, &stale, place()));
    assert_eq!(stale.word, words::MOVED_SINCE_READ);
    let current = cut(v);
    let mismatch = seed(current, vec![resume.clone()]);
    let refusal = refused(v.owner_answer(verbs::STEER, &mismatch, place()));
    assert_eq!(refusal.word, words::NOT_IN_THAT_STATE);
    assert_eq!(cut(v), current);
    let matching = seed(current, vec![resume, pause]);
    let _: Steered = named(v, forms, verbs::STEER, &matching);
    let page: TriesSeen = named(v, forms, verbs::TRIES, &TaskRef { task });
    assert_eq!(
        (page.entries[0].seq, page.entries[0].action.as_str()),
        (0, "resumed")
    );
    assert_eq!(page.entries[1].action, "paused");
    assert_eq!(page.pauses.len(), 1);
    assert_eq!(page.pauses[0].reason, "blocked");
    assert_eq!(
        v.owner::<_, TaskSeen>(verbs::GET, &TaskRef { task }, place()),
        paused
    );
    refused(v.owner_answer(verbs::TAKE, &TaskRef { task }, place()));
}

fn edit_and_pause(v: &mut Vault, forms: &Forms, task: Id, prefix: &[Entry]) {
    let before = cut(v);
    let args = ReviseArgs {
        objective: Some("Brief only".into()),
        ..ReviseArgs::of(task)
    };
    let _: Revised = named(v, forms, verbs::REVISE, &args);
    let brief = cut(v);
    assert_ne!(brief.stamp, before.stamp);
    let _: BriefSeen = v.owner(verbs::BRIEF, &BriefRef { task, revision: 0 }, place());
    assert_eq!(cut(v), brief);
    let metadata = ReviseArgs {
        priority: Some(7),
        ..ReviseArgs::of(task)
    };
    let _: Revised = named(v, forms, verbs::REVISE, &metadata);
    assert_ne!(cut(v).stamp, brief.stamp);
    let stale = carry(task, before, vec![event(4)]);
    let refusal = refused(v.owner_answer(verbs::STEER, &stale, place()));
    assert_eq!(refusal.word, words::MOVED_SINCE_READ);
    let taken: Moved = v.owner(verbs::TAKE, &TaskRef { task }, place());
    let attempt = taken.attempt.unwrap();
    let held = cut(v);
    let disposition = SteerArgs::DisposeTry {
        task,
        attempt,
        kind: TryDisposition::Continued,
        reason: "continue".into(),
    };
    let _: Steered = named(v, forms, verbs::STEER, &disposition);
    let continued = cut(v);
    assert_ne!(continued.stamp, held.stamp);
    pause(v, forms, task, attempt);
    let paused = cut(v);
    assert_ne!(paused.stamp, continued.stamp);
    v.reopen();
    assert_eq!(cut(v), paused);
    let log: TriesSeen = named(v, forms, verbs::TRIES, &TaskRef { task });
    assert_eq!(log.entries, prefix);
    refused(v.owner_answer(verbs::TAKE, &TaskRef { task }, place()));
    let resume = SteerArgs::Resume {
        task,
        pause: log.pauses[0].id,
    };
    let _: Steered = named(v, forms, verbs::STEER, &resume);
    assert_ne!(cut(v).stamp, paused.stamp);
    assert_eq!(entries(v, task), prefix);
}

fn finish_and_reopen(v: &mut Vault, forms: &Forms, task: Id, prefix: &[Entry]) {
    let taken: Moved = v.owner(verbs::TAKE, &TaskRef { task }, place());
    let held = cut(v);
    let finish = FinishArgs {
        task,
        attempt: taken.attempt,
        result: "native result".into(),
        behind: None,
        judged: None,
    };
    let _: Moved = named(v, forms, verbs::FINISH, &finish);
    let finished = cut(v);
    assert_ne!(finished.stamp, held.stamp);
    let reopen = SteerArgs::Reopen {
        task,
        left: "another route".into(),
    };
    let _: Steered = named(v, forms, verbs::STEER, &reopen);
    assert_ne!(cut(v).stamp, finished.stamp);
    let log: TriesSeen = named(v, forms, verbs::TRIES, &TaskRef { task });
    assert_eq!(log.entries, prefix);
    let [result] = log.results.as_slice() else {
        panic!("only the native finish writes a result");
    };
    assert_eq!(result.text, finish.result);
    assert_eq!(result.attempt, taken.attempt);
    assert!(!result.closes && result.set_aside.is_some());
    assert_eq!(
        log.prior_check.as_ref().map(|check| check.result),
        Some(result.result)
    );
    let [pause, resume] = log.pauses.as_slice() else {
        panic!("the native pause and resume must both survive");
    };
    assert_eq!(resume.resumes, Some(pause.id));
}

fn unreadable(v: &mut Vault, forms: &Forms, task: Id) {
    // Only tasks.tries reads a page. The moves of the walked form it shares
    // refuse one sent as JSON. tasks.get answers as for the same bytes sent
    // positionally: a tail that is not its dispatch byte changes nothing.
    let stray = json!({"task": task, "page": {"after": null, "count": 1}}).to_string();
    let paged: TriesArgs = decode(&forms.args(&verbs::TRIES, &stray, None).unwrap().unwrap());
    assert_eq!(paged.page.map(|page| page.count), Some(1));
    let frame = |verb: &Name| ActInput {
        args: forms.args(verb, &stray, None).unwrap().unwrap(),
        ..Default::default()
    };
    for verb in [verbs::ACCEPT, verbs::TAKE, verbs::ASK_WITHDRAW] {
        let refusal = refused(v.owner_frame(verb.clone(), frame(&verb), place()));
        assert_eq!(refusal.word, words::INPUT_UNREADABLE, "{verb}");
    }
    let (with_page, _) = done(
        v.owner_frame(verbs::GET, frame(&verbs::GET), place()),
        &verbs::GET,
    );
    let plain: TaskSeen = v.owner(verbs::GET, &TaskRef { task }, place());
    assert_eq!(decode::<TaskSeen>(&with_page), plain);
    let missing = TaskRef {
        task: id(b"missing"),
    };
    let refusal = refused(v.owner_answer(verbs::TRIES, &missing, place()));
    assert_eq!(refusal.word, words::NO_SUCH_TASK);
    let mut bytes = postcard::to_allocvec(&TriesArgs {
        task,
        page: Some(EntryPage {
            after: None,
            count: 1,
        }),
    })
    .unwrap();
    bytes.pop();
    let malformed = ActInput {
        args: bytes,
        ..Default::default()
    };
    let refusal = refused(v.owner_frame(verbs::TRIES, malformed, place()));
    assert_eq!(refusal.word, words::INPUT_UNREADABLE);
    // An invalid ready-only flag followed by a cut request is not an
    // unfiltered request. A partial cursor must not restart a page either.
    let mut args = postcard::to_allocvec(&ListArgs::default()).unwrap();
    args.extend([2, 1]);
    let bad_filter = ActInput {
        args,
        ..Default::default()
    };
    let refusal = refused(v.owner_frame(verbs::LIST, bad_filter, place()));
    assert_eq!(refusal.word, words::INPUT_UNREADABLE);
    // Walked forms reject stray fields on every new input shape.
    let bound: BTreeSet<Name> = forms
        .rpc_bindings()
        .into_iter()
        .map(|binding| binding.verb)
        .collect();
    for verb in [verbs::LIST, verbs::TRIES, verbs::STEER] {
        assert!(bound.contains(&verb), "missing walked binding for {verb}");
    }
    assert!(
        forms
            .args(
                &verbs::LIST,
                &json!({"cut": true, "extra": 1}).to_string(),
                None
            )
            .unwrap()
            .is_err()
    );
    assert!(
        forms
            .args(
                &verbs::TRIES,
                &json!({"task": task, "extra": 1}).to_string(),
                None
            )
            .unwrap()
            .is_err()
    );
    let current = cut(v);
    let stale_rev = TableCut {
        revision: current.revision + 1,
        ..current
    };
    let refusal = refused(v.owner_answer(
        verbs::STEER,
        &carry(task, stale_rev, vec![event(4)]),
        place(),
    ));
    assert_eq!(refusal.word, words::MOVED_SINCE_READ);
    // A restricted reader is told no cut rather than a partial one.
    let member = v.let_in("Member", Some(place()));
    let args = ListQuery {
        cut: true,
        ..Default::default()
    };
    let refusal = refused(v.call_as(&member.key, verbs::LIST, &args, place()));
    assert_eq!(refusal.word, words::NOT_OWNER);
    let stamp_only = ListQuery {
        stamp_only: true,
        ..Default::default()
    };
    let refusal = refused(v.call_as(&member.key, verbs::LIST, &stamp_only, place()));
    assert_eq!(refusal.word, words::NOT_OWNER);
    let filtered = ListQuery {
        live_only: true,
        ..args.clone()
    };
    refused(v.owner_answer(verbs::LIST, &filtered, place()));
    // Remove the first entry in the disposable vault. Neither the cut nor
    // the history may skip a hole in the stored prefix.
    let key = entry_key(task, 1);
    v.reopen();
    v.erase(&key, place());
    let refusal = refused(v.owner_answer(verbs::LIST, &args, place()));
    assert_eq!(refusal.word, words::ROW_UNREADABLE);
    let refusal = refused(v.owner_answer(verbs::TRIES, &TaskRef { task }, place()));
    assert_eq!(refusal.word, words::ROW_UNREADABLE);
}

#[test]
fn table_evidence() {
    let (mut v, forms) = installed();
    let task = populate(&mut v, &forms);
    let prefix = import(&mut v, &forms, task);
    more_rows(&mut v, &forms, task);
    let other = create(&mut v, place());
    bad_segments(&mut v, task, other);
    seed_paused(&mut v, &forms, other);
    let before = cut(&mut v);
    let removed: TaskSeen = v.owner(verbs::GET, &TaskRef { task: other }, place());
    v.erase(&removed.key, place());
    assert_ne!(cut(&mut v).stamp, before.stamp);
    edit_and_pause(&mut v, &forms, task, &prefix);
    finish_and_reopen(&mut v, &forms, task, &prefix);
    unreadable(&mut v, &forms, task);
}
