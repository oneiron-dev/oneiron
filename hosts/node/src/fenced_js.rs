//! One QuickJS component instance per guest, each from the memory the component
//! was built with: the interpreter booted, the SDK and the loader in place. Its
//! Wasmtime future suspends on a verb import, and now and then for a look at the
//! run's deadline; dropping it drops the suspended stack and Store together.

mod engine;
mod model_view;

pub use model_view::Project;

use crate::code_mode_help;
use crate::fenced_code::GUEST_TRAPPED;
use crate::forms::{DOOR_FRAME, Forms};
use crate::runner::{GuestStep, InProgramFence, InProgramGuest};
use crate::ts_compile::compile_ts_to_js;
use core_base::register::Name;
use core_pack_api::ImportAnswer;
use core_pack_api::runner::{HELP, IMPORT_HELD, RunValues, TrapText, run_expired, run_values};
use core_rows::time::{GuestPhase, GuestSpan, StepHandle};
use model_view::{Call, View};
use serde_json::{Value, json};
use std::future::poll_fn;
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{Context, Poll, Waker};
use wasmtime::component::{Component, HasSelf, Linker};
use wasmtime::{Engine, Store, StoreContextMut, StoreLimits, StoreLimitsBuilder};

wasmtime::component::bindgen!({
    path: "../../components/code-run-quickjs/artifacts/code-run.wit",
    world: "guest",
    exports: { default: async },
});

/// The component of `components/code-run-quickjs`, pinned and compiled by this crate's `build.rs`.
const NATIVE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/code-run.cwasm"));
/// The fuel a program burns between two looks at the run's deadline: some milliseconds of work.
const LOOK_EVERY: u64 = 10_000_000;
const MESSAGE: usize = 1 << 20;
// QuickJS tracks 24 MiB itself; allow room for the interpreter and canonical ABI.
const MEMORY: usize = 32 << 20;
const OUTPUT: usize = 24 << 20;
/// The clock and the seed of a guest that no act runs: the one that proves the component ([`QuickJs::admitted`]).
const PROOF_MS: u64 = 1_700_000_000_000;
const PROOF_SEED: u64 = 0x4f6e_6569_726f_6e31;
/// The component heads the text of an uncaught error with a line of its own: this, then a position.
const SAID: &str = "oneiron-guest-error/1 ";

/// The one load of native code in the engine. An engine set otherwise than the build's refuses it.
fn native(engine: &Engine) -> wasmtime::Result<Component> {
    // SAFETY: these bytes are this crate's own build's, a part of the program: no input reaches them.
    unsafe { Component::deserialize(engine, NATIVE) }
}

/// The fence of [`QuickJs::fence`].
struct Projecting {
    forms: Arc<Forms>,
    project: Arc<Project>,
}

/// A component admitted only after its typed links and a real JS probe agree.
pub struct QuickJs(GuestPre<Step>);

impl QuickJs {
    /// The JavaScript fence over the host's `forms`. `project` writes the answers
    /// of the calls that ask for the model view; no other call reaches it.
    pub fn fence(forms: Arc<Forms>, project: Arc<Project>) -> Arc<dyn InProgramFence> {
        Arc::new(Projecting { forms, project })
    }

    /// The component this host was built with, once its links and a real program agree.
    pub fn admitted() -> wasmtime::Result<Self> {
        let engine = Engine::new(&engine::config())?;
        let component = native(&engine)?;
        let mut linker = Linker::new(&engine);
        Guest::add_to_linker::<_, HasSelf<_>>(&mut linker, |step| step)?;
        // The generated imports only see &mut Step. Link verb-call with the
        // Store context so we can settle and renew fuel across a suspension.
        linker
            .allow_shadowing(true)
            .root()
            .func_wrap_async("verb-call", |store, (name, input)| {
                Box::new(verb_call(store, name, input))
            })?;
        let fence = Self(GuestPre::new(linker.instantiate_pre(&component)?)?);
        let mut fuel = core_machine::CODE_GUEST_BUDGET_DEFAULT as u64;
        let probe = "const inc = x => x + 1n; finish(String(inc(await Promise.resolve(41n))))";
        let request = Request {
            body: json!([probe, ""]).to_string(),
            syntax: None,
        };
        // Not cut by the deadline of the run that happens to be the first: its answer stands for all.
        let mut guest = fence.program(request, Arc::default(), Arc::new(|_, _| None), None);
        wasmtime::ensure!(
            matches!(guest.step(None, &mut fuel), GuestStep::Done { output } if output == b"42"),
            "QuickJS probe failed"
        );
        Ok(fence)
    }

    /// A program that suspends for a look at the run's deadline each `look_every` units of fuel, and that no act runs.
    fn program(
        &self,
        request: Request,
        forms: Arc<Forms>,
        project: Arc<Project>,
        look_every: Option<u64>,
    ) -> Program {
        self.program_observed(request, forms, project, look_every, None, None)
    }

    fn program_observed(
        &self,
        request: Request,
        forms: Arc<Forms>,
        project: Arc<Project>,
        look_every: Option<u64>,
        steps: Option<StepHandle>,
        values: Option<RunValues>,
    ) -> Program {
        let port = Arc::default();
        let step = Step::new(
            request.body,
            forms,
            project,
            Arc::clone(&port),
            steps.clone(),
            values,
        );
        Program {
            port,
            run: Some(Box::pin(Self::run(
                self.0.clone(),
                step,
                look_every,
                steps.clone(),
            ))),
            said: None,
            syntax: request.syntax,
            steps,
        }
    }

    async fn run(
        pre: GuestPre<Step>,
        step: Step,
        look_every: Option<u64>,
        steps: Option<StepHandle>,
    ) -> Ended {
        let budget = step.port.lock().unwrap().fuel;
        let start_span = steps.as_ref().map(|s| s.guest_span(GuestPhase::WasmStart));
        let mut store = Store::new(pre.engine(), step);
        store.limiter(|step| &mut step.limits);
        let setup = (|| -> wasmtime::Result<()> {
            store.set_fuel(budget)?;
            store.fuel_async_yield_interval(look_every)?;
            Ok(())
        })();
        let inst = match setup {
            Ok(()) => pre.instantiate_async(&mut store).await,
            Err(e) => Err(e),
        };
        drop(start_span);
        let result = match inst {
            Ok(guest) => {
                store.data_mut().run_span =
                    steps.as_ref().map(|s| s.guest_span(GuestPhase::WasmRun));
                let res = guest.call_run_step(&mut store, RUN).await;
                store.data_mut().run_span = None;
                res
            }
            Err(e) => Err(e),
        };
        let remaining_fuel = store.get_fuel();
        if let Ok(fuel) = remaining_fuel {
            store.data().port.lock().unwrap().fuel = fuel;
        }
        let said_flag = store.data().said;
        let output = std::mem::take(&mut store.data_mut().output);
        {
            let _drop_span = steps.as_ref().map(|s| s.guest_span(GuestPhase::WasmDrop));
            drop(store);
        }
        remaining_fuel?;
        let step = match result? {
            Ok(step) => step,
            // RUN finished with the whole text of the error before it threw on.
            Err(_) if said_flag => return Ok(Err(String::from_utf8(output)?)),
            Err(said) => return Ok(Err(said)),
        };
        wasmtime::ensure!(step.proposals.is_empty(), "unexpected guest proposals");
        Ok(Ok(output))
    }
}

/// How a program ended: with its output, or on an uncaught error with what that said. The outer
/// error is the fence's own (its fuel, its stack, its memory), which has no word of the program's.
type Ended = wasmtime::Result<Result<Vec<u8>, String>>;

// Keep even long guest messages (including 20,000 CJK characters), but bound
// the diagnostic stored with a failed run. Reserve room for the location.
const DIAGNOSTIC_BYTES: usize = 64 * 1024;

fn uncaught(said: &str, syntax: Option<(usize, usize)>) -> TrapText {
    let (position, text) = said
        .strip_prefix(SAID)
        .and_then(|rest| rest.split_once('\n'))
        .unwrap_or(("", said));
    // The SDK and component both send only L:C, never a stack or file name.
    let at = position
        .split_once(':')
        .and_then(|(l, c)| Some((l.parse::<usize>().ok()?, c.parse::<usize>().ok()?)))
        .filter(|&(l, c)| l > 0 && c > 0)
        .or_else(|| syntax.filter(|_| text.starts_with("SyntaxError:")));
    let mut message = text[..text.floor_char_boundary(DIAGNOSTIC_BYTES - 64)].to_owned();
    if message.len() < text.len() {
        message.push('…');
    }
    if let Some((line, column)) = at {
        message.push_str(&format!(" (at line {line}:{column})"));
    }
    TrapText::new(&message)
}

// run-step's own script limit is one message. Pass code and input as separate
// data to this fixed loader, not as literals which could overflow that limit.
// runnerStart consumes the request once. runnerCall carries JSON both ways;
// only the first slot in the reply can mark a refusal, never the value itself,
// and only a third slot marks a hold. A hold is no refusal: it throws Held,
// which is not a Denied. The Held thrown for the host's hold is kept in a
// block the program cannot reach; only that one escaping is told to the host
// (runnerHeld), which ends the guest on the hold only if it gave one.
// "model" as the third argument asks to be shown the answer in the model view;
// a call without it is carried as it always was.
// Any other error that escapes is told to the host as its text (said): its name
// and message, and a Denied's word where the message does not have it. An error
// has no length the component is sure to hand over, so the text goes the way of
// a finished answer, which is sent in as many frames as it needs (finish puts
// U+FFFD for half a surrogate pair), and runnerSaid says that this is what it
// is. An error that gives no text is thrown as it is.
// The component is built with this same text compiled in its memory (its build.py):
// a step whose source it is runs that. A change here is a new component.
const RUN: &str = include_str!("../../../components/code-run-quickjs/loader.js");
/// The host verbs of the loader, one a line: the component is built with these names bound.
const LOADER_VERBS: &str = include_str!("../../../components/code-run-quickjs/loader-verbs.txt");

// The component freezes oneiron before installing __callVerb. Keep the SDK
// lexical. Capture the caller before awaiting: a refusal is constructed in
// the loader, after the guest's stack has unwound. Never replace a Held.
const SDK: &str = r#"
const __send = globalThis.__callVerb;
const __sites = new WeakMap();
const __callVerb = async function(verb, args, view) {
    "use strict";
    const site = new Error();
    try { return await __send(verb, args, view); }
    catch (e) {
        if (e instanceof Denied) {
            e.verb = verb;
            __sites.set(e, {stack: site.stack, global: this === globalThis});
        }
        throw e;
    }
};
globalThis.__callVerb = __callVerb;
const oneiron = new Proxy(Object.freeze({
    clock: globalThis.oneiron.clock, random: globalThis.oneiron.random, call: __callVerb
}), {
    get(obj, ns) {
        if (typeof ns !== "string" || ns in obj || ns === "then") return obj[ns];
        return new Proxy(Object.create(null), {
            get: (_, name) => typeof name === "string" && name !== "then"
                ? args => __callVerb(`${ns}.${name}`, args) : undefined
        });
    }
});
const pages = Object.freeze({
    create: args => __callVerb("artifacts.upload", args),
    revise: args => __callVerb("artifacts.revise", args),
    preview: args => __callVerb("artifacts.page.read", args),
    publish: args => __callVerb("artifacts.publish", args),
    comments: args => __callVerb("artifacts.threads", args),
    data: Object.freeze({
        set: args => __callVerb("artifacts.data.set", args),
        get: args => __callVerb("artifacts.data.get", args),
        list: args => __callVerb("artifacts.data.list", args)
    }),
    broadcast: args => __callVerb("artifacts.broadcast", args),
    presence: args => __callVerb("artifacts.presence", args)
});
"#;

// The fixed loader sends String(e), not e.stack. Measure the last line before
// the program in that very AsyncFunction, including the loader's input line.
// Send only a numeric position in its own script, in the component's format.
const BEGIN: &str = "const __base = new Error(); try {";
const CATCH: &str = r#"
} catch (e) {
    if (!(e instanceof Error) || e instanceof Held) throw e;
    const site = __sites.get(e);
    let text = `${e.name}: ${e.message}`;
    if (site) {
        text = `Denied(${e.word}) on verb ${e.verb}: ${e.message}`;
        // Existing global callers, including help(), read the original first line.
        if (site.global) {
            const why = e.message.includes(e.word) ? e.message : `${e.word}: ${e.message}`;
            text = `Denied: ${why}\n${text}`;
        }
    }
    const frame = /([^()\s]+):(\d+):(\d+)\)?$/gm;
    const base = frame.exec(__base.stack);
    let at = "-";
    if (base) {
        frame.lastIndex = 0;
        const stack = site ? site.stack : e.stack;
        // Skip Code Mode's generated callers, but report the line in the full
        // script: original_location subtracts the preamble before source mapping.
        const skip = site && typeof __codeModePreamble === "number" ? __codeModePreamble : 0;
        let m;
        while ((m = frame.exec(stack))) {
            const line = m[2] - base[2];
            if (m[1] === base[1] && line > skip) {
                at = `${line}:${m[3]}`;
                break;
            }
        }
    }
    throw `oneiron-guest-error/1 ${at}\n${text.replace(/[\x00-\x09\x0b-\x1f\x7f]/g, " ")}`;
}
"#;

struct Request {
    body: String,
    // A parse error prevents even the SDK catch from running. Keep the
    // parser's source coordinates, but let QuickJS speak for itself.
    syntax: Option<(usize, usize)>,
}

fn request(code: &[u8], input: &[u8]) -> anyhow::Result<Request> {
    anyhow::ensure!(code.len() <= MESSAGE, "oversize guest source");
    let source = std::str::from_utf8(code)?;
    let mut syntax = None;
    let (code, args) = match core_gate::call::sandboxed_input(input) {
        Some((verb, args)) => {
            let js = compile_ts_to_js(source, "verb.ts")?;
            let name = serde_json::to_string(verb.as_str())?;
            // Keep the verb's `var` bindings out of the SDK's scope. Open the
            // function on the base line so its first source line is still 1.
            let code = format!(
                "{SDK}const verb = {name};\n\
                 {BEGIN} return await (async () => {{\n{js}\n}})();{CATCH}"
            );
            (code, args)
        }
        None => {
            // A host proving the raw component has no act. Keep that program
            // verbatim unless it uses the SDK; every Gate start has run values.
            let act = run_values().is_some();
            let mut js = compile_ts_to_js(source, "guest.js").unwrap_or_else(|e| {
                if act {
                    syntax = Some((e.line, e.column));
                }
                source.to_owned()
            });
            if act || js.contains("pages") || js.contains("oneiron.") {
                js = format!("{SDK}{BEGIN}\n{js}{CATCH}");
            }
            (js, input)
        }
    };
    anyhow::ensure!(
        code.len() <= MESSAGE && args.len() <= MESSAGE,
        "oversize JS step"
    );
    Ok(Request {
        body: serde_json::to_string(&(code, std::str::from_utf8(args)?))?,
        syntax,
    })
}

impl InProgramFence for Projecting {
    fn load(
        &self,
        code: &[u8],
        input: &[u8],
        fuel: &mut u64,
    ) -> Result<Box<dyn InProgramGuest>, Name> {
        self.load_observed(code, input, fuel, None)
    }

    fn load_observed(
        &self,
        code: &[u8],
        input: &[u8],
        _fuel: &mut u64,
        steps: Option<StepHandle>,
    ) -> Result<Box<dyn InProgramGuest>, Name> {
        let request = request(code, input).map_err(|_| GUEST_TRAPPED)?;
        // Only a JS start loads and proves it, never a Python step or host startup.
        static READY: OnceLock<Option<QuickJs>> = OnceLock::new();
        let fence = READY
            .get_or_init(|| QuickJs::admitted().ok())
            .as_ref()
            .ok_or(crate::child::FENCE_NOT_PROVED)?;
        let (forms, project) = (self.forms.clone(), self.project.clone());
        Ok(Box::new(fence.program_observed(
            request,
            forms,
            project,
            Some(LOOK_EVERY),
            steps,
            run_values(),
        )))
    }
}

// Only Program::step polls the future. It lends the guest a step's fuel and
// takes back the remainder at the next import or on completion. Neither side
// holds the port lock while executing Wasm or while suspended.
#[derive(Default)]
struct Port {
    fuel: u64,
    answer: Option<ImportAnswer>,
    import: Option<GuestStep>,
    /// The program is suspended on its import, not for a look.
    waits: bool,
}

struct Program {
    port: Arc<Mutex<Port>>,
    run: Option<Pin<Box<dyn Future<Output = Ended> + Send>>>,
    /// What the program's uncaught error said, until the runner asks.
    said: Option<TrapText>,
    syntax: Option<(usize, usize)>,
    steps: Option<StepHandle>,
}

impl Drop for Program {
    fn drop(&mut self) {
        if let Some(run) = self.run.take() {
            let _drop_span = self
                .steps
                .as_ref()
                .map(|s| s.guest_span(GuestPhase::WasmDrop));
            drop(run);
        }
    }
}

impl InProgramGuest for Program {
    fn step(&mut self, answer: Option<ImportAnswer>, fuel: &mut u64) -> GuestStep {
        *self.port.lock().unwrap() = Port {
            fuel: *fuel,
            answer,
            ..Port::default()
        };
        let Some(run) = self.run.as_mut() else {
            return GuestStep::Trapped {
                word: GUEST_TRAPPED,
            };
        };
        // A program that waits on its import goes on with the caller's resume alone. One suspended for a look
        // goes on at once, or, its run's time over, never: the runner drops it.
        let result = loop {
            let polled = run.as_mut().poll(&mut Context::from_waker(Waker::noop()));
            if polled.is_ready() || self.port.lock().unwrap().waits || run_expired() {
                break polled;
            }
        };
        if result.is_ready() {
            self.run = None;
        }
        let mut port = self.port.lock().unwrap();
        *fuel = port.fuel;
        let trapped = GuestStep::Trapped {
            word: GUEST_TRAPPED,
        };
        match result {
            Poll::Ready(Ok(Ok(output))) => GuestStep::Done { output },
            // Ended on the hold the host gave it (runnerHeld), else on its own error.
            Poll::Ready(Ok(Err(said))) => port.import.take().unwrap_or_else(|| {
                self.said = Some(uncaught(&said, self.syntax));
                trapped
            }),
            Poll::Ready(Err(e))
                if e.downcast_ref::<wasmtime::Trap>() == Some(&wasmtime::Trap::OutOfFuel) =>
            {
                GuestStep::OutOfFuel
            }
            // Waiting on its import; any other end is a trap of the fence's, or the run's time is over.
            Poll::Pending | Poll::Ready(Err(_)) => port.import.take().unwrap_or(trapped),
        }
    }

    fn trap_text(&mut self) -> Option<TrapText> {
        self.said.take()
    }
}

fn arguments(forms: &Forms, call: &str) -> Result<(Name, Vec<u8>, View), String> {
    let Call(name, input, view) = serde_json::from_str(call).map_err(|_| DOOR_FRAME.to_owned())?;
    let verb = Name::parse(&name).map_err(|_| DOOR_FRAME.to_owned())?;
    let args = match forms.args(&verb, input.get(), None) {
        Some(result) => result.map_err(|not| not.to_string())?,
        None => match input.get() {
            "null" => Vec::new(),
            text if text.starts_with('"') => serde_json::from_str::<String>(text)
                .map_err(|_| DOOR_FRAME.to_owned())?
                .into_bytes(),
            text => text.as_bytes().to_vec(),
        },
    };
    Ok((verb, args, view))
}

fn reply(step: &Step, verb: &Name, view: View, answer: ImportAnswer) -> String {
    match answer {
        ImportAnswer::Answered { output } => {
            let typed = match view {
                View::Model => (step.project)(verb, &output),
                View::Whole => step.forms.output(verb, &output),
            };
            let value = typed.unwrap_or_else(|| {
                serde_json::from_slice(&output).unwrap_or_else(|_| {
                    Value::String(String::from_utf8_lossy(&output).into_owned())
                })
            });
            json!([null, value]).to_string()
        }
        ImportAnswer::DoneNotAtHand { word } if word == IMPORT_HELD => {
            json!([word.as_str(), word.as_str(), true]).to_string()
        }
        ImportAnswer::Refused { word } | ImportAnswer::DoneNotAtHand { word } => {
            json!([word.as_str(), word.as_str()]).to_string()
        }
    }
}

async fn verb_call(
    mut store: StoreContextMut<'_, Step>,
    name: String,
    input: String,
) -> wasmtime::Result<(Result<String, String>,)> {
    if name != "runnerCall" {
        return Ok((store.data_mut().verb_call(name, input),));
    }
    let (verb, args, view) = match arguments(&store.data().forms, &input) {
        Ok(call) => call,
        Err(message) => return Ok((Ok(json!([DOOR_FRAME, message]).to_string()),)),
    };
    store.data_mut().run_span = None;
    let port = Arc::clone(&store.data().port);
    *port.lock().unwrap() = Port {
        fuel: store.get_fuel()?,
        import: Some(GuestStep::Import {
            import: verb.clone(),
            args,
        }),
        ..Port::default()
    };
    let (answer, budget) = poll_fn(|_| {
        let mut port = port.lock().unwrap();
        match port.answer.take() {
            Some(answer) => Poll::Ready((answer, port.fuel)),
            None => {
                port.waits = true;
                Poll::Pending
            }
        }
    })
    .await;
    store.set_fuel(budget)?;
    let steps = store.data().steps.clone();
    store.data_mut().run_span = steps.as_ref().map(|s| s.guest_span(GuestPhase::WasmRun));
    let step = store.data_mut();
    step.held |= answer == ImportAnswer::held();
    let said = match answer {
        ImportAnswer::Answered { output } if verb == HELP => help(&step.forms, &input, &output),
        answer => reply(step, &verb, view, answer),
    };
    Ok((Ok(said),))
}

/// What the program's `help(...)` is handed: its text, or its refusal, which the loader throws as a `Denied`.
fn help(forms: &Forms, call: &str, facts: &[u8]) -> String {
    let asked = serde_json::from_str(call).map(|mut call: Value| call[1].take());
    match code_mode_help::in_a_program(forms, asked.unwrap_or_default(), facts) {
        Ok(text) => json!([null, text]).to_string(),
        Err(why) => json!([code_mode_help::REFUSED, why]).to_string(),
    }
}

struct Step {
    request: Option<String>,
    forms: Arc<Forms>,
    project: Arc<Project>,
    port: Arc<Mutex<Port>>,
    limits: StoreLimits,
    /// What every read of the guest's clock answers: a run has one moment, that of its act.
    now_ms: u64,
    seed: u64,
    output: Vec<u8>,
    finished: bool,
    /// The host has handed this guest a hold: only then may it end on one.
    held: bool,
    /// The output is what the program's uncaught error said, should the guest end on one.
    said: bool,
    steps: Option<StepHandle>,
    run_span: Option<GuestSpan>,
}

impl Step {
    fn new(
        request: String,
        forms: Arc<Forms>,
        project: Arc<Project>,
        port: Arc<Mutex<Port>>,
        steps: Option<StepHandle>,
        values: Option<RunValues>,
    ) -> Self {
        let (now_ms, seed) = values.map_or((PROOF_MS, PROOF_SEED), |told| {
            let (first, _) = told.seed.split_first_chunk().expect("of 32 bytes, eight");
            // From nothing next_byte makes nothing.
            (told.unix_ms, u64::from_le_bytes(*first).max(1))
        });
        Self {
            request: Some(request),
            forms,
            project,
            port,
            limits: StoreLimitsBuilder::new()
                .memory_size(MEMORY)
                .trap_on_grow_failure(true)
                .build(),
            now_ms,
            seed,
            output: Vec::new(),
            finished: false,
            held: false,
            said: false,
            steps,
            run_span: None,
        }
    }

    // Xorshift64 for repeatable guest data, not host entropy.
    fn next_byte(&mut self) -> u8 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed as u8
    }
}

fn denied<T>() -> Result<T, String> {
    Err("denied".into())
}

impl GuestImports for Step {
    fn clock_now_unix_ms(&mut self) -> u64 {
        self.now_ms
    }

    fn random_bytes(&mut self, length: u32) -> Result<Vec<u8>, String> {
        if length as usize > MESSAGE {
            return denied();
        }
        Ok((0..length).map(|_| self.next_byte()).collect())
    }

    fn output_text(&mut self, target: String, start: bool, frame: String) -> Result<u64, String> {
        let bytes = frame.len() as u64;
        match target.as_str() {
            "finish" if start => {
                self.finished = true;
                self.output.clear();
            }
            "finish" => (),
            "console" if self.finished => return Ok(bytes),
            "console" => (),
            _ => return denied(),
        }
        if self.output.len() + frame.len() > OUTPUT {
            return denied();
        }
        self.output.extend_from_slice(frame.as_bytes());
        Ok(bytes)
    }

    fn verb_names(&mut self) -> Result<Vec<String>, String> {
        Ok(LOADER_VERBS.lines().map(String::from).collect())
    }

    fn read_file(&mut self, _: String) -> Result<Vec<u8>, String> {
        denied()
    }

    fn credential_call(&mut self, _: CredentialInput) -> Result<String, String> {
        denied()
    }

    fn output_bytes(&mut self, _: String, _: Vec<u8>) -> Result<u64, String> {
        denied()
    }

    fn store_bytes(&mut self, _: bool, _: Vec<u8>) -> Result<u64, String> {
        denied()
    }

    fn proposal_open(&mut self, _: String) -> Result<u64, String> {
        denied()
    }

    fn proposal_chunk(&mut self, _: u64, _: Vec<u8>) -> Result<u64, String> {
        denied()
    }

    fn proposal_close(&mut self, _: u64) -> Result<u64, String> {
        denied()
    }

    fn agents_put(&mut self, _: AgentPutInput) -> Result<AgentPutOutput, String> {
        denied()
    }

    fn json_validate(&mut self, _: String, _: String) -> Result<bool, String> {
        denied()
    }

    fn verb_call(&mut self, name: String, _: String) -> Result<String, String> {
        match name.as_str() {
            "runnerStart" => self.request.take().ok_or_else(|| "denied".into()),
            // The Held thrown for a hold escaped the program. A guest the host
            // gave no hold cannot end on one: it traps as any guest error does.
            "runnerHeld" if self.held => {
                let ended = GuestStep::Trapped { word: IMPORT_HELD };
                self.port.lock().unwrap().import = Some(ended);
                Ok("null".into())
            }
            "runnerSaid" => {
                self.said = true;
                Ok("null".into())
            }
            _ => denied(),
        }
    }

    fn report_blocked(&mut self, _: String, _: String) -> Result<BlockedOutput, String> {
        denied()
    }

    fn ask(&mut self, _: PromptInput) -> Result<WaitOutput, String> {
        denied()
    }

    fn speak(&mut self, _: TextInput) -> Result<SpeechOutput, String> {
        denied()
    }

    fn think(&mut self, _: TextInput) -> Result<SpeechOutput, String> {
        denied()
    }

    fn express(&mut self, _: TextInput) -> Result<SpeechOutput, String> {
        denied()
    }
}

#[cfg(test)]
mod sandboxed_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::runner::with_run_values;

    /// Fuel counts the guest's own instructions, the same on every machine. A boot takes 58 million: a
    /// component without the snapshot, or one built with another loader or other verbs, fails here.
    #[test]
    fn a_run_starts_from_the_booted_interpreter() {
        let js = QuickJs::admitted().unwrap();
        let given = core_machine::CODE_GUEST_BUDGET_DEFAULT as u64;
        for _ in 0..2 {
            let mut fuel = given;
            let asked = request(
                b"globalThis.kept = (globalThis.kept ?? 0) + 1; finish(String(kept))",
                b"",
            );
            let mut guest = js.program(asked.unwrap(), Arc::default(), Arc::new(|_, _| None), None);
            let step = guest.step(None, &mut fuel);
            assert!(
                matches!(step, GuestStep::Done { output } if output == b"1"),
                "a fresh guest each run"
            );
            let used = given - fuel;
            assert!(used < 1_000_000, "the run used {used} fuel");
        }
    }

    /// Fuel consumed by one fixed JS program is deterministic and invariant across host optimizations.
    #[test]
    fn fixed_program_burns_exact_deterministic_fuel() {
        const FIXED_FUEL: u64 = 732_930;
        let js = QuickJs::admitted().unwrap();
        let fixed_code = concat!(
            "\n",
            "            const { items, scale } = JSON.parse(input);\n",
            "            let total = 0;\n",
            "            for (let i = 0; i < items.length; i++) {\n",
            "                const s = items[i];\n",
            "                for (let j = 0; j < s.length; j++) {\n",
            "                    total = (total * 31 + s.charCodeAt(j) * scale) % 1000003;\n",
            "                }\n",
            "            }\n",
            "            finish(JSON.stringify({ total, count: items.length }));\n",
            "        ",
        )
        .as_bytes();
        let fixed_input = br#"{"items":["heron","lantern","bridge","weir","mill"],"scale":7}"#;
        for _ in 0..2 {
            let given = core_machine::CODE_GUEST_BUDGET_DEFAULT as u64;
            let mut fuel = given;
            let mut guest = js.program(
                request(fixed_code, fixed_input).unwrap(),
                Arc::default(),
                Arc::new(|_, _| None),
                None,
            );
            let step = guest.step(None, &mut fuel);
            assert!(
                matches!(step, GuestStep::Done { ref output } if output == br#"{"total":421054,"count":5}"#),
                "unexpected step: {step:?}"
            );
            assert_eq!(given - fuel, FIXED_FUEL);
        }
    }

    /// Consecutive runs are isolated: no `globalThis` or prototype mutation leaks from a prior
    /// normal run, uncaught error/trap, or out-of-fuel run into the next guest.
    #[test]
    fn consecutive_runs_are_isolated_across_normal_trap_and_out_of_fuel() {
        let js = QuickJs::admitted().unwrap();
        let run = |code: &[u8], limit: u64| {
            let mut fuel = limit;
            let mut guest = js.program(
                request(code, b"").unwrap(),
                Arc::default(),
                Arc::new(|_, _| None),
                None,
            );
            guest.step(None, &mut fuel)
        };
        let default_fuel = core_machine::CODE_GUEST_BUDGET_DEFAULT as u64;
        assert!(matches!(
            run(b"globalThis.leaked = 'normal'; Object.prototype.polluted = 1; finish('ok');", default_fuel),
            GuestStep::Done { output } if output == b"ok"
        ));
        assert!(matches!(
            run(
                b"globalThis.leaked = 'trapped'; throw new Error('boom');",
                default_fuel
            ),
            GuestStep::Trapped { .. }
        ));
        assert!(matches!(
            run(b"globalThis.leaked = 'oof'; while (true) {}", 5_000_000),
            GuestStep::OutOfFuel
        ));
        assert!(matches!(
            run(
                b"finish(JSON.stringify({ leaked: globalThis.leaked ?? null, polluted: ({}).polluted ?? null }));",
                default_fuel,
            ),
            GuestStep::Done { output } if output == br#"{"leaked":null,"polluted":null}"#
        ));
    }

    /// All that a program is told of its run comes from the values of the act that starts it: made twice with those of
    /// one act, it reads the same clock and draws the same bytes.
    #[test]
    fn a_run_made_twice_with_one_acts_values_draws_the_same_bytes() {
        let fence = QuickJs::fence(Arc::default(), Arc::new(|_, _| None));
        let run = |unix_ms, seed| {
            let values = RunValues {
                unix_ms,
                seed: [seed; 32],
            };
            let code = b"const drawn = Array.from(oneiron.random.bytes(16)); \
                finish([Date.now(), drawn, Math.random()]);";
            let mut fuel = core_machine::CODE_GUEST_BUDGET_DEFAULT as u64;
            let started = with_run_values(values, || fence.load(code, b"", &mut fuel));
            match started.unwrap().step(None, &mut fuel) {
                GuestStep::Done { output } => String::from_utf8(output).unwrap(),
                other => panic!("{other:?}"),
            }
        };
        let first = run(1_749_124_800_123, 7);
        assert!(first.starts_with("[1749124800123,["), "{first}");
        assert_eq!(run(1_749_124_800_123, 7), first);
        assert_ne!(run(1_749_124_800_123, 8), first);
    }

    #[test]
    fn native_code_built_for_another_engine_is_refused() {
        let mut other = engine::config();
        let other = Engine::new(other.consume_fuel(false)).unwrap();
        assert!(native(&other).is_err());
    }
}
