//! One QuickJS component instance per guest, each from the memory the component
//! was built with: the interpreter booted, the SDK and the loader in place. Its
//! Wasmtime future suspends on a verb import, and now and then for a look at the
//! run's deadline; dropping it drops the suspended stack and Store together.

mod engine;
mod handles;
mod model_view;
mod recursion;

use recursion::{guard_recursion, wrap_raw_script};

pub use model_view::Project;

use crate::code_mode_help;
use crate::fenced_code::GUEST_TRAPPED;
use crate::fenced_component::{LOOK_EVERY, MEMORY, MESSAGE, OUTPUT, Port, Replay};
use crate::forms::{DOOR_FRAME, Forms};
use crate::runner::{GuestStep, InProgramFence, InProgramGuest};
use crate::ts_compile::compile_ts_to_js;
use core_base::register::Name;
use core_pack_api::ImportAnswer;
use core_pack_api::runner::{HELP, IMPORT_HELD, TrapText, run_expired, run_values};
use core_rows::time::{GuestPhase, GuestSpan, StepHandle};
use model_view::{Call, View};
use serde_json::{Value, json};
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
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
/// The most bytes of source a guest is loaded from: `typed_prepare::MAX_RUNNABLE_BYTES` of the pack `code-mode`, a
/// program of 1 MiB behind the generated bindings of its caller's verbs.
const MAX_GUEST_SOURCE_BYTES: usize = 4 << 20;
/// The same with what this fence adds: [`SDK`], [`HELPERS`] and the recursion guards.
const MAX_PREPARED_GUEST_SOURCE_BYTES: usize = 6 << 20;
/// The component heads the text of an uncaught error with a line of its own: this, then a position.
const SAID: &str = "oneiron-guest-error/1 ";

/// The one load of native code in the engine. An engine set otherwise than the build's refuses it.
fn native(engine: &Engine) -> wasmtime::Result<Component> {
    // SAFETY: these bytes are this crate's own build's, a part of the program: no input reaches them.
    unsafe { Component::deserialize(engine, NATIVE) }
}

#[derive(Clone)]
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
        let mut guest = fence.program(request, None, None);
        wasmtime::ensure!(
            matches!(guest.step(None, &mut fuel), GuestStep::Done { output } if output == b"42"),
            "QuickJS probe failed"
        );
        Ok(fence)
    }

    fn program(
        &self,
        request: Request,
        host: Option<&Projecting>,
        steps: Option<StepHandle>,
    ) -> Program {
        // Admission has no act, forms or deadline. Only a real start observes
        // the runner's replay inputs and yields for periodic deadline checks.
        let Projecting { forms, project } = host.cloned().unwrap_or_else(|| Projecting {
            forms: Arc::default(),
            project: Arc::new(|_, _| None),
        });
        let port = Port::default();
        let step = Step {
            request: Some(request.body),
            forms,
            project,
            port: port.clone(),
            limits: StoreLimitsBuilder::new()
                .memory_size(MEMORY)
                .trap_on_grow_failure(true)
                .build(),
            replay: Replay::new(host.and_then(|_| run_values())),
            output: Vec::new(),
            handles: handles::Handles::default(),
            finished: false,
            held: false,
            said: false,
            steps: steps.clone(),
            run_span: None,
        };
        let run = Self::run(self.0.clone(), step, host.map(|_| LOOK_EVERY));
        Program {
            port,
            run: Some(Box::pin(run)),
            said: None,
            syntax: request.syntax,
            steps,
        }
    }

    async fn run(pre: GuestPre<Step>, step: Step, look_every: Option<u64>) -> Ended {
        let budget = step.port.fuel();
        let steps = step.steps.clone();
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
            store.data().port.finish(fuel);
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

fn diagnostic(cause: &str) -> TrapText {
    let text = &cause[..cause.floor_char_boundary(DIAGNOSTIC_BYTES)];
    TrapText::new(&text.replace(char::is_control, " "))
}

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
    let text = if text.trim().is_empty() {
        "uncaught JavaScript exception without a message"
    } else {
        text
    };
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
// the lexical SDK resolves an omitted view before calling this loader.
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

/// `each(...)` and `skill(...)`: the text a program that names one of them gets before [`SDK`], which puts what
/// `__helpers` holds on `globalThis` and on `oneiron`. They are no `const` of the SDK: a program may say `var each`.
const HELPERS: &str = include_str!("fenced_js/helpers.js");

/// Whether `source` says a name of [`HELPERS`]. A program that says none is not made to read that text.
fn names_a_helper(source: &str) -> bool {
    source
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .any(|word| matches!(word, "each" | "skill" | "__PAGED_VERBS"))
}

// The component freezes oneiron before installing __callVerb. Keep the SDK
// lexical. Capture the caller before awaiting: a refusal is constructed in
// the loader, after the guest's stack has unwound. Never replace a Held.
const SDK: &str = r#"
const __send = globalThis.__callVerb;
const __sites = new WeakMap();
// The loader stringifies a call in one message. Send large payloads through
// store's framed imports first. Never let Uint8Array coerce a bad form value.
const __streamAt = 64 << 10;
const __uploadBytes = values => {
    if (values instanceof Uint8Array) return values;
    // Check by iteration and copy natively: one loop over the indices for both
    // burns a third more fuel, more than a step has for 1.3 million entries.
    for (const n of values) {
        if ((n & 255) !== n) {
            const i = values.findIndex(n => (n & 255) !== n);
            throw new RangeError(`bytes[${i}] must be an integer in 0..255`);
        }
    }
    const bytes = new Uint8Array(values.length);
    bytes.set(values);
    return bytes;
};
const __callVerb = async function(verb, args, view) {
    "use strict";
    const site = new Error();
    const resolvedView = view === "model" || view === "whole" ? view : __defaultView;
    try {
        const upload = verb === "artifacts.upload" || verb === "artifacts.upload_chunk";
        if (upload || verb === "artifacts.revise") {
            const bytes = args?.bytes;
            if ((bytes instanceof Uint8Array || Array.isArray(bytes)) && bytes.length >= __streamAt) {
                args = {...args, bytes: await store(__uploadBytes(bytes))};
            }
        }
        // Base64 is text in the form: a card of it (toBase64, store, chunks)
        // must expand to a string, not to an array of its bytes.
        if (upload) {
            const text = args?.bytes_b64;
            const large = typeof text === "string" && text.length >= __streamAt;
            const card = large ? await store(text) : text;
            const handle = card?.handle ?? card?.ref;
            if (typeof handle === "string" && handle.startsWith("bytes:")) {
                args = {...args, bytes_b64: {handle, utf8: true}};
            }
        }
        // Revisions carry text, not byte arrays. Keep the form's string type
        // even when a whole block would overflow a message on its own.
        if (verb === "artifacts.revise" && Array.isArray(args?.blocks)) {
            let blocks;
            for (const [i, block] of args.blocks.entries()) {
                const text = block?.text;
                const large = typeof text === "string" && text.length >= __streamAt;
                const card = typeof text?.handle === "string" && text.handle.startsWith("bytes:");
                if (!large && !card) continue;
                blocks ??= args.blocks.slice();
                const {handle} = large ? await store(text) : text;
                blocks[i] = {...block, text: {handle, utf8: true}};
            }
            if (blocks) args = {...args, blocks};
        }
        return await __send(verb, args, resolvedView);
    } catch (e) {
        if (e instanceof Denied) {
            e.verb = verb;
            __sites.set(e, {stack: site.stack, global: this === globalThis});
        }
        throw e;
    }
};
globalThis.__callVerb = __callVerb;
// Under this symbol, which no listing of a path shows, a path tells its dotted name.
const __verbSym = Symbol.for("oneiron.verb");
const __probes = new Set(["then", "toJSON", "toString", "valueOf", "constructor", "prototype"]);
const __path = (path, target = (args, view) => __callVerb(path, args, view)) => new Proxy(target, {
    get(obj, key) {
        if (key === __verbSym) return path || undefined;
        if (typeof key !== "string" || __probes.has(key)) return undefined;
        if (!path && Object.hasOwn(obj, key)) return obj[key];
        return __path(path ? `${path}.${key}` : key);
    }
});
const oneiron = __path("", Object.freeze({
    clock: globalThis.oneiron.clock, random: globalThis.oneiron.random, call: __callVerb,
    ...__helpers
}));
const __page = verb => (args, view) => __callVerb(`artifacts.${verb}`, args, view);
const pages = Object.freeze({
    create: __page("upload"),
    revise: __page("revise"),
    preview: __page("page.read"),
    publish: __page("publish"),
    comments: __page("threads"),
    data: Object.freeze({
        set: __page("data.set"),
        get: __page("data.get"),
        list: __page("data.list")
    }),
    broadcast: __page("broadcast"),
    presence: __page("presence")
});
// The component's bridge is asynchronous. Stream inputs with store instead
// of stringifying typed arrays. Large results stay cards for the next call.
const __codec = async (codec, value) => {
    if (Array.isArray(value)) value = new Uint8Array(value);
    const card = value?.handle || value?.ref ? value : await store(value);
    const result = await runnerCall({codec, ref: card.ref ?? card.handle});
    return Array.isArray(result) ? new Uint8Array(result) : result;
};
Object.assign(globalThis, {
    ...__helpers,
    fromBase64: text => __codec("fromBase64", text),
    toBase64: bytes => __codec("toBase64", bytes),
    TextEncoder: class TextEncoder {
        encode(text = "") { return __codec("encode", text); }
    },
    TextDecoder: class TextDecoder {
        decode(bytes = new Uint8Array()) { return __codec("decode", bytes); }
    }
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

fn sdk(source: &str) -> String {
    // The fixed loader only transmits "model". Resolve omissions before it
    // drops an explicit "whole" override, not in the host's reply path.
    let view = if model_view::model_ids(source) {
        "model"
    } else {
        "whole"
    };
    let helpers = if names_a_helper(source) {
        HELPERS
    } else {
        "const __helpers = {};"
    };
    format!("const __defaultView = \"{view}\";{helpers}{SDK}")
}

fn check_size(part: &str, size: usize, limit: usize) -> anyhow::Result<()> {
    anyhow::ensure!(
        size <= limit,
        "oversize {part} ({size} bytes, {} MiB limit); fetch large data at run time and pass a store() or fromBase64() handle",
        limit >> 20
    );
    Ok(())
}

fn request(code: &[u8], input: &[u8]) -> anyhow::Result<Request> {
    check_size("guest source", code.len(), MAX_GUEST_SOURCE_BYTES)?;
    let source = std::str::from_utf8(code)?;
    let mut syntax = None;
    let handler = core_gate::call::sandboxed_input(input)
        .map(|(name, args)| ("verb", name, args, ""))
        .or_else(|| {
            core_gate::call::sandboxed_hook_input(input)
                .map(|(name, args)| ("hook", name, args, " const event = JSON.parse(input);"))
        });
    let (code, args) = if let Some((kind, name, args, event)) = handler {
        let guarded = guard_recursion(compile_ts_to_js(source, &format!("{kind}.ts"))?);
        let name = serde_json::to_string(name.as_str())?;
        let sdk = sdk(source);
        // Keep handler bindings out of SDK scope and its first source line at 1.
        let code = format!(
            "{sdk}const {kind} = {name};{event}\n\
             {}{BEGIN} return await (async () => {{\n{}\n}})();{CATCH}",
            guarded.depth, guarded.code
        );
        (code, args)
    } else {
        // A host proving the raw component has no act. Skip the SDK
        // unless requested; every Gate start has run values.
        let act = run_values().is_some();
        let js = compile_ts_to_js(source, "guest.js").unwrap_or_else(|e| {
            if act {
                syntax = Some((e.line, e.column));
            }
            source.to_owned()
        });
        let guarded = guard_recursion(js);
        let js = if act
            || guarded.code.contains("pages")
            || guarded.code.contains("oneiron.")
            || guarded.code.contains("artifacts.")
            || names_a_helper(&guarded.code)
        {
            format!(
                "{}{}{BEGIN}\n{}{CATCH}",
                sdk(source),
                guarded.depth,
                guarded.code
            )
        } else {
            wrap_raw_script(guarded)
        };
        (js, input)
    };
    check_size(
        "prepared guest source",
        code.len(),
        MAX_PREPARED_GUEST_SOURCE_BYTES,
    )?;
    check_size("guest input", args.len(), MESSAGE)?;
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
        let request = match request(code, input) {
            Ok(request) => request,
            Err(e) => {
                // Only a guest can return a diagnostic alongside the trap word.
                return Ok(Box::new(Program {
                    port: Port::default(),
                    run: None,
                    said: Some(diagnostic(&format!("cannot load JavaScript: {e}"))),
                    syntax: None,
                    steps,
                }));
            }
        };
        // Only a JS start loads and proves it, never a Python step or host startup.
        static READY: OnceLock<Option<QuickJs>> = OnceLock::new();
        let fence = READY
            .get_or_init(|| QuickJs::admitted().ok())
            .as_ref()
            .ok_or(crate::child::FENCE_NOT_PROVED)?;
        Ok(Box::new(fence.program(request, Some(self), steps)))
    }
}

struct Program {
    port: Port,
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
        self.port.resume(*fuel, answer);
        let Some(run) = self.run.as_mut() else {
            self.said
                .get_or_insert_with(|| TrapText::new("JavaScript guest already ended"));
            return GuestStep::Trapped {
                word: GUEST_TRAPPED,
            };
        };
        // A program that waits on its import goes on with the caller's resume alone. One suspended for a look
        // goes on at once, or, its run's time over, never: the runner drops it.
        let result = loop {
            let polled = run.as_mut().poll(&mut Context::from_waker(Waker::noop()));
            if polled.is_ready() || self.port.waiting() || run_expired() {
                break polled;
            }
        };
        if result.is_ready() || !self.port.waiting() {
            self.run = None;
        }
        let event = self.port.take(fuel);
        let trapped = GuestStep::Trapped {
            word: GUEST_TRAPPED,
        };
        match result {
            Poll::Ready(Ok(Ok(output))) => GuestStep::Done { output },
            // Ended on the hold the host gave it (runnerHeld), else on its own error.
            Poll::Ready(Ok(Err(said))) => event.unwrap_or_else(|| {
                self.said = Some(uncaught(&said, self.syntax));
                trapped
            }),
            Poll::Ready(Err(e))
                if e.downcast_ref::<wasmtime::Trap>() == Some(&wasmtime::Trap::OutOfFuel) =>
            {
                GuestStep::OutOfFuel
            }
            Poll::Ready(Err(e)) => {
                self.said = Some(diagnostic(&format!(
                    "JavaScript runtime: {}",
                    e.root_cause()
                )));
                trapped
            }
            Poll::Pending => event.unwrap_or_else(|| {
                self.said = Some(TrapText::new("JavaScript run deadline expired"));
                trapped
            }),
        }
    }

    fn trap_text(&mut self) -> Option<TrapText> {
        self.said.take()
    }
}

fn arguments(step: &Step, call: &str) -> Result<(Name, Vec<u8>, View), String> {
    let Call(name, input, view) = serde_json::from_str(call).map_err(|_| DOOR_FRAME.to_owned())?;
    let verb = Name::parse(&name).map_err(|_| DOOR_FRAME.to_owned())?;
    let forms = &step.forms;
    let expanded;
    let text = match step.handles.argument(input.get())? {
        None => input.get(),
        Some(value) if forms.rpc_binding(&verb).is_some() => {
            // The form's Value entry point avoids a second trip through JSON
            // for a potentially multi-MiB array. Keep all form checks.
            let args = forms
                .rpc_request_bytes(&verb, value)
                .unwrap()
                .map_err(|not| not.to_string())?;
            return Ok((verb, args, view));
        }
        Some(value) => {
            expanded = value.to_string();
            &expanded
        }
    };
    let args = match forms.args(&verb, text, None) {
        Some(result) => result.map_err(|not| not.to_string())?,
        None => match text {
            "null" => Vec::new(),
            text if text.starts_with('"') => serde_json::from_str::<String>(text)
                .map_err(|_| DOOR_FRAME.to_owned())?
                .into_bytes(),
            text => text.as_bytes().to_vec(),
        },
    };
    Ok((verb, args, view))
}

fn answer_value(
    step: &mut Step,
    verb: &Name,
    view: View,
    output: Vec<u8>,
) -> Result<Value, String> {
    let typed = match view {
        View::Model => (step.project)(verb, &output),
        View::Whole => step.forms.output(verb, &output),
    };
    let mut value = match typed {
        // A form declared as raw bytes is displayed by Forms as hex.
        Some(Value::String(hex))
            if output.len() > handles::INLINE
                && hex.len() == 2 * output.len()
                && hex == core_base::hex::encode(&output) =>
        {
            return step.handles.save(output);
        }
        Some(value) => value,
        None => match serde_json::from_slice(&output) {
            Ok(value) => value,
            Err(_) if output.len() > handles::INLINE => return step.handles.save(output),
            Err(_) => Value::String(String::from_utf8_lossy(&output).into_owned()),
        },
    };
    step.handles.shorten(&mut value)?;
    Ok(value)
}

fn reply(step: &mut Step, verb: &Name, view: View, answer: ImportAnswer) -> String {
    match answer {
        ImportAnswer::Answered { output } => match answer_value(step, verb, view, output) {
            Ok(value) => json!([null, value]).to_string(),
            Err(why) => json!([DOOR_FRAME, why]).to_string(),
        },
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
    // Loader calls are tuples; a local codec request is an object and
    // never suspends the program or reaches the Gate as a verb.
    if name != "runnerCall" || input.starts_with('{') {
        return Ok((store.data_mut().verb_call(name, input),));
    }
    let (verb, args, view) = match arguments(store.data(), &input) {
        Ok(call) => call,
        Err(message) => return Ok((Ok(json!([DOOR_FRAME, message]).to_string()),)),
    };
    store.data_mut().run_span = None;
    let answer = store
        .data()
        .port
        .clone()
        .call(&mut store, verb.clone(), args)
        .await?;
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
    port: Port,
    limits: StoreLimits,
    replay: Replay,
    output: Vec<u8>,
    handles: handles::Handles,
    finished: bool,
    /// The host has handed this guest a hold: only then may it end on one.
    held: bool,
    /// The output is what the program's uncaught error said, should the guest end on one.
    said: bool,
    steps: Option<StepHandle>,
    run_span: Option<GuestSpan>,
}

fn denied<T>() -> Result<T, String> {
    Err("denied".into())
}

impl GuestImports for Step {
    fn clock_now_unix_ms(&mut self) -> u64 {
        self.replay.now_ms
    }

    fn random_bytes(&mut self, length: u32) -> Result<Vec<u8>, String> {
        if length as usize > MESSAGE {
            return denied();
        }
        Ok(self.replay.bytes(length))
    }

    fn output_text(&mut self, target: String, start: bool, frame: String) -> Result<u64, String> {
        let bytes = frame.len() as u64;
        match target.as_str() {
            "store" => return self.handles.frame(start, frame.as_bytes()),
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

    fn store_bytes(&mut self, start: bool, bytes: Vec<u8>) -> Result<u64, String> {
        self.handles.frame(start, &bytes)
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

    fn verb_call(&mut self, name: String, input: String) -> Result<String, String> {
        match name.as_str() {
            "store" | "slice" | "chunks" | "search" | "runnerCall" => {
                self.handles.call(&name, &input)
            }
            "runnerStart" => self.request.take().ok_or_else(|| "denied".into()),
            // The Held thrown for a hold escaped the program. A guest the host
            // gave no hold cannot end on one: it traps as any guest error does.
            "runnerHeld" if self.held => {
                self.port.held();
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
    use core_pack_api::runner::{RunValues, with_run_values};

    const BUDGET: u64 = core_machine::CODE_GUEST_BUDGET_DEFAULT as u64;

    /// The bindings of `count` verbs, as `caller_surface` of the pack `code-mode` writes them.
    fn caller_surface(count: usize) -> String {
        let mut js = String::new();
        for n in 0..count {
            let mut path = format!("verb{n:04}");
            js.push_str(&format!("const {path} = "));
            let inner = [
                "history",
                "attachments",
                "by_reader",
                "in_place",
                "with_their_notes",
                "read_page",
            ];
            for (depth, name) in inner.iter().enumerate() {
                let indent = "  ".repeat(depth + 1);
                js.push_str(&format!(
                    "Object.freeze({{ __proto__: null,\n{indent}[\"{name}\"]: "
                ));
                path = format!("{path}.{name}");
            }
            js.push_str(&format!(
                "async (input) => globalThis.__callVerb(\"{path}\", input)"
            ));
            for depth in (0..inner.len()).rev() {
                js.push_str(&format!(",\n{}}})", "  ".repeat(depth)));
            }
            js.push_str(";\n");
        }
        js
    }

    /// A program of `len` bytes or some more, each row of it `row`, that sums its rows and calls one verb.
    fn long_program(len: usize, row: &str) -> (String, usize) {
        let mut code = String::from("let total = 0;\n");
        let mut rows = 0;
        while code.len() < len {
            code.push_str(&format!("total += \"{row}\".length;\n"));
            rows += 1;
        }
        code.push_str(
            "finish([total, await verb0879.history.attachments.by_reader.in_place\
             .with_their_notes.read_page({total})]);",
        );
        (code, rows * row.encode_utf16().count())
    }

    /// The program as the pack `code-mode` hands it over, behind the bindings of 880 verbs, run as an act runs it.
    fn runs_behind_a_large_surface(program: &str, total: usize) {
        let surface = caller_surface(880);
        let code = format!(
            "{surface}\nvar __codeModePreamble = {}; await (async () => {{\n{program}\n}})();\n",
            surface.lines().count() + 2
        );
        assert!(
            (450 << 10..600 << 10).contains(&surface.len()),
            "{}",
            surface.len()
        );
        assert!(code.len() > MESSAGE && code.len() <= MAX_GUEST_SOURCE_BYTES);
        let fence = QuickJs::fence(Arc::default(), Arc::new(|_, _| None));
        let mut fuel = core_machine::CODE_GUEST_BUDGET_DEFAULT as u64;
        let values = RunValues {
            unix_ms: 1_700_000_000_000,
            seed: [1; 32],
        };
        let mut guest =
            with_run_values(values, || fence.load(code.as_bytes(), b"", &mut fuel)).unwrap();
        let asked = guest.step(None, &mut fuel);
        let GuestStep::Import { import, args } = asked else {
            panic!("{asked:?}: {:?}", guest.trap_text());
        };
        assert_eq!(
            import.as_str(),
            "verb0879.history.attachments.by_reader.in_place.with_their_notes.read_page"
        );
        assert_eq!(args, format!(r#"{{"total":{total}}}"#).into_bytes());
        let output = b"\"kept\"".to_vec();
        let ended = guest.step(Some(ImportAnswer::Answered { output }), &mut fuel);
        assert!(
            matches!(&ended, GuestStep::Done { output } if *output == format!(r#"[{total},"kept"]"#).into_bytes()),
            "{ended:?}: {:?}",
            guest.trap_text()
        );
    }

    #[test]
    fn a_guest_source_past_one_message_runs_to_its_end() {
        for len in [600 << 10, MESSAGE - 1024] {
            let (program, total) = long_program(len, &"text ".repeat(20));
            runs_behind_a_large_surface(&program, total);
        }
        // One character outside Latin-1 makes the whole source two bytes a character in the guest.
        let (program, total) = long_program(600 << 10, &"heron \u{96ea}".repeat(12));
        runs_behind_a_large_surface(&program, total);
    }

    #[test]
    fn each_part_of_a_request_has_its_own_limit() {
        let said = |code: &str, input: &[u8]| match request(code.as_bytes(), input) {
            Ok(_) => String::new(),
            Err(e) => e.to_string(),
        };
        let spaces = |len| " ".repeat(len);
        assert_eq!(said(&spaces(MAX_GUEST_SOURCE_BYTES), b""), "");
        let why = said(&spaces(MAX_GUEST_SOURCE_BYTES + 1), b"");
        assert!(
            why.starts_with("oversize guest source (4194305 bytes, 4 MiB limit)"),
            "{why}"
        );
        // The recursion guards make this one many times longer.
        let why = said(&"(() => f());\n".repeat(60_000), b"");
        assert!(why.starts_with("oversize prepared guest source ("), "{why}");
        assert!(why.contains("6 MiB limit"), "{why}");
        assert_eq!(said("", &vec![b'x'; MESSAGE]), "");
        let why = said("", &vec![b'x'; MESSAGE + 1]);
        assert!(
            why.starts_with("oversize guest input (1048577 bytes, 1 MiB limit)"),
            "{why}"
        );
    }

    fn run(source: &str, input: &str, limit: u64) -> (GuestStep, Option<String>, u64) {
        let fence = QuickJs::fence(Arc::default(), Arc::new(|_, _| None));
        let mut fuel = limit;
        let mut guest = fence
            .load(source.as_bytes(), input.as_bytes(), &mut fuel)
            .unwrap();
        let step = guest.step(None, &mut fuel);
        let trap = guest
            .trap_text()
            .map(|t| String::from_utf8(t.into_bytes()).unwrap());
        (step, trap, limit - fuel)
    }

    #[track_caller]
    fn completed(source: &str, input: &str) -> (String, u64) {
        match run(source, input, BUDGET) {
            (GuestStep::Done { output }, None, used) => (String::from_utf8(output).unwrap(), used),
            other => panic!("{source}: {other:?}"),
        }
    }

    fn output(source: &str) -> String {
        completed(source, "").0
    }

    fn trapped(source: &str, expected: &str) {
        let (step, text, _) = run(source, "", BUDGET);
        assert_eq!(
            step,
            GuestStep::Trapped {
                word: GUEST_TRAPPED
            },
            "{source}: {text:?}"
        );
        let text = text.unwrap();
        assert!(text.contains(expected), "{source}: {text}");
    }

    #[test]
    fn booted_guests_spend_the_same_fuel_each_run() {
        let fresh = "globalThis.kept = (globalThis.kept ?? 0) + 1; finish(String(kept))";
        let fixed = r#"
            const { items, scale } = JSON.parse(input);
            let total = 0;
            for (let i = 0; i < items.length; i++) {
                const s = items[i];
                for (let j = 0; j < s.length; j++) {
                    total = (total * 31 + s.charCodeAt(j) * scale) % 1000003;
                }
            }
            finish(JSON.stringify({ total, count: items.length }));
        "#;
        let input = r#"{"items":["heron","lantern","bridge","weir","mill"],"scale":7}"#;
        let expected = r#"{"total":421054,"count":5}"#;
        // Rebooting the interpreter instead of using its snapshot costs 58 million.
        let (first_fresh_out, first_fresh_fuel) = completed(fresh, "");
        let (first_fixed_out, first_fixed_fuel) = completed(fixed, input);
        assert_eq!(first_fresh_out, "1");
        assert_eq!(first_fixed_out, expected);
        assert!(
            first_fresh_fuel > 0 && first_fresh_fuel < 5_000_000,
            "fresh run spent {first_fresh_fuel} fuel"
        );
        assert!(
            first_fixed_fuel > first_fresh_fuel && first_fixed_fuel < 5_000_000,
            "fixed run spent {first_fixed_fuel} fuel (fresh {first_fresh_fuel})"
        );
        assert_eq!(completed(fresh, ""), ("1".to_owned(), first_fresh_fuel));
        assert_eq!(
            completed(fixed, input),
            (expected.to_owned(), first_fixed_fuel)
        );
    }

    #[test]
    fn globals_do_not_survive_completion_traps_or_fuel_exhaustion() {
        let fresh = || {
            assert_eq!(
                output("finish(JSON.stringify([globalThis.leaked??null, ({}).polluted??null]));"),
                "[null,null]"
            )
        };
        assert_eq!(
            output("globalThis.leaked = 1; Object.prototype.polluted = 1; finish('ok');"),
            "ok"
        );
        fresh();
        trapped(
            "globalThis.leaked = 'trapped'; throw new Error('boom');",
            "boom",
        );
        fresh();
        let spin = "globalThis.leaked = 'spinning'; for (;;) {}";
        assert_eq!(run(spin, "", 5_000_000).0, GuestStep::OutOfFuel);
        fresh();
    }

    proptest::proptest! {
        #[test]
        fn replay_uses_the_acts_time_and_seed(unix_ms in 1u64..2_000_000_000_000, seed in 1u8..255) {
            let fence = QuickJs::fence(Arc::default(), Arc::new(|_, _| None));
            let draw = |byte| {
                let values = RunValues { unix_ms, seed: [byte; 32] };
                let code = b"finish([Date.now(), Array.from(oneiron.random.bytes(16)), Math.random()]);";
                let mut fuel = BUDGET;
                let mut guest = with_run_values(values, || fence.load(code, b"", &mut fuel)).unwrap();
                match guest.step(None, &mut fuel) {
                    GuestStep::Done { output } => serde_json::from_slice::<Value>(&output).unwrap(),
                    step => panic!("{step:?}"),
                }
            };
            let first = draw(seed);
            proptest::prop_assert_eq!(first[0].as_u64(), Some(unix_ms));
            proptest::prop_assert_eq!(first[1].as_array().unwrap().len(), 16);
            proptest::prop_assert_eq!(&first, &draw(seed));
            proptest::prop_assert_ne!(first, draw(seed + 1));
        }
    }

    #[test]
    fn the_sdk_includes_paging_helpers_only_for_their_names() {
        for (source, expected) in [
            ("for await (const n of each(notes.list)) finish(n);", "true"),
            ("finish(await oneiron.skill('count-notes'));", "true"),
            ("['reach'].forEach(finish); skills.list({});", "false"),
        ] {
            let code = format!(
                r#"
                if (false) {{ {source} }}
                void oneiron.clock;
                finish(String(Object.hasOwn(oneiron, ['ea','ch'].join(''))));
            "#
            );
            assert_eq!(output(&code), expected, "{source}");
        }
        let rows: Value = serde_json::from_str(&output("finish(__PAGED_VERBS);")).unwrap();
        for bare in ["memory.search", "notes.find", "notes.list", "skills.list"] {
            assert_eq!(rows[bare]["kind"], "once", "{bare}");
        }
    }

    #[test]
    fn native_code_built_for_another_engine_is_refused() {
        let mut other = engine::config();
        let other = Engine::new(other.consume_fuel(false)).unwrap();
        assert!(native(&other).is_err());
    }

    #[test]
    fn suspended_frames_release_depth_even_when_the_losing_promise_never_settles() {
        let result = output(
            r#"
            function sum(n) { return n ? n + sum(n-1) : 0; }
            async function fan(fn) {
                const all = await Promise.all(Array.from({length:300}, fn));
                return all.reduce((a,b) => a+b, 0);
            }
            async function race(fn) {
                let wins = 0;
                for (let i=0; i<300; i++) wins += await Promise.race([fn(), Promise.resolve(1)]);
                return [wins, sum(200)];
            }
            async function never() { await new Promise(() => {}); }
            const iterable = {
                [Symbol.asyncIterator]() { return {next() {return new Promise(() => {});}}; }
            };
            async function stuck() { for await (const x of iterable) {} }
            async function shadow(x) { var x; await Promise.resolve(); return x; }
            async function mapped(x) { x=99; await Promise.resolve(); return arguments[0]; }
            finish(JSON.stringify({
                block: await fan(async (_,i) => { await Promise.resolve(); return i; }),
                arrow: await fan(async (_,i) => await Promise.resolve(i)),
                races: [await race(never), await race(stuck)],
                arguments: [await shadow(42), await mapped(1)]
            }));
        "#,
        );
        assert_eq!(
            serde_json::from_str::<Value>(&result).unwrap(),
            json!({
                "block":44850,"arrow":44850,"races":[[300,20100],[300,20100]],"arguments":[42,99]
            })
        );
    }

    #[test]
    fn depth_checks_preserve_function_scope_defaults_and_class_initialization() {
        let source = r#"
            function helper() { return 2; }
            function sloppy() { function h(){return 1;} var h=helper(); return h; }
            function strict() { "use strict"; function h(){return 1;} var h=helper(); return h; }
            function hoist() { return h(); function h(){return 7;} var h=9; }
            class Dup { run() { function h(){return 1;} function h(){return 2;} return h(); } }
            function shadow(x) { var x; function h(){return 1;} var h=2; return x+h; }
            function label() { lbl: function h(){return 3;} return h(); }
            const arrow=x=>{var x; function h(){return 3;} var h=5; return x+h;};
            function defaults(a=1,b=a+1){return [a,b];}
            class Base { constructor(v){this.base=v;} m(){return 10;} }
            class Sub extends Base {
                field = 10;
                #a = 1;
                #b = this.#a + 1;
                c = super.m() + this.#b;
                constructor(v) {
                    function h(){return 1;}
                    var h=2;
                    super(v+h);
                }
                get summary() { return [this.#a,this.#b,this.c]; }
            }
            const sub = new Sub(30);
            finish(JSON.stringify({
                declarations: [sloppy(),strict(),hoist(),new Dup().run(),shadow(40),label(),arrow(10)],
                defaults: [defaults(),defaults(10),defaults(10,5)],
                subclass: [sub.base,sub.field,sub.summary]
            }));
        "#;
        assert_eq!(
            serde_json::from_str::<Value>(&output(source)).unwrap(),
            json!({
                "declarations":[2,2,7,2,42,3,15],
                "defaults":[[1,2],[10,11],[10,5]],
                "subclass":[32,10,[1,2,12]]
            })
        );
    }

    #[test]
    fn strict_scripts_keep_their_directive_and_traps_keep_the_original_position() {
        trapped(
            "class C { x = new C; } new C;",
            "InternalError: stack overflow",
        );
        for directive in ["\"use strict\";", "/* comment */\n\"use strict\"\n"] {
            let head = format!("{directive}function f(x) {{ return x+1; }}");
            let caught =
                format!("{head} try {{ undeclared=f(1); }} catch(e) {{ finish(e.name); }}");
            assert_eq!(output(&caught), "ReferenceError");
            trapped(&format!("{head} undeclared=f(1);"), "ReferenceError");
        }
        let overflow = r#""use strict"; function r(n) { return r(n + 1); }
            try { r(0); } catch (e) { finish(String(e)); }"#;
        assert_eq!(output(overflow), "InternalError: stack overflow");
        let source = r#"function a() {
            function h() { return 1; }
            var h = 2;
            return h;
        }
        async function b() {
            await Promise.resolve();
            return a();
        }
        class C {
            x = a() + 1;
            boom() {
                throw new RangeError("exact-line");
            }
        }
        await b();
        new C().boom();
        "#;
        let act = RunValues {
            unix_ms: 1_749_124_800_123,
            seed: [1; 32],
        };
        with_run_values(act, || {
            trapped(source, "RangeError: exact-line (at line 13:");
        });
    }
}
