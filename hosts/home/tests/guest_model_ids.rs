//! A program that asks for model ids is shown them inside its own run. The guest is the real bundled one: first
//! behind the in-process fence alone, then as `codemode.execute` and `codemode.resume` start it behind the Gate. The
//! projection, and the input that takes a token back, are this test's own, where the host binds its.

use core_gate::core_body::part_a::setting;
use core_gate::types::{CallId, LocalPort};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::base::{Id, Purpose};
use core_pack_api::decls::setting::Value as Setting;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::View;
use core_pack_api::runner::{
    ANSWER_WITHHELD, FENCE_IN_PROGRAM, FENCE_JS_IN_PROGRAM, GuestStep, IMPORT_HELD, InProgramFence,
    InProgramGuest,
};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, ContentHash, CoreCalls, Declaration,
    FormWalker, HookOutcome, HookPoint, ImportAnswer, Pin, RunnerInstance, RunnerStart, RunnerStep,
    VerbDecl, Version, read_input,
};
use host_home as _;
use host_node::Host;
use host_node::fenced_code::GUEST_TRAPPED;
use host_node::fenced_js::QuickJs;
use host_node::forms::Forms;
use host_node::program::fenced_runner_with_forms;
use host_node::runner::{BoundedRunner, Runner, RunnerBudget};
use pack_code_mode::forms::{
    self, CodeSource, Execute, RunAnswer, RunNamed, RunState, TypeDiagnostic, TypeDiagnostics,
    TypecheckStatus,
};
use pack_code_mode::typed_prepare::ProgramLanguage;
use pack_code_mode::{checker, keys, verbs};
use proofs_host::{Build, Vault, decode, done, open};
use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

const FIND: Name = Name::new("shelf.find");
const OPEN: Name = Name::new("shelf.open");
const WORDS: Name = Name::new("shelf.form.words");
const BOOK: Name = Name::new("shelf.form.book");
const NAMED: Name = Name::new("shelf.form.named");
const PAGE: Name = Name::new("shelf.form.page");

/// What the model view shows for the id of the shelf's one book.
const TOKEN: &str = "b1";

fn id() -> Id {
    Id::of(Purpose::new("shelf.book"), &[b"the only one"])
}

#[derive(Serialize, Deserialize)]
struct Book {
    id: Id,
    title: String,
}

fn book() -> Vec<u8> {
    encode(&Book {
        id: id(),
        title: "A field guide".into(),
    })
}

/// In JSON the whole id or its token; in the bytes always the whole id.
#[derive(Serialize, Deserialize)]
struct Named {
    #[serde(deserialize_with = "whole_id")]
    id: Id,
}

fn whole_id<'de, D: Deserializer<'de>>(from: D) -> Result<Id, D::Error> {
    if !from.is_human_readable() {
        return Id::deserialize(from);
    }
    let said = String::deserialize(from)?;
    if said == TOKEN {
        return Ok(id());
    }
    serde_json::from_value(said.into()).map_err(D::Error::custom)
}

fn shelf() -> Declaration {
    let mut d = Declaration::new(Name::new("shelf"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.verbs = vec![
        VerbDecl::read(FIND, WORDS, BOOK),
        VerbDecl::read(OPEN, NAMED, PAGE),
    ];
    d
}

fn shelf_forms(w: &mut Forms) {
    w.form::<String>(WORDS);
    w.form::<Book>(BOOK);
    w.form::<Named>(NAMED);
    w.form::<String>(PAGE);
}

struct Shelf;

impl CompiledBody for Shelf {
    fn pin(&self) -> Pin {
        shelf().pin()
    }

    fn call(
        &self,
        verb: &Name,
        cx: &ActContext,
        _: &dyn View,
        input: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let declared = shelf().verbs.into_iter().find(|v| &v.name == verb);
        let args = read_input(&declared.unwrap(), &cx.place, input)?.args;
        let output = if verb == &FIND {
            book()
        } else {
            assert_eq!(decode::<Named>(&args).id, id());
            encode(&"page one")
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
        unreachable!()
    }
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

fn host_forms() -> Forms {
    let core = core_gate::tables::core_decl().unwrap();
    let packs = [pack_code_mode::declaration(), shelf()];
    Forms::of(&core, &packs, &[pack_code_mode::forms, shelf_forms])
}

/// The bytes the door makes of a verb's JSON arguments.
fn door(verb: &Name, args: &Value) -> Vec<u8> {
    let read = host_forms().args(verb, &args.to_string(), None).unwrap();
    read.unwrap_or_else(|not| panic!("{not}"))
}

/// The fence with a projection that types the book and the page, and how many answers it was handed.
fn fence() -> (Arc<dyn InProgramFence>, Arc<AtomicUsize>) {
    let handed = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&handed);
    let project: Arc<dyn Fn(&Name, &[u8]) -> Option<Value> + Send + Sync> =
        Arc::new(move |verb, bytes| {
            count.fetch_add(1, Ordering::SeqCst);
            if verb == &FIND {
                Some(json!({"id": TOKEN, "title": decode::<Book>(bytes).title}))
            } else {
                (verb == &OPEN).then(|| json!(decode::<String>(bytes)))
            }
        });
    (QuickJs::fence(Arc::new(host_forms()), project), handed)
}

/// A guest stepped by hand.
struct Guest(Box<dyn InProgramGuest>);

impl Guest {
    fn load(fence: &dyn InProgramFence, code: &str) -> Self {
        let mut fuel = u64::MAX;
        Self(fence.load(code.as_bytes(), b"", &mut fuel).unwrap())
    }

    fn step(&mut self, answer: Option<ImportAnswer>) -> GuestStep {
        let mut fuel = u64::MAX;
        self.0.step(answer, &mut fuel)
    }

    fn answered(&mut self, output: Vec<u8>) -> GuestStep {
        self.step(Some(ImportAnswer::Answered { output }))
    }
}

fn asks(import: Name, args: Vec<u8>) -> GuestStep {
    GuestStep::Import { import, args }
}

fn finished(step: GuestStep) -> Value {
    let GuestStep::Done { output } = step else {
        panic!("the guest did not finish: {step:?}");
    };
    serde_json::from_slice(&output).unwrap()
}

#[test]
fn an_awaited_answer_holds_the_token_and_finish_writes_it() {
    let (fence, handed) = fence();
    let code = r#"const found = await globalThis.__callVerb("shelf.find", "a book", "model");
        finish(found.id);"#;
    let mut guest = Guest::load(&*fence, code);
    assert_eq!(guest.step(None), asks(FIND, encode(&"a book")));
    let output = TOKEN.as_bytes().to_vec();
    assert_eq!(guest.answered(book()), GuestStep::Done { output });
    assert_eq!(handed.load(Ordering::SeqCst), 1);
}

#[test]
fn a_token_or_a_whole_id_handed_back_is_the_doors_own_call_in_every_view() {
    let whole = encode(&Named { id: id() });
    for id in [json!(TOKEN), json!(id())] {
        assert_eq!(door(&OPEN, &json!({ "id": id })), whole);
    }
    let (fence, _) = fence();
    for found in ["", r#", "model""#] {
        for opened in ["", r#", "model""#] {
            let code = format!(
                r#"const found = await globalThis.__callVerb("shelf.find", "a book"{found});
                finish([await globalThis.__callVerb("shelf.open", {{id: found.id}}{opened})]);"#
            );
            let mut guest = Guest::load(&*fence, &code);
            assert_eq!(guest.step(None), asks(FIND, encode(&"a book")));
            assert_eq!(guest.answered(book()), asks(OPEN, whole.clone()));
            assert_eq!(
                finished(guest.answered(encode(&"page one"))),
                json!(["page one"])
            );
        }
    }
}

#[test]
fn only_the_word_model_asks_for_the_projection() {
    let (fence, handed) = fence();
    let whole = host_forms().output(&FIND, &book()).unwrap();
    assert_eq!(whole["id"], json!(id()));
    for third in ["", ", undefined", ", true", ", 'whole'", ", ['model']"] {
        let code = format!("finish(await globalThis.__callVerb('shelf.find', 'a book'{third}));");
        let mut guest = Guest::load(&*fence, &code);
        assert_eq!(guest.step(None), asks(FIND, encode(&"a book")));
        assert_eq!(finished(guest.answered(book())), whole);
    }
    assert_eq!(handed.load(Ordering::SeqCst), 0);
}

/// What the call shows its program, as an ordinary call and in the model view, and how many of the two answers
/// reached the projection.
fn shown(call: &str, answer: &ImportAnswer) -> ([Value; 2], usize) {
    let (fence, handed) = fence();
    let shown = ["", r#", "model""#].map(|view| {
        let code = format!(
            "try {{
                finish({{value: await globalThis.__callVerb({call}{view})}});
            }} catch (e) {{
                finish([e.name, e.word, e.message, e instanceof Denied, e instanceof Held]);
            }}"
        );
        let mut guest = Guest::load(&*fence, &code);
        assert!(matches!(guest.step(None), GuestStep::Import { .. }));
        finished(guest.step(Some(answer.clone())))
    });
    (shown, handed.load(Ordering::SeqCst))
}

#[test]
fn an_answer_the_projection_does_not_type_is_shown_as_an_ordinary_call_shows_it() {
    // The projection types the page itself, so both views agree on it.
    let typed = r#""shelf.open", {id: "b1"}"#;
    // This host has no form for that verb.
    let plain = r#""elsewhere.read", null"#;
    for (call, output, value) in [
        (typed, encode(&"page one"), json!("page one")),
        (plain, br#"{"n":3}"#.to_vec(), json!({"n": 3})),
        (plain, b"plain text".to_vec(), json!("plain text")),
        (plain, vec![b'a', 0xff], json!("a\u{fffd}")),
    ] {
        let value = json!({ "value": value });
        let (shown, handed) = shown(call, &ImportAnswer::Answered { output });
        assert_eq!(shown, [value.clone(), value]);
        assert_eq!(handed, 1, "the model view's answer alone");
    }
}

#[test]
fn an_answer_the_projector_declines_is_shown_raw_and_never_in_its_whole_form() {
    let fence = QuickJs::fence(Arc::new(host_forms()), Arc::new(|_, _| None));
    // The page's bytes are its length, 8, and its text. That is no JSON, so the raw text keeps the 8.
    let page = encode(&"page one");
    assert_eq!(page, b"\x08page one");
    let opened = |view: &str| {
        let code =
            format!(r#"finish([await globalThis.__callVerb("shelf.open", {{id: "b1"}}{view})]);"#);
        let mut guest = Guest::load(&*fence, &code);
        assert_eq!(guest.step(None), asks(OPEN, encode(&Named { id: id() })));
        finished(guest.answered(page.clone()))
    };
    assert_eq!(opened(r#", "model""#), json!(["\u{8}page one"]));
    assert_eq!(opened(""), json!(["page one"]));
}

/// The fence a host registers has no projection of ids yet: its model view is the whole one.
#[test]
fn the_registered_fence_shows_a_model_call_the_whole_value() {
    let code = br#"finish(await globalThis.__callVerb("shelf.find", "a book", "model"));"#;
    let mut runner = fenced_runner_with_forms(Arc::new(host_forms())).unwrap();
    let guest = ContentHash::of(code);
    let start = RunnerStart::new(guest, vec![], FENCE_JS_IN_PROGRAM, vec![FIND]);
    let asked = runner.start([1; 32], RunnerInstance::new([2; 32]), &start, code);
    let answer = ImportAnswer::Answered { output: book() };
    let ended = runner.resume([1; 32], &asked.resume_with(answer).unwrap());
    let RunnerStep::Done { output } = ended else {
        panic!("the guest did not finish: {ended:?}");
    };
    let shown: Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(shown, host_forms().output(&FIND, &book()).unwrap());
    assert_eq!(shown["id"], json!(id()));
}

#[test]
fn a_refused_held_or_withheld_call_never_reaches_the_projection() {
    let call = r#""shelf.find", "a book""#;
    let refused = Name::new("shelf.closed");
    for (answer, word, name) in [
        (
            ImportAnswer::Refused {
                word: refused.clone(),
            },
            refused.clone(),
            "Denied",
        ),
        (
            ImportAnswer::DoneNotAtHand {
                word: ANSWER_WITHHELD,
            },
            ANSWER_WITHHELD,
            "Denied",
        ),
        (ImportAnswer::held(), IMPORT_HELD, "Held"),
    ] {
        let thrown = json!([name, word, word, name == "Denied", name == "Held"]);
        assert_eq!(shown(call, &answer), ([thrown.clone(), thrown], 0));
    }
    // One that the program does not catch ends it as it ends an ordinary call.
    let (fence, handed) = fence();
    let code = format!("await globalThis.__callVerb({call}, 'model');");
    for (answer, word) in [
        (ImportAnswer::Refused { word: refused }, GUEST_TRAPPED),
        (ImportAnswer::held(), IMPORT_HELD),
    ] {
        let mut guest = Guest::load(&*fence, &code);
        assert_eq!(guest.step(None), asks(FIND, encode(&"a book")));
        assert_eq!(guest.step(Some(answer)), GuestStep::Trapped { word });
    }
    assert_eq!(handed.load(Ordering::SeqCst), 0);
}

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("shelf.home"), &[]))
}

/// A checker with one finding, which names the request it was handed.
struct Checker;

impl LocalPort for Checker {
    fn call(&self, _: &Name, request: &[u8]) -> Result<Vec<u8>, Refusal> {
        let finding = TypeDiagnostic {
            line: 1,
            column: 1,
            code: "TS1".into(),
            message: ContentHash::of(request).short(),
        };
        Ok(forms::encode(&TypeDiagnostics {
            status: TypecheckStatus::Checked,
            diagnostics: vec![finding],
            truncated: 0,
        }))
    }
}

fn vault() -> Vault {
    let code_mode = pack_code_mode::declaration();
    let build = Build::default()
        .with_pack(code_mode.clone(), pack_code_mode::body())
        .with_pack(shelf(), Shelf);
    let mut v = Vault::open(build);
    v.install(&code_mode);
    v.install(&shelf());
    v.never_ask_for_reversible_work();
    let review = v.set(None, keys::OUTSIDE_CODE_REVIEW, Setting::Bool(false));
    done(review, &setting::SET);
    v
}

/// The vault behind a host that has the JavaScript fence under the name `offered`, and a checker.
fn host(v: &mut Vault, offered: Name) -> Host {
    v.close();
    let mut opening = v.machine.opening();
    opening.compiled = v.build.compiled.clone();
    opening.bodies = v.build.bodies.clone();
    let runner = Runner::new(vec![(offered, fence().0)]).unwrap();
    let budget = RunnerBudget {
        fuel: u64::MAX,
        step: Duration::from_secs(60),
        setting: Name::new("shelf.step"),
    };
    opening.ports.runner = Some(Box::new(BoundedRunner { runner, budget }));
    opening.ports.local.insert(checker::PORT, Arc::new(Checker));
    open(opening)
}

fn run(host: &mut Host, call: &str, verb: &Name, args: Vec<u8>) -> RunAnswer {
    let call = CallId::of(&[call.as_bytes()]);
    let frame = ActInput {
        args,
        ..ActInput::default()
    };
    let answer = host.call_with_this_machines_key(call, verb.clone(), frame.encode(), home());
    decode(&done(answer.unwrap(), verb).0)
}

fn input(language: &str, code: &str, model_ids: Option<bool>) -> Value {
    let mut input = json!({
        "code": code, "input": [], "imports": [FIND, OPEN], "source": "Vault", "framed": [],
        "language": language
    });
    if let Some(asked) = model_ids {
        input["model_ids"] = asked.into();
    }
    input
}

#[test]
fn a_run_that_asks_is_shown_the_token_and_every_other_run_the_whole_id() {
    let mut v = vault();
    let mut host = host(&mut v, FENCE_JS_IN_PROGRAM);
    let typescript = r#"const found = (await shelf.find("a book")) as { id: string };
        const page: unknown = await shelf.open({ id: found.id });
        finish(page === "page one" ? found.id : "another page");"#;
    let javascript = r#"const found = await shelf.find("a book");
        const page = await shelf.open({ id: found.id });
        finish(page === "page one" ? found.id : "another page");"#;
    for (language, code, status) in [
        ("typescript", typescript, TypecheckStatus::Checked),
        ("javascript", javascript, TypecheckStatus::NotChecked),
    ] {
        let [model, whole, declined] = [Some(true), None, Some(false)].map(|asked| {
            let args = door(&verbs::EXECUTE, &input(language, code, asked));
            let call = format!("{language} {asked:?}");
            let answer = run(&mut host, &call, &verbs::EXECUTE, args);
            assert_eq!(answer.state, RunState::Finished);
            assert_eq!(answer.calls, 2);
            answer
        });
        assert_eq!(model.output, TOKEN.as_bytes());
        assert_eq!(whole.output, id().to_hex().as_bytes());
        assert_eq!(declined.output, whole.output);
        assert_eq!(model.type_diagnostics.status, status);
        assert_eq!(model.type_diagnostics, whole.type_diagnostics);
    }
}

#[test]
fn a_resume_shows_ids_as_the_run_was_opened() {
    let mut v = vault();
    // A host with no JavaScript fence keeps both runs and fails them before their first call.
    let mut fenceless = host(&mut v, FENCE_IN_PROGRAM);
    let code = r#"finish((await shelf.find("a book")).id);"#;
    let stopped = [Some(true), None].map(|asked| {
        let args = door(&verbs::EXECUTE, &input("javascript", code, asked));
        run(&mut fenceless, &format!("{asked:?}"), &verbs::EXECUTE, args)
    });
    fenceless.close();
    let mut host = host(&mut v, FENCE_JS_IN_PROGRAM);
    for (stopped, shown) in stopped.iter().zip([TOKEN.to_owned(), id().to_hex()]) {
        assert!(matches!(stopped.state, RunState::Failed { .. }));
        assert_eq!(stopped.calls, 0);
        let named = encode(&RunNamed { run: stopped.run });
        let resumed = run(&mut host, &shown, &verbs::RESUME, named);
        assert_eq!(resumed.state, RunState::Finished);
        assert_eq!(resumed.output, shown.as_bytes());
    }
}

#[test]
fn a_resume_withholds_a_journalled_answer_in_either_view() {
    let mut v = vault();
    let mut host = host(&mut v, FENCE_JS_IN_PROGRAM);
    let code = r#"let word;
        try {
            await shelf.find("a book");
        } catch (e) {
            word = e.word;
        }
        if (word === undefined) throw Error("stopped after its call");
        finish(word);"#;
    for asked in [Some(true), None] {
        let args = door(&verbs::EXECUTE, &input("javascript", code, asked));
        let stopped = run(&mut host, &format!("{asked:?}"), &verbs::EXECUTE, args);
        assert!(matches!(stopped.state, RunState::Failed { .. }));
        assert_eq!(stopped.calls, 1);
        let named = encode(&RunNamed { run: stopped.run });
        let resumed = run(
            &mut host,
            &format!("{asked:?} again"),
            &verbs::RESUME,
            named,
        );
        assert_eq!(resumed.state, RunState::Finished);
        assert_eq!(resumed.output, ANSWER_WITHHELD.as_str().as_bytes());
    }
}

#[test]
fn the_door_writes_an_input_that_does_not_ask_as_it_always_did() {
    let code = "finish('')";
    let ordinary = encode(&Execute {
        code: code.into(),
        input: vec![],
        imports: vec![FIND, OPEN],
        source: CodeSource::Vault,
        framed: vec![],
        language: ProgramLanguage::JavaScript,
    });
    let written = |asked| door(&verbs::EXECUTE, &input("javascript", code, asked));
    assert_eq!(written(None), ordinary);
    assert_eq!(written(Some(false)), ordinary);
    assert_eq!(written(Some(true)), [ordinary, vec![1]].concat());

    let schema = host_forms().schema(&forms::names::EXECUTE).unwrap();
    assert_eq!(
        schema["properties"]["model_ids"],
        json!({"type": "boolean"})
    );
    let required = schema["required"].as_array().unwrap();
    assert!(!required.contains(&json!("model_ids")));
}
