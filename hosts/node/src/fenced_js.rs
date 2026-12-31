//! One QuickJS component instance per guest, each from the memory the component
//! was built with: the interpreter booted, the SDK and the loader in place. Its
//! Wasmtime future suspends on a verb import, and now and then for a look at the
//! run's deadline; dropping it drops the suspended stack and Store together.

mod engine;
mod handles;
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
    const size = values.length;
    const bytes = new Uint8Array(size);
    let i = 0;
    while (i < size) {
        const n = values[i];
        if ((n & 255) !== n) throw new RangeError(`bytes[${i}] must be an integer in 0..255`);
        bytes[i++] = n;
    }
    return bytes;
};
const __callVerb = async function(verb, args, view) {
    "use strict";
    const site = new Error();
    const resolvedView = view === "model" || view === "whole" ? view : __defaultView;
    try {
        if (verb === "artifacts.upload" || verb === "artifacts.revise") {
            const bytes = args?.bytes;
            if ((bytes instanceof Uint8Array || Array.isArray(bytes)) && bytes.length >= __streamAt) {
                args = {...args, bytes: await store(__uploadBytes(bytes))};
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

// This component was built with -DEMSCRIPTEN (build.py). Raising the Wasm
// stack alone lets recursive JS exhaust the component's linear C stack:
// Wasmtime then reports an out-of-bounds access, outside any JS catch. Bound
// all JS/TS function, method, arrow, default-parameter and class-field
// recursion in the guest via a shared depth counter instead, keeping line
// numbers unchanged (zero added newlines).
const STACK_DEPTH_DECL: &str = concat!(
    "let __stackDepth=0;const __MAX_STACK_DEPTH=256;",
    "const __sdCall=f=>{if(__stackDepth>=__MAX_STACK_DEPTH)",
    "throw new InternalError(\"stack overflow\");",
    "__stackDepth++;try{return f();}finally{__stackDepth--;}};",
);
const STACK_CHECK_ENTER: &str = concat!(
    "if(__stackDepth>=__MAX_STACK_DEPTH)",
    "throw new InternalError(\"stack overflow\");",
    "__stackDepth++;try{",
);
const STACK_CHECK_ENTER_SEMI: &str = concat!(
    ";if(__stackDepth>=__MAX_STACK_DEPTH)",
    "throw new InternalError(\"stack overflow\");",
    "__stackDepth++;try{",
);
const STACK_CHECK_EXIT: &str = "}finally{__stackDepth--;}";
const STACK_CHECK_SYNC_IIFE_ENTER: &str = concat!(
    "if(__stackDepth>=__MAX_STACK_DEPTH)",
    "throw new InternalError(\"stack overflow\");",
    "__stackDepth++;try{return (()=>{",
);
const STACK_CHECK_SYNC_IIFE_ENTER_SEMI: &str = concat!(
    ";if(__stackDepth>=__MAX_STACK_DEPTH)",
    "throw new InternalError(\"stack overflow\");",
    "__stackDepth++;try{return (()=>{",
);
const STACK_CHECK_ASYNC_IIFE_ENTER: &str = concat!(
    "if(__stackDepth>=__MAX_STACK_DEPTH)",
    "throw new InternalError(\"stack overflow\");",
    "__stackDepth++;try{return (async ()=>{",
);
const STACK_CHECK_ASYNC_IIFE_ENTER_SEMI: &str = concat!(
    ";if(__stackDepth>=__MAX_STACK_DEPTH)",
    "throw new InternalError(\"stack overflow\");",
    "__stackDepth++;try{return (async ()=>{",
);
const STACK_CHECK_IIFE_EXIT: &str = "})();}finally{__stackDepth--;}";
const STACK_CHECK_EXPR_ENTER: &str = concat!(
    "{if(__stackDepth>=__MAX_STACK_DEPTH)",
    "throw new InternalError(\"stack overflow\");",
    "__stackDepth++;try{return (",
);
const STACK_CHECK_EXPR_EXIT: &str = ");}finally{__stackDepth--;}}";
const STACK_CHECK_ASYNC_EXPR_ENTER: &str = concat!(
    "{if(__stackDepth>=__MAX_STACK_DEPTH)",
    "throw new InternalError(\"stack overflow\");",
    "__stackDepth++;try{return (async ()=>(",
);
const STACK_CHECK_ASYNC_EXPR_EXIT: &str = "))();}finally{__stackDepth--;}}";
const SD_CALL_ENTER: &str = "__sdCall(()=>(";
const SD_CALL_EXIT: &str = "))";

struct GuardInsert {
    offset: usize,
    is_close: bool,
    partner: usize,
    seq: usize,
    text: std::borrow::Cow<'static, str>,
}

fn push_guard_pair(
    inserts: &mut Vec<GuardInsert>,
    open_offset: usize,
    close_offset: usize,
    open_text: impl Into<std::borrow::Cow<'static, str>>,
    close_text: impl Into<std::borrow::Cow<'static, str>>,
) {
    if open_offset >= close_offset {
        return;
    }
    let seq = inserts.len();
    inserts.push(GuardInsert {
        offset: open_offset,
        is_close: false,
        partner: close_offset,
        seq,
        text: open_text.into(),
    });
    inserts.push(GuardInsert {
        offset: close_offset,
        is_close: true,
        partner: open_offset,
        seq,
        text: close_text.into(),
    });
}

enum BlockGuardMode<'a> {
    Direct,
    SyncIife(&'a [&'a str]),
    AsyncIife(&'a [&'a str]),
}

struct BlockBodySpan {
    start: usize,
    end: usize,
    after_directives: Option<usize>,
}

struct FuncGuardCtx {
    node_id: oxc_semantic::NodeId,
    is_async: bool,
    has_own_arguments: bool,
}

fn block_guard_texts(
    need_semi: bool,
    mode: BlockGuardMode<'_>,
) -> (
    std::borrow::Cow<'static, str>,
    std::borrow::Cow<'static, str>,
) {
    let pick = |plain: &'static str, semi: &'static str| if need_semi { semi } else { plain };
    let semi = if need_semi { ";" } else { "" };
    match mode {
        BlockGuardMode::Direct => (
            pick(STACK_CHECK_ENTER, STACK_CHECK_ENTER_SEMI).into(),
            STACK_CHECK_EXIT.into(),
        ),
        BlockGuardMode::SyncIife([]) => (
            pick(
                STACK_CHECK_SYNC_IIFE_ENTER,
                STACK_CHECK_SYNC_IIFE_ENTER_SEMI,
            )
            .into(),
            STACK_CHECK_IIFE_EXIT.into(),
        ),
        BlockGuardMode::AsyncIife([]) => (
            pick(
                STACK_CHECK_ASYNC_IIFE_ENTER,
                STACK_CHECK_ASYNC_IIFE_ENTER_SEMI,
            )
            .into(),
            STACK_CHECK_IIFE_EXIT.into(),
        ),
        BlockGuardMode::SyncIife(shadowed) => {
            let names = shadowed.join(",");
            (
                format!("{semi}{STACK_CHECK_ENTER}return (({names})=>{{").into(),
                format!("}})({names});}}finally{{__stackDepth--;}}").into(),
            )
        }
        BlockGuardMode::AsyncIife(shadowed) => {
            let names = shadowed.join(",");
            (
                format!("{semi}{STACK_CHECK_ENTER}return (async ({names})=>{{").into(),
                format!("}})({names});}}finally{{__stackDepth--;}}").into(),
            )
        }
    }
}

fn push_block_guard(
    inserts: &mut Vec<GuardInsert>,
    bytes: &[u8],
    body: BlockBodySpan,
    mode: BlockGuardMode<'_>,
) {
    if body.end < body.start + 2
        || bytes.get(body.start) != Some(&b'{')
        || bytes.get(body.end - 1) != Some(&b'}')
    {
        return;
    }
    let close_offset = body.end - 1;
    let (open_offset, need_semi) = match body.after_directives {
        Some(after) if after < close_offset => (
            after,
            !(after > body.start && bytes.get(after - 1) == Some(&b';')),
        ),
        Some(_) => return,
        None => (body.start + 1, false),
    };
    let (open_text, close_text) = block_guard_texts(need_semi, mode);
    push_guard_pair(inserts, open_offset, close_offset, open_text, close_text);
}

fn enclosing_function_scope(
    nodes: &oxc_semantic::AstNodes<'_>,
    node_id: oxc_semantic::NodeId,
) -> Option<oxc_semantic::NodeId> {
    for anc_id in nodes.ancestor_ids(node_id) {
        let kind = nodes.kind(anc_id);
        if kind.as_function().is_some() || kind.as_arrow_function_expression().is_some() {
            return Some(anc_id);
        }
        if kind.as_static_block().is_some() || kind.as_program().is_some() {
            return None;
        }
    }
    None
}

fn top_level_fn_owner(
    nodes: &oxc_semantic::AstNodes<'_>,
    node_id: oxc_semantic::NodeId,
) -> Option<oxc_semantic::NodeId> {
    for anc_id in nodes.ancestor_ids(node_id) {
        let anc = nodes.kind(anc_id);
        if anc.as_labeled_statement().is_some() {
            continue;
        }
        if anc.as_function_body().is_some() {
            let owner_id = nodes.parent_id(anc_id);
            let owner = nodes.kind(owner_id);
            if owner.as_function().is_some() || owner.as_arrow_function_expression().is_some() {
                return Some(owner_id);
            }
        }
        return None;
    }
    None
}

fn is_param_assignment_pattern(
    nodes: &oxc_semantic::AstNodes<'_>,
    node_id: oxc_semantic::NodeId,
) -> bool {
    for anc_id in nodes.ancestor_ids(node_id) {
        let kind = nodes.kind(anc_id);
        if kind.as_formal_parameter().is_some() || kind.as_formal_parameter_rest().is_some() {
            return true;
        }
        if kind.as_variable_declarator().is_some()
            || kind.as_catch_parameter().is_some()
            || kind.as_function().is_some()
            || kind.as_arrow_function_expression().is_some()
            || kind.as_function_body().is_some()
            || kind.as_program().is_some()
        {
            return false;
        }
    }
    false
}

struct BodyAnalysis<'a> {
    top_level_fn_decls: std::collections::HashSet<oxc_semantic::NodeId>,
    body_vars: std::collections::HashMap<oxc_semantic::NodeId, std::collections::HashSet<&'a str>>,
}

fn analyze_function_bodies<'a>(nodes: &oxc_semantic::AstNodes<'a>) -> BodyAnalysis<'a> {
    let mut top_level_fn_decls = std::collections::HashSet::new();
    let mut body_vars: std::collections::HashMap<
        oxc_semantic::NodeId,
        std::collections::HashSet<&'a str>,
    > = std::collections::HashMap::new();

    for node in nodes.iter() {
        let kind = node.kind();
        if let Some(decl) = kind.as_variable_declaration()
            && decl.kind.is_var()
            && let Some(owner_id) = enclosing_function_scope(nodes, node.id())
        {
            let entry = body_vars.entry(owner_id).or_default();
            for ident in decl
                .declarations
                .iter()
                .flat_map(|d| d.id.get_binding_identifiers())
            {
                entry.insert(ident.name.as_str());
            }
        } else if let Some(func) = kind.as_function()
            && func.is_function_declaration()
        {
            if let Some(id) = &func.id
                && let Some(owner_id) = enclosing_function_scope(nodes, node.id())
            {
                body_vars
                    .entry(owner_id)
                    .or_default()
                    .insert(id.name.as_str());
            }
            if let Some(owner_id) = top_level_fn_owner(nodes, node.id()) {
                top_level_fn_decls.insert(owner_id);
            }
        }
    }

    BodyAnalysis {
        top_level_fn_decls,
        body_vars,
    }
}

fn collect_shadowed<'a>(
    param_names: impl IntoIterator<Item = &'a str>,
    body_vars: Option<&std::collections::HashSet<&'a str>>,
    has_own_arguments: bool,
) -> Vec<&'a str> {
    let Some(vars) = body_vars else {
        return Vec::new();
    };
    let mut shadowed = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for name in param_names {
        if vars.contains(name) && seen.insert(name) {
            shadowed.push(name);
        }
    }
    if has_own_arguments && vars.contains("arguments") && seen.insert("arguments") {
        shadowed.push("arguments");
    }
    shadowed
}

fn guard_block_body<'a>(
    inserts: &mut Vec<GuardInsert>,
    bytes: &[u8],
    ctx: FuncGuardCtx,
    body: BlockBodySpan,
    param_names: impl IntoIterator<Item = &'a str>,
    analysis: &BodyAnalysis<'a>,
) {
    let use_iife = ctx.is_async || analysis.top_level_fn_decls.contains(&ctx.node_id);
    let shadowed = if use_iife {
        collect_shadowed(
            param_names,
            analysis.body_vars.get(&ctx.node_id),
            ctx.has_own_arguments,
        )
    } else {
        Vec::new()
    };
    let mode = if ctx.is_async {
        BlockGuardMode::AsyncIife(&shadowed)
    } else if use_iife {
        BlockGuardMode::SyncIife(&shadowed)
    } else {
        BlockGuardMode::Direct
    };
    push_block_guard(inserts, bytes, body, mode);
}

fn guard_sd_span(inserts: &mut Vec<GuardInsert>, is_trivial: bool, span: oxc_span::Span) {
    if !is_trivial {
        push_guard_pair(
            inserts,
            span.start as usize,
            span.end as usize,
            SD_CALL_ENTER,
            SD_CALL_EXIT,
        );
    }
}

fn guard_arrow_expr(
    inserts: &mut Vec<GuardInsert>,
    is_async: bool,
    is_trivial: bool,
    span: oxc_span::Span,
) {
    if is_trivial {
        return;
    }
    let (open, close) = if is_async {
        (STACK_CHECK_ASYNC_EXPR_ENTER, STACK_CHECK_ASYNC_EXPR_EXIT)
    } else {
        (STACK_CHECK_EXPR_ENTER, STACK_CHECK_EXPR_EXIT)
    };
    push_guard_pair(inserts, span.start as usize, span.end as usize, open, close);
}

struct GuardPlan {
    inserts: Vec<GuardInsert>,
    directive_end: Option<usize>,
    use_strict: bool,
}

fn collect_guard_inserts(js: &str, nodes: &oxc_semantic::AstNodes<'_>) -> Vec<GuardInsert> {
    use oxc_span::GetSpan;

    let analysis = analyze_function_bodies(nodes);
    let bytes = js.as_bytes();
    let mut inserts = Vec::new();

    for node in nodes.iter() {
        let kind = node.kind();
        if let Some(func) = kind.as_function()
            && !func.generator
            && let Some(body) = func.body.as_deref().filter(|b| !b.statements.is_empty())
        {
            let params = func
                .params
                .iter_bindings()
                .flat_map(|pat| pat.get_binding_identifiers())
                .map(|id| id.name.as_str());
            guard_block_body(
                &mut inserts,
                bytes,
                FuncGuardCtx {
                    node_id: node.id(),
                    is_async: func.r#async,
                    has_own_arguments: true,
                },
                BlockBodySpan {
                    start: body.span.start as usize,
                    end: body.span.end as usize,
                    after_directives: body.directives.last().map(|d| d.span.end as usize),
                },
                params,
                &analysis,
            );
        } else if let Some(arrow) = kind.as_arrow_function_expression() {
            if let Some(body) = arrow
                .body
                .as_function_body()
                .filter(|b| !b.statements.is_empty())
            {
                let params = arrow
                    .params
                    .iter_bindings()
                    .flat_map(|pat| pat.get_binding_identifiers())
                    .map(|id| id.name.as_str());
                guard_block_body(
                    &mut inserts,
                    bytes,
                    FuncGuardCtx {
                        node_id: node.id(),
                        is_async: arrow.r#async,
                        has_own_arguments: false,
                    },
                    BlockBodySpan {
                        start: body.span.start as usize,
                        end: body.span.end as usize,
                        after_directives: body.directives.last().map(|d| d.span.end as usize),
                    },
                    params,
                    &analysis,
                );
            } else if let Some(expr) = arrow.get_expression() {
                let inner = expr.without_parentheses();
                guard_arrow_expr(
                    &mut inserts,
                    arrow.r#async,
                    inner.is_literal() || inner.is_undefined(),
                    expr.span(),
                );
            }
        } else if let Some(param) = kind.as_formal_parameter()
            && let Some(init) = param.initializer.as_deref()
        {
            let inner = init.without_parentheses();
            guard_sd_span(
                &mut inserts,
                inner.is_literal() || inner.is_undefined(),
                init.span(),
            );
        } else if let Some(assign) = kind.as_assignment_pattern()
            && is_param_assignment_pattern(nodes, node.id())
        {
            let inner = assign.right.without_parentheses();
            guard_sd_span(
                &mut inserts,
                inner.is_literal() || inner.is_undefined(),
                assign.right.span(),
            );
        } else if let Some(prop) = kind.as_property_definition()
            && let Some(value) = prop.value.as_ref()
        {
            let inner = value.without_parentheses();
            guard_sd_span(
                &mut inserts,
                inner.is_literal() || inner.is_undefined(),
                value.span(),
            );
        }
    }
    inserts
}

fn recursion_guards(js: &str) -> GuardPlan {
    use oxc_allocator::Allocator;
    use oxc_parser::{ParseOptions, Parser};
    use oxc_semantic::SemanticBuilder;
    use oxc_span::SourceType;

    let has_callable =
        js.contains("=>") || js.contains("class") || (js.contains('(') && js.contains('{'));
    if !has_callable && !js.contains("use strict") {
        return GuardPlan {
            inserts: Vec::new(),
            directive_end: None,
            use_strict: false,
        };
    }
    let arena = Allocator::default();
    let parsed = Parser::new(&arena, js, SourceType::mjs())
        .with_options(ParseOptions {
            allow_return_outside_function: true,
            ..ParseOptions::default()
        })
        .parse();
    if parsed.fatal_error || parsed.diagnostics.errors().next().is_some() {
        return GuardPlan {
            inserts: Vec::new(),
            directive_end: None,
            use_strict: false,
        };
    }
    let directive_end = parsed
        .program
        .directives
        .last()
        .map(|d| d.span.end as usize);
    let use_strict = parsed.program.has_use_strict_directive();
    if !has_callable {
        return GuardPlan {
            inserts: Vec::new(),
            directive_end,
            use_strict,
        };
    }
    let tree = SemanticBuilder::new()
        .with_build_nodes(true)
        .build(&parsed.program)
        .semantic;
    GuardPlan {
        inserts: collect_guard_inserts(js, tree.nodes()),
        directive_end,
        use_strict,
    }
}

struct GuardedJs {
    code: String,
    depth: &'static str,
    directive_end: Option<usize>,
    use_strict: bool,
}

fn guard_recursion(js: String) -> GuardedJs {
    let mut plan = recursion_guards(&js);
    if plan.inserts.is_empty() {
        return GuardedJs {
            code: js,
            depth: "",
            directive_end: plan.directive_end,
            use_strict: plan.use_strict,
        };
    }
    // Keep line numbers for the loader's diagnostics and source maps. Sort by
    // byte offset; at identical offsets, closes precede opens (for adjacent
    // spans), inner closes (larger open offset) precede outer closes, and outer
    // opens (larger close offset) precede inner opens.
    plan.inserts.sort_unstable_by_key(|ins| {
        let tie = if ins.is_close {
            usize::MAX - ins.seq
        } else {
            ins.seq
        };
        (
            ins.offset,
            u8::from(!ins.is_close),
            std::cmp::Reverse(ins.partner),
            tie,
        )
    });
    let extra: usize = plan.inserts.iter().map(|ins| ins.text.len()).sum();
    let mut guarded = String::with_capacity(js.len() + extra);
    let mut cursor = 0;
    for ins in plan.inserts {
        guarded.push_str(&js[cursor..ins.offset]);
        guarded.push_str(&ins.text);
        cursor = ins.offset;
    }
    guarded.push_str(&js[cursor..]);
    GuardedJs {
        code: guarded,
        depth: STACK_DEPTH_DECL,
        directive_end: plan.directive_end,
        use_strict: plan.use_strict,
    }
}

fn wrap_raw_script(guarded: GuardedJs) -> String {
    let body = if guarded.depth.is_empty() {
        guarded.code
    } else if let Some(after) = guarded.directive_end {
        let semi = if after > 0 && guarded.code.as_bytes().get(after - 1) == Some(&b';') {
            ""
        } else {
            ";"
        };
        format!(
            "{}{semi}{}{}",
            &guarded.code[..after],
            guarded.depth,
            &guarded.code[after..],
        )
    } else {
        format!("{}{}", guarded.depth, guarded.code)
    };
    if guarded.use_strict {
        // loader.js prepends `const input = arguments[0];\n` inside `new AsyncFunction(...)`,
        // which would push a top-level `"use strict"` out of the directive prologue unless
        // the script runs as its own async function body.
        format!("return await (async function(){{{body}\n}})(input);")
    } else {
        body
    }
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

fn check_message(part: &str, size: usize) -> anyhow::Result<()> {
    anyhow::ensure!(
        size <= MESSAGE,
        "oversize {part} ({size} bytes, 1 MiB limit); fetch large data at run time and pass a store() or fromBase64() handle"
    );
    Ok(())
}

fn request(code: &[u8], input: &[u8]) -> anyhow::Result<Request> {
    check_message("guest source", code.len())?;
    let source = std::str::from_utf8(code)?;
    let mut syntax = None;
    let (code, args) = if let Some((verb, args)) = core_gate::call::sandboxed_input(input) {
        let guarded = guard_recursion(compile_ts_to_js(source, "verb.ts")?);
        let name = serde_json::to_string(verb.as_str())?;
        let sdk = sdk(source);
        // Keep the verb's `var` bindings out of the SDK's scope. Open the
        // function on the base line so its first source line is still 1.
        let code = format!(
            "{sdk}const verb = {name};\n\
             {}{BEGIN} return await (async () => {{\n{}\n}})();{CATCH}",
            guarded.depth, guarded.code
        );
        (code, args)
    } else if let Some((hook, args)) = core_gate::call::sandboxed_hook_input(input) {
        let guarded = guard_recursion(compile_ts_to_js(source, "hook.ts")?);
        let name = serde_json::to_string(hook.as_str())?;
        let sdk = sdk(source);
        let code = format!(
            concat!(
                "{sdk}const hook = {name}; ",
                "const event = JSON.parse(input);\n",
                "{depth}{begin} return await (async () => {{\n{body}\n}})();{catch}",
            ),
            sdk = sdk,
            name = name,
            depth = guarded.depth,
            begin = BEGIN,
            body = guarded.code,
            catch = CATCH,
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
    check_message("prepared guest source", code.len())?;
    check_message("guest input", args.len())?;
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
                    port: Arc::default(),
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
            if polled.is_ready() || self.port.lock().unwrap().waits || run_expired() {
                break polled;
            }
        };
        if result.is_ready() || !self.port.lock().unwrap().waits {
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
            Poll::Ready(Err(e)) => {
                self.said = Some(diagnostic(&format!(
                    "JavaScript runtime: {}",
                    e.root_cause()
                )));
                trapped
            }
            Poll::Pending => port.import.take().unwrap_or_else(|| {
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
    handles: handles::Handles,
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
            handles: handles::Handles::default(),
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
    use crate::forms::WalkForms;
    use core_pack_api::runner::with_run_values;
    use core_pack_api::{Access, Declaration, FormWalker};
    use std::collections::BTreeMap;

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

    /// The rows of `helpers.js` as a program is given them.
    fn paged_verbs() -> BTreeMap<String, Value> {
        let fence = QuickJs::fence(Arc::default(), Arc::new(|_, _| None));
        let mut fuel = core_machine::CODE_GUEST_BUDGET_DEFAULT as u64;
        let mut guest = fence
            .load(b"finish(__PAGED_VERBS);", b"", &mut fuel)
            .unwrap();
        match guest.step(None, &mut fuel) {
            GuestStep::Done { output } => serde_json::from_slice(&output).unwrap(),
            other => panic!("{other:?}: {:?}", guest.trap_text()),
        }
    }

    /// `helpers.js` reads as a script, and only a program that says one of its names is made to read it. Its rows
    /// hold every way a read of the catalogue is paged.
    #[test]
    fn cm10_helpers_parse_and_have_a_row_for_each_way_to_page() {
        compile_ts_to_js(HELPERS, "helpers.js").unwrap();
        for (source, said) in [
            ("for await (const n of each(notes.list)) finish(n);", true),
            ("finish(await oneiron.skill('count-notes'));", true),
            ("['reach'].forEach(finish); skills.list({});", false),
        ] {
            assert_eq!(sdk(source).contains(HELPERS), said, "{source}");
        }
        let rows = paged_verbs();
        for (cursor, kind) in [
            ("after", "token"),
            ("after", "last"),
            ("from", "token"),
            ("from", "count"),
            ("from", "piece"),
            ("page", "token"),
            ("page.after", "token"),
            ("offset", "token"),
            ("offset", "count"),
            ("cursor", "token"),
            ("handle", "step"),
        ] {
            let has = |row: &Value| row["inKey"] == cursor && row["kind"] == kind;
            assert!(rows.values().any(has), "no row goes on by {cursor}, {kind}");
        }
        for bare in ["memory.search", "notes.find", "notes.list", "skills.list"] {
            assert_eq!(rows[bare]["kind"], "once", "{bare}");
        }
    }

    /// The schema at the dotted `path`, a number being a place in a list, through what may be null. `None`: the form
    /// has no such field.
    fn field<'a>(schema: &'a Value, path: &str) -> Option<&'a Value> {
        path.split('.').try_fold(schema, |at, name| {
            let within = |form: &'a Value| match name.parse::<usize>() {
                Ok(place) => form["prefixItems"].get(place).or(form.get("items")),
                Err(_) => form["properties"].get(name),
            };
            within(at).or_else(|| at["anyOf"].as_array()?.iter().find_map(within))
        })
    }

    /// Whether the form is any JSON: its schema names no field to hold a row to.
    fn any_json(form: &Value) -> bool {
        form.get("type").is_none() && form.get("anyOf").is_none()
    }

    /// What is wrong with `row` by the forms of its verb: where the cursor goes in and comes out, where the items
    /// are, and what the first call has to say of the page.
    fn misfits(row: &Value, input: &Value, output: &Value) -> Vec<String> {
        let mut wrong = Vec::new();
        let (kind, list) = (row["kind"].as_str().unwrap(), row["listKey"].as_str());
        let items = list.map_or(Some(output), |list| field(output, list));
        let piece = list.is_some_and(|list| list.ends_with("bytes") || list.ends_with("text"));
        let list_there = items.is_some_and(|items| piece || items["type"] == "array");
        if !any_json(output) && !list_there {
            wrong.push(format!("no list at {list:?}"));
        }
        if let Some(cursor) = row["inKey"].as_str() {
            if !any_json(input) && field(input, cursor).is_none() {
                wrong.push(format!("takes no {cursor}"));
            }
            let needed = input["required"].as_array().into_iter().flatten();
            for name in needed.filter_map(Value::as_str) {
                let of_a_page = [cursor, "count", "len", "limit", "size"].contains(&name);
                if of_a_page && row["first"].get(name).is_none() {
                    wrong.push(format!("the first call must say {name}"));
                }
            }
        }
        if let Some(out) = row["outKey"].as_str() {
            let from = if kind == "last" {
                items.map(|items| &items["items"])
            } else {
                Some(output)
            };
            if !any_json(output) && from.and_then(|from| field(from, out)).is_none() {
                wrong.push(format!("answers no {out}"));
            }
        }
        let nothing = row.get("first").is_some_and(Value::is_null);
        if nothing != (input["type"] == "null") {
            wrong.push("a verb that takes nothing says first: null, and no other does".into());
        }
        wrong
    }

    /// The forms of three packs that only the home host walks, those of their reads in the table.
    fn walked_at_home(forms: &mut Forms) {
        use pack_model_training::forms as training;
        use pack_room_participation::forms as room;
        use pack_skills::forms as skills;

        forms.form::<room::ThreadsArgs>(room::names::THREADS_ARGS);
        forms.form::<room::Threads>(room::names::THREADS);
        forms.form::<skills::ListArgs>(skills::names::LIST_ARGS);
        forms.form::<Vec<skills::SkillSeen>>(skills::names::SEEN_LIST);
        forms.form::<training::ResultAsk>(training::names::RESULT_ASK);
        forms.form::<training::ResultSeen>(training::names::RESULT_SEEN);
    }

    /// Every read of the core and of the packs linked here that takes a cursor has a row, and each row is what the
    /// verb's own forms say. A row for a verb of another pack is named, so that one whose verb is gone or misspelt
    /// fails here.
    #[test]
    fn cm10_every_paged_read_linked_here_has_a_row_that_fits_its_forms() {
        const CURSORS: [&str; 6] = ["after", "from", "page", "offset", "cursor", "handle"];
        // They have a field of such a name that is no cursor: the bounds of a range, the size of a page, the address
        // of a web page, or a field that the verb passes over.
        const NOT_PAGED: [&str; 5] = [
            "skills.find",
            "talk.read.span",
            "talk.read.threads",
            "talk.wake.read",
            "tasks.get",
        ];
        const LINKED_AT_HOME: [&str; 16] = [
            "app.row.query",
            "app.stream.read",
            "artifacts.list",
            "artifacts.read",
            "artifacts.serve",
            "artifacts.tree.read",
            "codemode.calls.read",
            "codemode.result.read",
            "consolidate.conflict.page",
            "consolidate.strength.page",
            "dispatch.inbox",
            "extract.owed.page",
            "fold.output.read",
            "loop.steps",
            "rented.gce.account.list",
            "seatattach.wakes.take",
        ];
        let core = core_gate::tables::core_decl().unwrap();
        let packs: [(Declaration, WalkForms); 19] = [
            (
                pack_budget_presets::declaration(),
                pack_budget_presets::forms,
            ),
            (pack_context_board::declaration(), pack_context_board::forms),
            (pack_gpu_jobs::declaration(), pack_gpu_jobs::forms),
            (pack_lens::declaration(), pack_lens::forms),
            (pack_linux_scope::declaration(), pack_linux_scope::forms),
            (
                pack_local_inference::declaration(),
                pack_local_inference::forms,
            ),
            (pack_model_library::declaration(), pack_model_library::forms),
            (pack_model_routing::declaration(), pack_model_routing::forms),
            (pack_model_training::declaration(), walked_at_home),
            (pack_notes::declaration(), pack_notes::forms),
            (pack_program::declaration(), pack_program::forms),
            (
                pack_recall_ranking::declaration(),
                pack_recall_ranking::forms,
            ),
            (pack_room_participation::declaration(), walked_at_home),
            (
                pack_sandbox_runner::declaration(),
                pack_sandbox_runner::forms,
            ),
            (pack_skills::declaration(), walked_at_home),
            (pack_source_import::declaration(), pack_source_import::forms),
            (pack_talk::declaration(), pack_talk::forms),
            (pack_tasks::declaration(), pack_tasks::forms),
            (pack_timers::declaration(), pack_timers::forms),
        ];
        let (compiled, walks): (Vec<_>, Vec<_>) = packs.into_iter().unzip();
        let forms = Forms::of(&core, &compiled, &walks);
        let mut rows = paged_verbs();
        let (mut wrong, mut unheld) = (Vec::new(), Vec::new());
        let verbs = std::iter::once(&core)
            .chain(&compiled)
            .flat_map(|pack| &pack.verbs);
        // An entry that fills a port is called by the core alone.
        for verb in verbs.filter(|verb| verb.access == Access::Read && verb.fills.is_none()) {
            let name = verb.name.as_str();
            let (row, form) = (rows.remove(name), forms.rpc_binding(&verb.name));
            let Some(form) = form else {
                if row.is_some() {
                    wrong.push(format!("{name}: its forms are not walked here"));
                }
                continue;
            };
            let (input, output) = (&form.input_schema, &form.output_schema);
            let Some(row) = row else {
                let takes = |cursor: &&str| field(input, cursor).is_some();
                let nothing = input["type"] == "null" && output["type"] == "array";
                if nothing || CURSORS.iter().any(takes) && !NOT_PAGED.contains(&name) {
                    wrong.push(format!("{name}: takes a cursor or nothing, and has no row"));
                }
                continue;
            };
            for (side, form) in [("input", input), ("output", output)] {
                if any_json(form) {
                    unheld.push(format!("{name}: {side}"));
                }
            }
            let otherwise = row["with"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(_, change)| {
                    let mut row = row.clone();
                    let change = change.as_object().unwrap().clone();
                    row.as_object_mut().unwrap().extend(change);
                    row
                });
            for row in std::iter::once(row.clone()).chain(otherwise) {
                let misfits = misfits(&row, input, output).into_iter();
                wrong.extend(misfits.map(|why| format!("{name}: {why}")));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
        assert_eq!(unheld, ["program.read: input", "talk.read.session: output"]);
        assert_eq!(rows.keys().collect::<Vec<_>>(), LINKED_AT_HOME);
    }

    #[test]
    fn native_code_built_for_another_engine_is_refused() {
        let mut other = engine::config();
        let other = Engine::new(other.consume_fuel(false)).unwrap();
        assert!(native(&other).is_err());
    }

    fn test_quickjs() -> &'static QuickJs {
        static JS: OnceLock<QuickJs> = OnceLock::new();
        JS.get_or_init(|| QuickJs::admitted().expect("admitted QuickJS"))
    }

    fn run_raw_done(code: &str) -> String {
        let mut fuel = core_machine::CODE_GUEST_BUDGET_DEFAULT as u64;
        let mut guest = test_quickjs().program(
            request(code.as_bytes(), b"").unwrap(),
            Arc::default(),
            Arc::new(|_, _| None),
            None,
        );
        match guest.step(None, &mut fuel) {
            GuestStep::Done { output } => String::from_utf8(output).unwrap(),
            other => panic!("expected Done, got {other:?}: {:?}", guest.trap_text()),
        }
    }

    fn run_raw_trapped(code: &str) -> String {
        let mut fuel = core_machine::CODE_GUEST_BUDGET_DEFAULT as u64;
        let mut guest = test_quickjs().program(
            request(code.as_bytes(), b"").unwrap(),
            Arc::default(),
            Arc::new(|_, _| None),
            None,
        );
        match guest.step(None, &mut fuel) {
            GuestStep::Trapped { .. } => {
                String::from_utf8(guest.trap_text().expect("trap text").into_bytes()).unwrap()
            }
            other => panic!("expected Trapped, got {other:?}"),
        }
    }

    #[test]
    fn cm3_recursion_fix_hold_async_fanout_and_race_do_not_overflow_or_leak() {
        let out = run_raw_done(
            r#"
            function sum(n) { return n <= 0 ? 0 : n + sum(n - 1); }

            // 1. Concurrent Promise.all fan-out (block body and concise async arrow)
            const blockFanout = await Promise.all(
                Array.from({ length: 300 }, async (_, i) => {
                    await Promise.resolve();
                    return i;
                })
            );
            const conciseFanout = await Promise.all(
                Array.from({ length: 300 }, async (_, i) => await Promise.resolve(i))
            );
            const expectedSum = (300 * 299) / 2;

            // 2. Unsettled promises in Promise.race leak zero depth
            async function asyncNever() {
                await new Promise(() => {});
            }
            let raceCount = 0;
            let raceIdx = 0;
            while (raceIdx < 300) {
                raceIdx += 1;
                raceCount += (await Promise.race([asyncNever(), Promise.resolve(1)]));
            }
            const afterRaceSum = sum(200);

            // 3. `for await` suspension releases depth immediately and leaks zero depth
            const neverIterable = {
                [Symbol.asyncIterator]() {
                    return { next() { return new Promise(() => {}); } };
                }
            };
            async function forAwaitNever() {
                for await (const _ of neverIterable) {}
            }
            let forAwaitRaceCount = 0;
            let forIdx = 0;
            while (forIdx < 300) {
                forIdx += 1;
                forAwaitRaceCount += (await Promise.race([forAwaitNever(), Promise.resolve(1)]));
            }
            const afterForAwaitSum = sum(200);

            // 4. Sync recursion inside async functions/arrows still rejects cleanly and unwinds
            async function asyncReturn() { return asyncReturn(); }
            async function asyncAwait() { await asyncAwait(); }
            const asyncConcise = async () => asyncConcise();
            async function catchAsync(fn) {
                try {
                    await fn();
                    return "no-throw";
                } catch (e) {
                    return `${e.name}: ${e.message}`;
                }
            }
            const errReturn = await catchAsync(asyncReturn);
            const errAwait = await catchAsync(asyncAwait);
            const errConcise = await catchAsync(asyncConcise);
            const afterOverflowSum = sum(200);

            // 5. Parameter shadowing with `var` preserves argument; unshadowed preserves mapped arguments
            async function shadowed(x) {
                var x;
                await Promise.resolve();
                return x;
            }
            async function mappedArgs(x) {
                x = 99;
                await Promise.resolve();
                return arguments[0];
            }

            finish(JSON.stringify({
                blockSum: blockFanout.reduce((a, b) => a + b, 0),
                conciseSum: conciseFanout.reduce((a, b) => a + b, 0),
                expectedSum,
                raceCount,
                afterRaceSum,
                forAwaitRaceCount,
                afterForAwaitSum,
                errReturn,
                errAwait,
                errConcise,
                afterOverflowSum,
                shadowed: await shadowed(42),
                mapped: await mappedArgs(1),
            }));
            "#,
        );
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["blockSum"], v["expectedSum"], "{v}");
        assert_eq!(v["conciseSum"], v["expectedSum"], "{v}");
        assert_eq!(v["raceCount"], 300, "{v}");
        assert_eq!(v["afterRaceSum"], 20100, "{v}");
        assert_eq!(v["forAwaitRaceCount"], 300, "{v}");
        assert_eq!(v["afterForAwaitSum"], 20100, "{v}");
        assert_eq!(v["errReturn"], "InternalError: stack overflow", "{v}");
        assert_eq!(v["errAwait"], "InternalError: stack overflow", "{v}");
        assert_eq!(v["errConcise"], "InternalError: stack overflow", "{v}");
        assert_eq!(v["afterOverflowSum"], 20100, "{v}");
        assert_eq!(v["shadowed"], 42, "{v}");
        assert_eq!(v["mapped"], 99, "{v}");
    }

    #[test]
    fn cm3_recursion_fix_hold_function_body_declarations_and_strict_duplicates() {
        let out = run_raw_done(
            r#"
            function helper() { return 2; }
            function sloppyFnAndVar() {
                function h() { return 1; }
                var h = helper();
                return h;
            }
            function strictFnAndVar() {
                "use strict";
                function h() { return 1; }
                var h = helper();
                return h;
            }
            function hoistingPreserved() {
                return h();
                function h() { return 7; }
                var h = 9;
            }
            class DupClass {
                run() {
                    function h() { return 1; }
                    function h() { return 2; }
                    return h();
                }
            }
            function shadowedParamWithFn(x) {
                var x;
                function h() { return 1; }
                var h = 2;
                return x + h;
            }
            function labeledFn() {
                lbl: function h() {
                    return 3;
                }
                return h();
            }
            const arrowWithFnDecl = (x) => {
                var x;
                function h() { return 3; }
                var h = 5;
                return x + h;
            };
            class Base {
                constructor(v) { this.base = v; }
            }
            class Sub extends Base {
                field = 10;
                constructor(v) {
                    function h() { return 1; }
                    var h = 2;
                    super(v + h);
                }
            }
            function recWithFnDecl(n) {
                function noop() {}
                return recWithFnDecl(n + 1);
            }
            function sum(n) { return n <= 0 ? 0 : n + sum(n - 1); }

            let recErr = "no-throw";
            try {
                recWithFnDecl(0);
            } catch (e) {
                recErr = `${e.name}: ${e.message}`;
            }
            const sub = new Sub(30);
            finish(JSON.stringify({
                sloppy: sloppyFnAndVar(),
                strict: strictFnAndVar(),
                hoisted: hoistingPreserved(),
                dupClass: new DupClass().run(),
                shadowed: shadowedParamWithFn(40),
                labeled: labeledFn(),
                arrow: arrowWithFnDecl(10),
                subBase: sub.base,
                subField: sub.field,
                recErr,
                recovered: sum(200),
            }));
            "#,
        );
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["sloppy"], 2, "{v}");
        assert_eq!(v["strict"], 2, "{v}");
        assert_eq!(v["hoisted"], 7, "{v}");
        assert_eq!(v["dupClass"], 2, "{v}");
        assert_eq!(v["shadowed"], 42, "{v}");
        assert_eq!(v["labeled"], 3, "{v}");
        assert_eq!(v["arrow"], 15, "{v}");
        assert_eq!(v["subBase"], 32, "{v}");
        assert_eq!(v["subField"], 10, "{v}");
        assert_eq!(v["recErr"], "InternalError: stack overflow", "{v}");
        assert_eq!(v["recovered"], 20100, "{v}");
    }

    #[test]
    fn cm3_recursion_fix_hold_define_property_getters_and_iterators_are_caught() {
        // Each script avoids object literals, classes, computed members, assignments,
        // and Proxy so it directly tests that the unsound call-site skip is gone.
        let getter_block = run_raw_done(
            r#"
            const o = Object.create(null);
            function g() { return o.x; }
            Object.defineProperty(o, "x", Object.fromEntries([["get", g]]));
            let err = "no-throw";
            try {
                void o.x;
            } catch (e) {
                err = `${e.name}: ${e.message}`;
            }
            function sum(n) { return n <= 0 ? 0 : n + sum(n - 1); }
            finish(JSON.stringify([err, sum(200)]));
            "#,
        );
        assert_eq!(getter_block, r#"["InternalError: stack overflow",20100]"#);

        let getter_global_arrow = run_raw_done(
            r#"
            const g = () => x;
            Object.defineProperty(globalThis, "x", Object.fromEntries([["get", g]]));
            let err = "no-throw";
            try {
                void x;
            } catch (e) {
                err = `${e.name}: ${e.message}`;
            }
            function sum(n) { return n <= 0 ? 0 : n + sum(n - 1); }
            finish(JSON.stringify([err, sum(200)]));
            "#,
        );
        assert_eq!(
            getter_global_arrow,
            r#"["InternalError: stack overflow",20100]"#
        );

        let iterator_destructure = run_raw_done(
            r#"
            const it = Object.create(null);
            function iter() {
                const [a] = it;
                return a;
            }
            Object.defineProperty(it, Symbol.iterator, Object.fromEntries([["value", iter]]));
            let err = "no-throw";
            try {
                const [a] = it;
                void a;
            } catch (e) {
                err = `${e.name}: ${e.message}`;
            }
            function sum(n) { return n <= 0 ? 0 : n + sum(n - 1); }
            finish(JSON.stringify([err, sum(200)]));
            "#,
        );
        assert_eq!(
            iterator_destructure,
            r#"["InternalError: stack overflow",20100]"#
        );
    }

    #[test]
    fn cm3_recursion_fix_hold_default_params_and_class_fields_are_caught() {
        let out = run_raw_done(
            r#"
            function catchOverflow(fn) {
                try {
                    fn();
                    return "no-throw";
                } catch (e) {
                    return `${e.name}: ${e.message}`;
                }
            }
            function fBody(x = fBody()) { return x; }
            function fEmpty(x = fEmpty()) {}
            const arrowId = (x = arrowId()) => x;
            const arrowLit = (x = arrowLit()) => 1;
            function fDestruct({ a = fDestruct() } = {}) {}
            class MethodDefault { m(x = this.m()) { return x; } }
            class FieldParens { x = new FieldParens(); }
            class FieldNoParens { x = new FieldNoParens; }
            class FieldPrivate { #x = new FieldPrivate(); }

            // Normal default params and class fields referencing this, super.m(), and #private
            function normalDefaults(a = 1, b = a + 1) { return [a, b]; }
            class Base { m() { return 10; } }
            class Sub extends Base {
                #a = 1;
                #b = this.#a + 1;
                c = super.m() + this.#b;
                get summary() { return [this.#a, this.#b, this.c]; }
            }
            function sum(n) { return n <= 0 ? 0 : n + sum(n - 1); }

            finish(JSON.stringify({
                fBody: catchOverflow(() => fBody()),
                fEmpty: catchOverflow(() => fEmpty()),
                arrowId: catchOverflow(() => arrowId()),
                arrowLit: catchOverflow(() => arrowLit()),
                fDestruct: catchOverflow(() => fDestruct()),
                methodDefault: catchOverflow(() => new MethodDefault().m()),
                fieldParens: catchOverflow(() => new FieldParens()),
                fieldNoParens: catchOverflow(() => new FieldNoParens),
                fieldPrivate: catchOverflow(() => new FieldPrivate()),
                normalDefaults: [normalDefaults(), normalDefaults(10), normalDefaults(10, 5)],
                subSummary: new Sub().summary,
                recovered: sum(200),
            }));
            "#,
        );
        let v: Value = serde_json::from_str(&out).unwrap();
        for key in [
            "fBody",
            "fEmpty",
            "arrowId",
            "arrowLit",
            "fDestruct",
            "methodDefault",
            "fieldParens",
            "fieldNoParens",
            "fieldPrivate",
        ] {
            assert_eq!(v[key], "InternalError: stack overflow", "{key}: {v}");
        }
        assert_eq!(
            v["normalDefaults"],
            json!([[1, 2], [10, 11], [10, 5]]),
            "{v}"
        );
        assert_eq!(v["subSummary"], json!([1, 2, 12]), "{v}");
        assert_eq!(v["recovered"], 20100, "{v}");

        // Zero-parentheses class script still enters the guard (not skipped by fast path)
        let no_parens_trap = run_raw_trapped("class C { x = new C; } new C;");
        assert!(
            no_parens_trap.contains("InternalError: stack overflow"),
            "{no_parens_trap}"
        );
    }

    #[test]
    fn cm3_recursion_fix_hold_raw_script_preserves_top_level_use_strict() {
        let caught_semi = run_raw_done(
            r#""use strict"; function f(x) { return x + 1; } try { undeclared = f(1); finish("sloppy"); } catch (e) { finish(e.name); }"#,
        );
        assert_eq!(caught_semi, "ReferenceError");

        let trapped_semi =
            run_raw_trapped(r#""use strict"; function f(x) { return x + 1; } undeclared = f(1);"#);
        assert!(trapped_semi.contains("ReferenceError"), "{trapped_semi}");

        let caught_comment_asi = run_raw_done(
            "/* comment */\n\"use strict\"\nfunction f(x) { return x + 1; }\ntry { undeclared = f(1); finish(\"sloppy\"); } catch (e) { finish(e.name); }",
        );
        assert_eq!(caught_comment_asi, "ReferenceError");

        let trapped_comment_asi = run_raw_trapped(
            "/* comment */\n\"use strict\"\nfunction f(x) { return x + 1; }\nundeclared = f(1);",
        );
        assert!(
            trapped_comment_asi.contains("ReferenceError"),
            "{trapped_comment_asi}"
        );

        let strict_overflow = run_raw_done(
            r#""use strict"; function r(n) { return r(n + 1); } try { r(0); } catch (e) { finish(`${e.name}: ${e.message}`); }"#,
        );
        assert_eq!(strict_overflow, "InternalError: stack overflow");

        // Multi-line guarded functions, async functions, and class fields keep exact line numbers.
        let multiline = concat!(
            "function a() {\n",                                // line 1
            "    function h() { return 1; }\n",                // line 2
            "    var h = 2;\n",                                // line 3
            "    return h;\n",                                 // line 4
            "}\n",                                             // line 5
            "async function b() {\n",                          // line 6
            "    await Promise.resolve();\n",                  // line 7
            "    return a();\n",                               // line 8
            "}\n",                                             // line 9
            "class C {\n",                                     // line 10
            "    x = a() + 1;\n",                              // line 11
            "    boom() {\n",                                  // line 12
            "        throw new RangeError(\"exact-line\");\n", // line 13
            "    }\n",                                         // line 14
            "}\n",                                             // line 15
            "await b();\n",                                    // line 16
            "new C().boom();\n",                               // line 17
        );
        let guarded = guard_recursion(multiline.to_owned());
        assert_eq!(
            guarded.code.matches('\n').count(),
            multiline.matches('\n').count()
        );
        let fence = QuickJs::fence(Arc::default(), Arc::new(|_, _| None));
        let values = RunValues {
            unix_ms: 1_749_124_800_123,
            seed: [1; 32],
        };
        let mut fuel = core_machine::CODE_GUEST_BUDGET_DEFAULT as u64;
        let mut guest = with_run_values(values, || {
            fence.load(multiline.as_bytes(), b"", &mut fuel).unwrap()
        });
        assert!(matches!(
            guest.step(None, &mut fuel),
            GuestStep::Trapped { .. }
        ));
        let trap = String::from_utf8(guest.trap_text().unwrap().into_bytes()).unwrap();
        assert!(
            trap.contains("RangeError: exact-line (at line 13:"),
            "{trap}"
        );
    }
}
