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
    ANSWER_WITHHELD, FENCE_JS_IN_PROGRAM, GuestStep, InProgramFence, InProgramGuest,
};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, ContentHash, CoreCalls, Declaration,
    FormWalker, HookOutcome, HookPoint, ImportAnswer, Pin, VerbDecl, Version, read_input,
};
use host_home as _;
use host_node::Host;
use host_node::fenced_js::QuickJs;
use host_node::forms::Forms;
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
