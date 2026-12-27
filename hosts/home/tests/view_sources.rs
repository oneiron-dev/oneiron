//! `codemode.view` end to end: a board or an opening asks for rows and for small computations, and each source is read
//! for the one who looks, under their own access. The vault, the Gate, the tasks pack, Code Mode with its JavaScript
//! guest and the host's JSON forms are the real ones; the packs `probe` and `caller` are fixtures.

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_gate::core_body::part_a::setting;
use core_gate::words::READ_WROTE;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, Reach, pack_holder, powers};
use core_pack_api::decls::setting::Value as Setting;
use core_pack_api::rows::memory::{Source, TABLE_ENTITY};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Row, RowKey, View};
use core_pack_api::runner::{
    FENCE_JS_IN_PROGRAM, GuestStep, ImportAnswer, InProgramFence, InProgramGuest,
};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, FormNames,
    FormWalker, GrantAsked, HookOutcome, HookPoint, InnerCall, Pin, PlaceFrom, PortDecl,
    PortOperation, Reach as PortReach, VerbDecl, Version,
};
use host_home as _;
use host_node::fenced_js::QuickJs;
use host_node::forms::Forms;
use pack_code_mode::forms::{Question, ReadRole};
use pack_code_mode::{keys, verbs, words};
use pack_lens::forms::{ReadDecl, ReadRole as LensRole};
use pack_tasks::forms::{
    CreateArgs, Created, ListArgsFirst, ListQuery, Moved, NoteArgs, ReviseArgs, Revised, TaskRef,
    TaskSeen,
};
use pack_tasks::verbs::{CANCEL, CREATE, GET, LIST, REVISE};
use proofs_host::calling_pack::{self, Called, calling};
use proofs_host::{Build, LetIn, Vault, decode, done};
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::Arc;

const WHERE: Name = Name::new("probe.where");
const SLY: Name = Name::new("probe.sly");
const FAR: Name = Name::new("probe.far");
const EXIT: Name = Name::new("probe.exit");
const ASK: Name = Name::new("probe.exit.ask");
const TASK: Name = Name::new("probe.form.task");
const PLACE: Name = Name::new("probe.form.place");
const WORD: Name = Name::new("probe.form.word");

/// The block of these tests: the line of the task its input names.
const LINE: &str = "finish((await tasks.get({ task: input })).line);";

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

fn place(name: &str) -> Place {
    Place::whole_world(Id::of(
        Purpose::new("view_sources.place"),
        &[name.as_bytes()],
    ))
}

fn project() -> Place {
    place("project")
}

/// Three reads: one says where it was read, one tries to end the task it is given, one has a line to a far side.
fn probe() -> Declaration {
    let mut d = Declaration::new(Name::new("probe"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.verbs = vec![
        VerbDecl {
            place: PlaceFrom::Input,
            ..VerbDecl::read(WHERE, TASK, PLACE)
        },
        VerbDecl::read(SLY, TASK, WORD),
        VerbDecl::read(FAR, TASK, WORD).calling(EXIT, ASK),
    ];
    let ask = PortOperation::new(ASK, PortReach::ReadOutside, TASK, WORD);
    d.ports_offered = vec![PortDecl::new(EXIT, TASK, WORD).with(ask)];
    // So that no missing power is what stops its write.
    d.grant_asked = GrantAsked {
        powers: [CANCEL].into_iter().collect(),
    };
    d
}

fn probe_forms(w: &mut Forms) {
    w.form::<Id>(TASK);
    w.form::<Place>(PLACE);
    w.form::<String>(WORD);
}

struct Probe;

impl CompiledBody for Probe {
    fn pin(&self) -> Pin {
        probe().pin()
    }

    fn call(
        &self,
        verb: &Name,
        cx: &ActContext,
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let output = if verb == &WHERE {
            encode(&cx.place)
        } else {
            assert_eq!(verb, &SLY, "{FAR} is refused before its body");
            let end = NoteArgs {
                task: decode(&decode::<ActInput>(input).args),
                text: "ended by a read".into(),
                attempt: None,
            };
            let frame = ActInput {
                args: encode(&end),
                ..ActInput::default()
            };
            match core.call_verb(&CANCEL, &frame.encode()) {
                InnerCall::Refused(refusal) => encode(&refusal.word.as_str()),
                other => panic!("a read ended a task: {other:?}"),
            }
        };
        Ok(Answer {
            output,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        unreachable!("the pack declares no hook")
    }
}

/// The host's JavaScript guest with the fuel it is built for: `Build` gives a step less than the guest needs to start.
struct Fence(Arc<dyn InProgramFence>);

struct Guest(Box<dyn InProgramGuest>);

impl InProgramFence for Fence {
    fn load(
        &self,
        code: &[u8],
        input: &[u8],
        fuel: &mut u64,
    ) -> Result<Box<dyn InProgramGuest>, Name> {
        Ok(Box::new(Guest(self.0.load(code, input, fuel)?)))
    }
}

impl InProgramGuest for Guest {
    fn step(&mut self, answer: Option<ImportAnswer>, _: &mut u64) -> GuestStep {
        let mut fuel = u64::MAX;
        self.0.step(answer, &mut fuel)
    }
}

fn packs() -> [Declaration; 3] {
    [
        pack_tasks::declaration(),
        pack_code_mode::declaration(),
        probe(),
    ]
}

fn forms() -> Forms {
    let core = core_gate::tables::core_decl().unwrap();
    Forms::of(
        &core,
        &packs(),
        &[pack_tasks::forms, pack_code_mode::forms, probe_forms],
    )
}

/// The packs linked and installed; `caller`, a pack that asks for a view, is only linked.
fn vault() -> Vault {
    let (forms, shown) = (Arc::new(forms()), Arc::new(forms()));
    let to_model = move |verb: &Name, bytes: &[u8]| shown.model_output(verb, bytes);
    let fence = QuickJs::fence(forms, Arc::new(to_model));
    // The first load builds the interpreter: here, and not in the time the vault gives a step.
    fence.load(b"", b"", &mut 0).unwrap();
    let (caller, calls) = calling(verbs::VIEW);
    let [tasks, code_mode, probe] = packs();
    let build = Build::default()
        .with_pack(tasks, pack_tasks::body())
        .with_pack(code_mode, pack_code_mode::body())
        .with_pack(probe, Probe)
        .with_pack(caller, calls)
        .with_in_program_runner(FENCE_JS_IN_PROGRAM, Arc::new(Fence(fence)));
    let mut v = Vault::open(build);
    for pack in packs() {
        v.install(&pack);
    }
    v
}

fn create(v: &mut Vault, args: &CreateArgs, at: Place) -> Id {
    v.owner::<_, Created>(CREATE, args, at).task
}

fn task(v: &mut Vault, line: &str) -> Id {
    create(v, &CreateArgs::line(line), project())
}

fn revise(v: &mut Vault, args: &ReviseArgs) {
    v.owner::<_, Revised>(REVISE, args, project());
}

/// A record of `text` of the Owner's own hand, and the source that names it.
fn saved_text(v: &mut Vault, text: &str) -> (RowKey, Value) {
    let put = PutRecordInput {
        kind: Name::new("memory.record"),
        text: text.into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: level::PRIVATE,
        written_from: Vec::new(),
        origin: Vec::new(),
        occurred: None,
    };
    let frame = ActInput {
        place: Some(project()),
        args: encode(&put),
        ..ActInput::default()
    };
    let (key, _) = done(v.call(None, PUT_RECORD, frame, project()), &PUT_RECORD);
    let row: RowKey = decode(&key);
    let record = Id::from_stored(&row.key).unwrap();
    (row, json!({"Record": {"record": record}}))
}

/// The program `LINE` as a record of the Owner's own hand, and the source that names it.
fn saved(v: &mut Vault) -> (RowKey, Value) {
    saved_text(v, LINE)
}

fn question(verb: Name, args: Value) -> Value {
    json!({"Question": {"handle": verb, "role": "EntitySet", "verb": verb, "args": args}})
}

/// A block that is given a task's id.
fn block(code: &str, source: Value, import: Name, task: Id) -> Value {
    json!({"Code": {
        "handle": "block", "code": code, "source": source, "imports": [import],
        "input": task.to_hex().as_bytes(), "language": "javascript"
    }})
}

/// The input the door makes of these sources.
fn asked(sources: Value) -> ActInput {
    let sources = json!({ "sources": sources }).to_string();
    let args = forms().args(&verbs::VIEW, &sources, None).unwrap();
    ActInput {
        args: args.unwrap_or_else(|not| panic!("{not}")),
        ..ActInput::default()
    }
}

/// What the door shows of an answer: one part for each source.
fn shown(answer: &[u8]) -> Vec<Value> {
    let answer = forms().output(&verbs::VIEW, answer).unwrap();
    answer["sources"].as_array().unwrap().clone()
}

/// What `who` (`None`: the Owner) is answered for these sources at the project.
fn view(v: &mut Vault, who: Option<&LetIn>, sources: Value) -> Vec<Value> {
    let key = who.map(|who| who.key);
    let answer = v.call(key, verbs::VIEW, asked(sources), project());
    shown(&done(answer, &verbs::VIEW).0)
}

/// The Owner's one question of `tasks.list`.
fn list(v: &mut Vault, args: Value) -> Value {
    view(v, None, json!([question(LIST, args)])).remove(0)
}

/// The tasks an answer of `tasks.list` holds, in its order.
fn listed(answer: &Value) -> Vec<String> {
    let page = answer["state"]["Rows"]["output"]["tasks"].as_array();
    let page = page.unwrap_or_else(|| panic!("no page of tasks: {answer}"));
    let id = |row: &Value| row[1]["task"].as_str().unwrap().to_owned();
    page.iter().map(id).collect()
}

fn ids(tasks: &[Id]) -> Vec<String> {
    tasks.iter().map(Id::to_hex).collect()
}

/// The link an answer gives to a row.
fn link(answer: &Value, row: &RowKey) -> Value {
    let links = answer["links"].as_array().unwrap();
    let found = links.iter().find(|link| link["row"] == json!(row));
    found
        .unwrap_or_else(|| panic!("no link to {row:?}: {answer}"))
        .clone()
}

fn ran(state: &str, output: &str) -> Value {
    json!({"Ran": {"state": state, "output": output}})
}

#[test]
fn a_question_gives_the_newest_live_tasks_of_the_project_and_goes_on_from_its_cursor() {
    let mut v = vault();
    let mut live = Vec::new();
    for n in 0..44 {
        let made = task(&mut v, &format!("task {n}"));
        if n % 2 == 0 {
            live.push(made);
        } else {
            let end = NoteArgs {
                task: made,
                text: "not needed".into(),
                attempt: None,
            };
            v.owner::<_, Moved>(CANCEL, &end, project());
        }
    }
    create(
        &mut v,
        &CreateArgs::line("the newest"),
        place("another project"),
    );
    assert!(!live.is_sorted(), "made in another order than their ids");
    live.reverse();

    let mut args = json!({"live_only": true, "count": 20, "newest_first": true});
    let first = list(&mut v, args.clone());
    assert_eq!(listed(&first), ids(&live[..20]));
    let page = &first["state"]["Rows"]["output"];
    assert_eq!(page["next"], live[19].to_hex());
    args["after"] = page["next"].clone();
    let second = list(&mut v, args);
    assert_eq!(listed(&second), ids(&live[20..]));
    assert_eq!(second["state"]["Rows"]["output"]["more"], false);

    // Each task shown is linked, with who wrote its row, and no other row is.
    assert_eq!(first["links"].as_array().unwrap().len(), 20);
    for task in &live[..20] {
        assert_eq!(
            link(&first, &RowKey::by_id(TABLE_ENTITY, *task))["writer"],
            "Human"
        );
    }

    let plain = list(&mut v, json!({"live_only": true, "count": 20}));
    live.sort();
    assert_eq!(listed(&plain), ids(&live[..20]), "the old order, unasked");
}

/// `ready_only` with the flag: what is next, by when it was made and not by the priority its owner gave.
#[test]
fn what_is_next_is_given_newest_first_too() {
    let mut v = vault();
    let mut open = |waits_on: Vec<Id>| {
        let args = CreateArgs {
            open_to_take: Some(true),
            waits_on,
            ..CreateArgs::line("open")
        };
        create(&mut v, &args, project())
    };
    let first = open(Vec::new());
    open(vec![first]);
    let last = open(Vec::new());
    let before_all = ReviseArgs {
        priority: Some(1),
        ..ReviseArgs::of(first)
    };
    revise(&mut v, &before_all);
    let by_owner = list(&mut v, json!({"ready_only": true}));
    assert_eq!(listed(&by_owner), ids(&[first, last]));
    let newest = list(&mut v, json!({"ready_only": true, "newest_first": true}));
    assert_eq!(listed(&newest), ids(&[last, first]));
}

#[test]
fn a_block_inline_or_saved_computes_from_the_task_as_it_is_at_each_evaluation() {
    let mut v = vault();
    let task = task(&mut v, "draw the plan");
    let (record, source) = saved(&mut v);
    let sources = json!([
        block(LINE, json!("Vault"), GET, task),
        block("", source, GET, task),
    ]);
    let before = view(&mut v, None, sources.clone());
    let again = ReviseArgs {
        line: Some("draw it again".into()),
        ..ReviseArgs::of(task)
    };
    revise(&mut v, &again);
    let after = view(&mut v, None, sources);
    for n in 0..2 {
        assert_eq!(before[n]["state"], ran("Finished", "draw the plan"));
        assert_eq!(after[n]["state"], ran("Finished", "draw it again"));
        let versions = [&before, &after]
            .map(|v| link(&v[n], &RowKey::by_id(TABLE_ENTITY, task))["version"].clone());
        assert_ne!(versions[0], versions[1], "the link names the version read");
    }
    let program = link(&after[1], &record);
    assert_eq!(program, link(&before[1], &record));
    assert_eq!(
        (&program["writer"], &program["source"]),
        (&json!("Human"), &json!("UserStated"))
    );
    let of_a_run = |row: &Row| row.kind.as_str().starts_with("codemode.");
    let rows = v.stored_rows();
    assert!(
        !rows.iter().any(|(_, row)| of_a_run(row)),
        "nothing is kept"
    );
}

/// While the review key is on, handed text is not run. The Owner's own saved program needs no review.
#[test]
fn handed_text_awaits_its_review_beside_the_owners_saved_program() {
    let mut v = vault();
    let on = v.set(None, keys::OUTSIDE_CODE_REVIEW, Setting::Bool(true));
    done(on, &setting::SET);
    let task = task(&mut v, "draw the plan");
    let (_, source) = saved(&mut v);
    let sources = json!([
        block(LINE, json!("Vault"), GET, task),
        block("", source, GET, task),
    ]);
    let answers = view(&mut v, None, sources);
    assert_eq!(answers[0]["state"], ran("AwaitingReview", ""));
    assert_eq!(answers[1]["state"], ran("Finished", "draw the plan"));
}

/// As the question, as a call of a block, and inside the body of a read.
#[test]
fn a_view_starts_nothing_that_writes_or_leaves_the_vault() {
    let mut v = vault();
    let task = task(&mut v, "stays open");
    let code = "try {
        await tasks.cancel({ task: input, text: 'ended by a view' });
    } catch (e) {
        finish(e.word);
    }";
    let sources = json!([
        question(CANCEL, json!({"task": task, "text": "ended by a view"})),
        question(FAR, json!(task)),
        block(code, json!("Vault"), CANCEL, task),
        question(SLY, json!(task)),
    ]);
    let answers = view(&mut v, None, sources);
    let said = [
        &answers[0]["state"]["Refused"]["word"],
        &answers[1]["state"]["Refused"]["word"],
        &answers[2]["state"]["Ran"]["output"],
        &answers[3]["state"]["Rows"]["output"],
    ];
    assert_eq!(said, [&json!(READ_WROTE); 4], "{answers:?}");
    let seen: TaskSeen = v.owner(GET, &TaskRef { task }, project());
    assert!(!seen.state.is_end());
}

/// Code Mode's own Grant adds nothing to what the viewer may read or to the verbs a block's `help` tells of, and one
/// source refused leaves the others answered.
#[test]
fn each_source_is_answered_by_the_viewers_own_access() {
    let mut v = vault();
    let task = task(&mut v, "draw the plan");
    let (reader, at) = (v.let_in("view-reader-0001", None), Reach::At(project()));
    let may = [verbs::VIEW, GET, powers::READ];
    v.give(Holder::person(reader.person), None, &may, at);
    v.give(pack_holder(&pack_code_mode::PACK), None, &[LIST], at);
    let sources = json!([
        question(LIST, json!({})),
        block(LINE, json!("Vault"), GET, task),
        block("finish(await help('tasks'));", json!("Vault"), GET, task),
    ]);
    let answers = view(&mut v, Some(&reader), sources);
    assert_eq!(
        answers[0]["state"]["Refused"]["word"],
        "grant.missing_power"
    );
    assert_eq!(answers[1]["state"], ran("Finished", "draw the plan"));
    let told = answers[2]["state"]["Ran"]["output"].as_str().unwrap();
    let verbs: Vec<&str> = told.lines().skip(1).collect();
    assert!(
        matches!(verbs[..], [get] if get.starts_with("tasks.get")),
        "{told}"
    );
}

/// A pack that asks for a view, as a board does, is answered what both it and the one it acts for may read.
#[test]
fn a_pack_that_asks_is_held_to_its_own_grant_too() {
    let mut v = vault();
    v.install(&calling(verbs::VIEW).0);
    let task = task(&mut v, "draw the plan");
    let board = |v: &mut Vault| {
        let sources = asked(json!([question(LIST, json!({}))]));
        let answer = v.call(None, calling_pack::CALL, sources, project());
        let called: Called = decode(&done(answer, &calling_pack::CALL).0);
        shown(&called.done.unwrap()).remove(0)
    };
    let refused = board(&mut v);
    assert_eq!(refused["state"]["Refused"]["word"], "grant.missing_power");
    let (holder, at) = (pack_holder(&calling_pack::PACK), Reach::At(project()));
    v.give(holder, None, &[LIST], at);
    assert_eq!(listed(&board(&mut v)), ids(&[]), "it has no sight of them");
    v.give(holder, None, &[powers::READ], at);
    assert_eq!(listed(&board(&mut v)), ids(&[task]));
}

#[test]
fn a_question_that_names_no_place_is_read_where_the_view_is() {
    let mut v = vault();
    let task = task(&mut v, "draw the plan");
    let answers = view(&mut v, None, json!([question(WHERE, json!(task))]));
    assert_eq!(answers[0]["state"]["Rows"]["output"], json!(project()));
}

/// The flag is one more field at the end of the published form: without it the bytes are those of before, and bytes
/// that end before it read as the old order. Each form the two packs declare is walked.
#[test]
fn the_new_flag_ends_the_old_form_and_every_declared_form_is_walked() {
    let first = ListArgsFirst {
        live_only: true,
        count: 20,
        ..ListArgsFirst::default()
    };
    let old: ListQuery = decode(&encode(&first));
    assert!(!old.newest_first);
    assert_eq!(encode(&old), encode(&(&first, None::<Id>)));
    let new = ListQuery {
        newest_first: true,
        ..old
    };
    let flags = (false, false, false, true);
    assert_eq!(encode(&new), encode(&(&first, None::<Id>, flags)));
    assert_eq!(decode::<ListQuery>(&encode(&new)), new);

    let (mut tasks, mut code_mode) = (FormNames::default(), FormNames::default());
    pack_tasks::forms(&mut tasks);
    pack_code_mode::forms(&mut code_mode);
    tasks.against(&pack_tasks::declaration()).unwrap();
    code_mode.against(&pack_code_mode::declaration()).unwrap();
}

/// What a lens keeps can be asked as it is.
#[test]
fn a_question_is_written_as_the_read_of_a_lens() {
    for (role, of_lens) in [
        (ReadRole::ClaimSet, LensRole::ClaimSet),
        (ReadRole::EntitySet, LensRole::EntitySet),
        (ReadRole::Timeline, LensRole::Timeline),
        (ReadRole::QueryResult, LensRole::QueryResult),
        (ReadRole::ActionTarget, LensRole::ActionTarget),
    ] {
        let kept = ReadDecl {
            handle: "open".into(),
            role: of_lens,
            verb: LIST,
            args: vec![1, 2],
            place_in_frame: true,
        };
        let question = Question {
            handle: "open".into(),
            role,
            verb: LIST,
            args: vec![1, 2],
            place_in_frame: true,
        };
        assert_eq!(encode(&question), encode(&kept));
    }
}

/// A `codemode.view` block with no imports skips eager `pack.list_verbs`, yet still answers
/// `await help()` lazily when the program asks for it.
#[test]
fn a_view_block_without_imports_still_answers_help_lazily() {
    let mut v = vault();
    let sources = json!([{
        "Code": {
            "handle": "help-only",
            "code": "const text = await help('tasks'); finish(text);",
            "source": "Vault",
            "imports": [],
            "input": [],
            "language": "javascript"
        }
    }]);
    let answer = view(&mut v, None, sources).remove(0);
    assert_eq!(answer["state"]["Ran"]["state"], "Finished", "{answer}");
    let output = answer["state"]["Ran"]["output"]
        .as_str()
        .unwrap_or_default();
    assert!(
        output.contains("tasks"),
        "expected tasks help text: {output}"
    );
}

/// A `codemode.view` block naming a saved record preserves that record's `ServedLink` even when
/// `prepare` refuses the saved code (e.g., invalid JavaScript syntax).
#[test]
fn a_refused_saved_block_still_links_its_record() {
    let mut v = vault();
    let (record, source) = saved_text(&mut v, "function (");
    let sources = json!([{
        "Code": {
            "handle": "broken-saved",
            "code": "",
            "source": source,
            "imports": [],
            "input": [],
            "language": "javascript"
        }
    }]);
    let answer = view(&mut v, None, sources).remove(0);
    assert_eq!(
        answer["state"]["Refused"]["word"],
        json!(words::SCRIPT_REFUSED),
        "invalid saved JS must be refused by prepare: {answer}"
    );
    let program = link(&answer, &record);
    assert_eq!(
        (&program["writer"], &program["source"]),
        (&json!("Human"), &json!("UserStated"))
    );
}
