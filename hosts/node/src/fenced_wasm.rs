//! One Store per pack invocation. Only the compiled, linked component is shared:
//! the imports, run values, memory and suspended stack belong to a single START.

use crate::fenced_code::GUEST_TRAPPED;
use crate::forms::Forms;
use crate::runner::{GuestStep, InProgramFence, InProgramGuest};
use core_base::register::Name;
use core_pack_api::runner::{
    FENCE_WASM_IN_PROGRAM, FenceLoadContext, TrapText, run_expired, run_values,
};
use core_pack_api::{ContentHash, ImportAnswer};
use serde_json::value::RawValue;
use std::collections::{BTreeSet, VecDeque};
use std::future::poll_fn;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use wasmtime::component::{Component, Linker, types::ComponentItem};
use wasmtime::{Config, Engine, Store, StoreContextMut, StoreLimits, StoreLimitsBuilder, Trap};

wasmtime::component::bindgen!({
    inline: r#"
        package oneiron:wasm-pack@1.0.0;

        world pack-body {
            import clock-now-unix-ms: func() -> u64;
            import random-bytes: func(length: u32) -> result<list<u8>, string>;
            import verb-names: func() -> result<list<string>, string>;
            import verb-call: func(verb: string, input: string) -> result<string, string>;

            export run-verb: func(verb: string, input: string) -> result<string, string>;
        }
    "#,
    world: "pack-body",
    exports: { default: async },
});

const COMPONENT: usize = 16 << 20;
const MEMORY: usize = 32 << 20;
const MESSAGE: usize = 1 << 20;
const OUTPUT: usize = 24 << 20;
const RANDOM: u32 = 64 << 10;
const LOOK_EVERY: u64 = 10_000_000;
const CACHE_SIZE: usize = 32;
const PROOF_MS: u64 = 1_700_000_000_000;
const PROOF_SEED: u64 = 0x4f6e_6569_726f_6e31;

#[derive(Default)]
struct Cache {
    entries: VecDeque<(ContentHash, Arc<PackBodyPre<Step>>)>,
    #[cfg(test)]
    compiled_count: usize,
}

/// The interpreter for [`FENCE_WASM_IN_PROGRAM`]. Nothing in the linker has
/// access to a verb implementation: only the caller can answer a request.
pub struct WasmComponentFence {
    forms: Arc<Forms>,
    linker: Linker<Step>,
    cache: Mutex<Cache>,
}

impl WasmComponentFence {
    pub fn new(forms: Arc<Forms>) -> wasmtime::Result<Self> {
        let mut config = Config::new();
        config
            .consume_fuel(true)
            .wasm_component_model(true)
            .max_wasm_stack(2 << 20)
            .async_stack_size(4 << 20)
            .cranelift_nan_canonicalization(true)
            .relaxed_simd_deterministic(true);
        let mut linker = Linker::<Step>::new(&Engine::new(&config)?);
        let mut root = linker.root();
        root.func_wrap("clock-now-unix-ms", |store, ()| Ok((store.data().now_ms,)))?;
        root.func_wrap("random-bytes", |mut store, (length,)| {
            check_time()?;
            Ok((store.data_mut().random_bytes(length),))
        })?;
        root.func_wrap("verb-names", |store, ()| {
            check_time()?;
            let names = store.data().imports.iter().map(Name::to_string).collect();
            Ok((Ok::<Vec<String>, String>(names),))
        })?;
        // The asynchronous import needs the Store itself to settle a step's fuel.
        root.func_wrap_async("verb-call", |store, (verb, input)| {
            Box::new(verb_call(store, verb, input))
        })?;
        Ok(Self {
            forms,
            linker,
            cache: Mutex::default(),
        })
    }

    pub fn fence(forms: Arc<Forms>) -> wasmtime::Result<Arc<dyn InProgramFence>> {
        Ok(Arc::new(Self::new(forms)?))
    }

    fn compiled(&self, code: &[u8], hash: ContentHash) -> wasmtime::Result<Arc<PackBodyPre<Step>>> {
        let mut cache = self.cache.lock().unwrap();
        check_time()?;
        if let Some(i) = cache.entries.iter().position(|(key, _)| *key == hash) {
            let entry = cache.entries.remove(i).unwrap();
            let pre = entry.1.clone();
            cache.entries.push_front(entry);
            return Ok(pre);
        }
        let engine = self.linker.engine();
        let component = Component::from_binary(engine, code)?;
        // An empty or type-only interface could otherwise match an absent
        // linker entry. Accept only functions, even for unused imports.
        for (name, item) in component.component_type().imports(engine) {
            wasmtime::ensure!(
                matches!(item.ty, ComponentItem::ComponentFunc(_)),
                "forbidden component import: {name}"
            );
        }
        let pre = Arc::new(PackBodyPre::new(self.linker.instantiate_pre(&component)?)?);
        #[cfg(test)]
        {
            cache.compiled_count += 1;
        }
        if cache.entries.len() == CACHE_SIZE {
            cache.entries.pop_back();
        }
        cache.entries.push_front((hash, pre.clone()));
        Ok(pre)
    }

    fn prepare(
        &self,
        code: &[u8],
        input: &[u8],
        ctx: Option<&FenceLoadContext<'_>>,
        port: Arc<Mutex<Port>>,
    ) -> wasmtime::Result<(Arc<PackBodyPre<Step>>, Step, Request)> {
        check_time()?;
        wasmtime::ensure!(code.len() <= COMPONENT, "oversize Wasm component");
        wasmtime::ensure!(
            code.starts_with(b"\0asm\x0d\0\x01\0"),
            "expected a Wasm component"
        );
        let request = request(input)?;
        let hash = ContentHash::of(code);
        let imports = match ctx {
            Some(ctx) => {
                let start = ctx.start;
                wasmtime::ensure!(
                    start.guest == hash
                        && start.fence == FENCE_WASM_IN_PROGRAM
                        && start.input == input,
                    "Wasm component does not match START"
                );
                start.imports.iter().cloned().collect()
            }
            // A bare probe has no START to grant it imports.
            None => BTreeSet::new(),
        };
        let pre = self.compiled(code, hash)?;
        let step = Step::new(self.forms.clone(), imports, port);
        Ok((pre, step, request))
    }

    fn program(&self, code: &[u8], input: &[u8], ctx: Option<&FenceLoadContext<'_>>) -> Program {
        let port = Arc::default();
        let prepared = self.prepare(code, input, ctx, Arc::clone(&port));
        // A load error also goes through step, so Runner can take its TrapText.
        let run = async move {
            let (pre, step, request) = prepared?;
            let budget = step.port.lock().unwrap().fuel;
            let mut store = Store::new(pre.engine(), step);
            store.limiter(|step| &mut step.limits);
            store.set_fuel(budget)?;
            store.fuel_async_yield_interval(Some(LOOK_EVERY))?;
            let result = async {
                let guest = pre.instantiate_async(&mut store).await?;
                guest
                    .call_run_verb(&mut store, request.verb.as_str(), &request.input)
                    .await
            }
            .await;
            store.data().port.lock().unwrap().fuel = store.get_fuel()?;
            result
        };
        Program {
            port,
            run: Some(Box::pin(run)),
            waiting: false,
            diagnostic: None,
        }
    }
}

impl InProgramFence for WasmComponentFence {
    fn load(
        &self,
        code: &[u8],
        input: &[u8],
        _fuel: &mut u64,
    ) -> Result<Box<dyn InProgramGuest>, Name> {
        Ok(Box::new(self.program(code, input, None)))
    }

    fn load_with_context(
        &self,
        ctx: &FenceLoadContext<'_>,
        code: &[u8],
        input: &[u8],
        _fuel: &mut u64,
    ) -> Result<Box<dyn InProgramGuest>, Name> {
        Ok(Box::new(self.program(code, input, Some(ctx))))
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    verb: Name,
    input: String,
}

fn request(input: &[u8]) -> wasmtime::Result<Request> {
    if let Some((verb, args)) = core_gate::call::sandboxed_input(input) {
        wasmtime::ensure!(args.len() <= MESSAGE, "oversize sandboxed input");
        serde_json::from_slice::<&RawValue>(args)?;
        return Ok(Request {
            verb,
            input: std::str::from_utf8(args)?.to_owned(),
        });
    }
    wasmtime::ensure!(input.len() <= MESSAGE, "oversize Wasm input");
    Ok(serde_json::from_slice(input)?)
}

fn check_time() -> wasmtime::Result<()> {
    if run_expired() {
        return Err(Trap::OutOfFuel.into());
    }
    Ok(())
}

struct Step {
    forms: Arc<Forms>,
    imports: BTreeSet<Name>,
    port: Arc<Mutex<Port>>,
    limits: StoreLimits,
    now_ms: u64,
    seed: u64,
}

impl Step {
    fn new(forms: Arc<Forms>, imports: BTreeSet<Name>, port: Arc<Mutex<Port>>) -> Self {
        let (now_ms, seed) = run_values().map_or((PROOF_MS, PROOF_SEED), |values| {
            let first = values
                .seed
                .first_chunk()
                .expect("eight bytes of a run seed");
            (values.unix_ms, u64::from_le_bytes(*first).max(1))
        });
        Self {
            forms,
            imports,
            port,
            now_ms,
            seed,
            limits: StoreLimitsBuilder::new()
                .memory_size(MEMORY)
                .table_elements(10_000)
                .instances(16)
                .tables(16)
                .memories(16)
                .trap_on_grow_failure(true)
                .build(),
        }
    }

    fn random_bytes(&mut self, length: u32) -> Result<Vec<u8>, String> {
        if length > RANDOM {
            return Err("too many random bytes".into());
        }
        // The same xorshift64 stream as the JavaScript fence.
        Ok((0..length)
            .map(|_| {
                self.seed ^= self.seed << 13;
                self.seed ^= self.seed >> 7;
                self.seed ^= self.seed << 17;
                self.seed as u8
            })
            .collect())
    }

    fn arguments(&self, name: String, input: String) -> Result<(Name, Vec<u8>, Wire), String> {
        let verb = Name::try_from(name).map_err(|_| "invalid verb name")?;
        if !self.imports.contains(&verb) {
            return Err("verb not imported".into());
        }
        if input.len() > MESSAGE {
            return Err("oversize verb-call input".into());
        }
        match self.forms.args(&verb, &input, None) {
            Some(args) => Ok((verb, args.map_err(|e| e.to_string())?, Wire::Form)),
            None => {
                serde_json::from_str::<&RawValue>(&input).map_err(|e| e.to_string())?;
                Ok((verb, input.into_bytes(), Wire::Json))
            }
        }
    }
}

// Choose the wire before suspension. An invalid answer to a registered
// call must never get a second chance as raw UTF-8.
enum Wire {
    Form,
    Json,
}

impl Wire {
    fn reply(self, forms: &Forms, verb: &Name, answer: ImportAnswer) -> Result<String, String> {
        match answer {
            ImportAnswer::Answered { output } => match self {
                Self::Form => forms
                    .output(verb, &output)
                    .map(|v| v.to_string())
                    .ok_or_else(|| format!("wrong output form for {verb}")),
                Self::Json => String::from_utf8(output).map_err(|e| e.to_string()),
            },
            // The port deliberately releases only the refusal word. As in
            // QuickJS it supplies both the word and the public detail.
            ImportAnswer::Refused { word } => Err(format!("{word}: {word}")),
            // Includes ImportAnswer::held(), whose word is IMPORT_HELD.
            ImportAnswer::DoneNotAtHand { word } => Err(word.to_string()),
        }
    }
}

// Only step polls the future. Never hold this lock across a poll or await.
#[derive(Default)]
struct Port {
    fuel: u64,
    request: Option<(Name, Vec<u8>)>,
    answer: Option<ImportAnswer>,
}

async fn verb_call(
    mut store: StoreContextMut<'_, Step>,
    name: String,
    input: String,
) -> wasmtime::Result<(Result<String, String>,)> {
    check_time()?;
    let (verb, args, wire) = match store.data().arguments(name, input) {
        Ok(call) => call,
        Err(why) => return Ok((Err(why),)),
    };
    let port = store.data().port.clone();
    *port.lock().unwrap() = Port {
        fuel: store.get_fuel()?,
        request: Some((verb.clone(), args)),
        answer: None,
    };
    let (answer, budget) = poll_fn(|_| {
        let mut port = port.lock().unwrap();
        match port.answer.take() {
            Some(answer) => Poll::Ready((answer, port.fuel)),
            None => Poll::Pending,
        }
    })
    .await;
    store.set_fuel(budget)?;
    Ok((wire.reply(&store.data().forms, &verb, answer),))
}

type Ended = wasmtime::Result<Result<String, String>>;

struct Program {
    port: Arc<Mutex<Port>>,
    run: Option<Pin<Box<dyn Future<Output = Ended> + Send>>>,
    waiting: bool,
    diagnostic: Option<TrapText>,
}

impl Program {
    fn trap(&mut self, reason: &str) -> GuestStep {
        let text = if reason.trim().is_empty() {
            "Wasm guest failed without a message"
        } else {
            reason
        };
        self.diagnostic = Some(TrapText::new(&text[..text.floor_char_boundary(64 << 10)]));
        GuestStep::Trapped {
            word: GUEST_TRAPPED,
        }
    }
}

impl InProgramGuest for Program {
    fn step(&mut self, answer: Option<ImportAnswer>, fuel: &mut u64) -> GuestStep {
        let Some(mut run) = self.run.take() else {
            return self.trap("Wasm guest already ended");
        };
        if self.waiting != answer.is_some() {
            return self.trap("expected an answer only on resume");
        }
        *self.port.lock().unwrap() = Port {
            fuel: *fuel,
            answer,
            request: None,
        };
        let mut cx = Context::from_waker(Waker::noop());
        while *fuel > 0 && !run_expired() {
            let polled = run.as_mut().poll(&mut cx);
            if run_expired() {
                break;
            }
            let mut port = self.port.lock().unwrap();
            *fuel = port.fuel;
            match polled {
                Poll::Ready(result) => {
                    drop(port);
                    return match result {
                        Ok(Ok(text)) if text.len() <= OUTPUT => GuestStep::Done {
                            output: text.into_bytes(),
                        },
                        Ok(Ok(_)) => self.trap("oversize run-verb output"),
                        Ok(Err(message)) => self.trap(&message),
                        Err(e) if e.downcast_ref::<Trap>() == Some(&Trap::OutOfFuel) => {
                            GuestStep::OutOfFuel
                        }
                        Err(e) => self.trap(&format!("Wasm component: {e:#}")),
                    };
                }
                Poll::Pending => {
                    if let Some((import, args)) = port.request.take() {
                        self.waiting = true;
                        self.run = Some(run);
                        return GuestStep::Import { import, args };
                    }
                    // A fuel interval elapsed: check the deadline and poll again.
                }
            }
        }
        *fuel = 0;
        GuestStep::OutOfFuel
    }

    fn trap_text(&mut self) -> Option<TrapText> {
        self.diagnostic.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::{Caller, Runner, RunnerBudget};
    use core_pack_api::runner::{
        GuestOrigin, OwnedFenceLoadContext, RunValues, with_fence_load_context, with_run_deadline,
        with_run_values, with_trap_text,
    };
    use core_pack_api::{RunnerInstance, RunnerStart, RunnerStep};
    use std::time::Duration;

    // Encode the small subset of the binary format used by the probes. Only
    // section and body lengths need more than one unsigned LEB128 byte.
    fn sized(dst: &mut Vec<u8>, bytes: &[u8]) {
        let mut n = bytes.len();
        while n >= 128 {
            dst.push(n as u8 | 0x80);
            n >>= 7;
        }
        dst.push(n as u8);
        dst.extend_from_slice(bytes);
    }

    fn section(dst: &mut Vec<u8>, id: u8, contents: &[u8]) {
        dst.push(id);
        sized(dst, contents);
    }

    fn function(module: &mut Vec<u8>, instructions: &[u8]) {
        let mut code = vec![1];
        let mut body = vec![0]; // no locals
        body.extend_from_slice(instructions);
        body.push(0x0b);
        sized(&mut code, &body);
        section(module, 10, &code);
    }

    // The canonical ABI needs memory and realloc before the imported
    // functions can be lowered. Use a separate core module with a page and
    // a four-byte aligned bump pointer starting at 256 (all calls are fresh).
    fn allocator() -> Vec<u8> {
        let mut m = b"\0asm\x01\0\0\0".to_vec();
        section(&mut m, 1, &[1, 0x60, 4, 0x7f, 0x7f, 0x7f, 0x7f, 1, 0x7f]);
        section(&mut m, 3, &[1, 0]);
        section(&mut m, 5, &[1, 0, 1]);
        section(&mut m, 6, &[1, 0x7f, 1, 0x41, 0x80, 2, 0x0b]);
        section(&mut m, 7, b"\x02\x01m\x02\0\x01r\0\0");
        function(
            &mut m,
            &[
                0x23, 0, 0x23, 0, 0x20, 3, 0x6a, // return heap; heap += new_size
                0x41, 3, 0x6a, 0x41, 0x7c, 0x71, 0x24, 0, // round up, global.set
            ],
        );
        m
    }

    // h.m is the shared memory; h.t, h.r, h.n, h.v are the clock, random,
    // names and call. f takes two ptr/length pairs. All probes leave their
    // result<string,string> at 0: tag at 0, string pointer at 4, length at 8.
    fn body(instructions: &[u8]) -> Vec<u8> {
        let mut m = b"\0asm\x01\0\0\0".to_vec();
        let i = 0x7f;
        let mut types = vec![5];
        types.extend([0x60, 0, 1, 0x7e]);
        types.extend([0x60, 2, i, i, 0]);
        types.extend([0x60, 1, i, 0]);
        types.extend([0x60, 5, i, i, i, i, i, 0]);
        types.extend([0x60, 4, i, i, i, i, 1, i]);
        section(&mut m, 1, &types);
        let mut imports = b"\x05\x01h\x01m\x02\0\x01".to_vec();
        for (index, name) in b"trnv".iter().enumerate() {
            imports.extend([1, b'h', 1, *name, 0, index as u8]);
        }
        section(&mut m, 2, &imports);
        section(&mut m, 3, &[1, 4]);
        section(&mut m, 7, b"\x01\x01f\0\x04");
        let mut code = instructions.to_vec();
        code.extend([0x41, 0]); // return the result pointer
        function(&mut m, &code);
        m
    }

    fn component(instructions: &[u8]) -> Vec<u8> {
        let mut c = b"\0asm\x0d\0\x01\0".to_vec();
        let mut types = vec![9, 0x6a, 1, 0x73, 1, 0x73]; // result<string,string>
        types.extend(b"\x40\x02\x04verb\x73\x05input\x73\0\0"); // verb-call and run-verb
        types.extend([0x70, 0x7d, 0x6a, 1, 2, 1, 0x73]); // list<u8>, result
        types.extend([0x70, 0x73, 0x6a, 1, 4, 1, 0x73]); // list<string>, result
        types.extend([0x40, 0, 0, 0x77]); // clock
        types.extend(b"\x40\x01\x06length\x79\0\x03"); // random
        types.extend([0x40, 0, 0, 5]); // names
        section(&mut c, 7, &types);
        let mut imports = vec![4];
        for (name, ty) in [
            ("clock-now-unix-ms", 6),
            ("random-bytes", 7),
            ("verb-names", 8),
            ("verb-call", 1),
        ] {
            imports.push(0);
            sized(&mut imports, name.as_bytes());
            imports.extend([1, ty]);
        }
        section(&mut c, 10, &imports);
        section(&mut c, 1, &allocator());
        section(&mut c, 2, &[1, 0, 0, 0]); // instantiate allocator
        section(&mut c, 6, &[2, 0, 2, 1, 0, 1, b'm', 0, 0, 1, 0, 1, b'r']);
        let mut lower = vec![4, 1, 0, 0, 0]; // clock needs no memory
        let mut host = vec![1, 1, 5, 1, b'm', 2, 0, 1, b't', 0, 1];
        for (index, name) in [(1, b'r'), (2, b'n'), (3, b'v')] {
            lower.extend([1, 0, index, 2, 3, 0, 4, 0]); // lower with memory 0 and realloc 0
            host.extend([1, name, 0, index + 1]);
        }
        section(&mut c, 8, &lower);
        section(&mut c, 2, &host);
        section(&mut c, 1, &body(instructions));
        section(&mut c, 2, &[1, 0, 1, 1, 1, b'h', 0x12, 1]); // instantiate with h
        section(&mut c, 6, &[1, 0, 0, 1, 2, 1, b'f']); // alias f as core function 5
        section(&mut c, 8, &[1, 0, 0, 5, 2, 3, 0, 4, 0, 1]); // lift as type 1
        section(&mut c, 11, b"\x01\0\x08run-verb\x01\x04\0");
        c
    }

    const ECHO: Name = Name::new("demo.echo");
    const CALLER: Caller = Caller([1; 32]);
    const ECHO_INPUT: &[u8] = br#"{"verb":"demo.echo","input":"{\"x\":1}"}"#;
    const ADD_INPUT: &[u8] = br#"{"verb":"demo.add","input":"40"}"#;
    const BUDGET: RunnerBudget = RunnerBudget {
        fuel: 100_000,
        step: Duration::from_secs(10),
        setting: Name::new("proofs.runner_step_budget"),
    };

    fn wasm_runner(forms: Arc<Forms>) -> Runner {
        Runner::new(vec![(
            FENCE_WASM_IN_PROGRAM,
            WasmComponentFence::fence(forms).unwrap(),
        )])
        .unwrap()
    }

    fn start(runner: &mut Runner, code: &[u8], input: &[u8], imports: Vec<Name>) -> RunnerStep {
        let start = RunnerStart::new(
            ContentHash::of(code),
            input.to_vec(),
            FENCE_WASM_IN_PROGRAM,
            imports,
        );
        let ctx = OwnedFenceLoadContext {
            origin: GuestOrigin::Foreign,
            start: start.clone(),
            foreign_fence: None,
            unproven_fence: None,
            unproven_fence_payment_keys: None,
            network: None,
            in_program_proved: false,
        };
        with_fence_load_context(ctx, || {
            runner.start(CALLER, RunnerInstance::new([2; 32]), &start, code, &BUDGET)
        })
    }

    #[track_caller]
    fn trapped(call: impl FnOnce() -> RunnerStep) -> String {
        let (result, text) = with_trap_text(call);
        assert_eq!(
            result,
            RunnerStep::Trapped {
                word: GUEST_TRAPPED
            }
        );
        let message = String::from_utf8(text.unwrap().into_bytes()).unwrap();
        assert!(!message.trim().is_empty());
        message
    }

    #[test]
    fn add_runs_from_both_inputs_but_compiles_only_once() {
        let code = component(&[
            0x20, 2, 0x20, 2, 0x2d, 0, 1, 0x41, 2, 0x6a, 0x3a, 0, 1, // input[1] += 2
            0x41, 0, 0x20, 2, 0x36, 2, 4, // pointer
            0x41, 0, 0x20, 3, 0x36, 2, 8, // length
        ]);
        let fence = Arc::new(WasmComponentFence::new(Arc::default()).unwrap());
        let mut fuel = BUDGET.fuel;
        let mut guest = fence.load(&code, ADD_INPUT, &mut fuel).unwrap();
        assert_eq!(
            guest.step(None, &mut fuel),
            GuestStep::Done {
                output: b"42".to_vec()
            }
        );
        let mut runner = Runner::new(vec![(FENCE_WASM_IN_PROGRAM, fence.clone())]).unwrap();
        let frame =
            postcard::to_allocvec(&(0xffu8, Name::new("demo.add"), b"51".as_slice())).unwrap();
        assert_eq!(
            start(&mut runner, &code, &frame, vec![]),
            RunnerStep::Done {
                output: b"53".to_vec()
            }
        );
        assert_eq!(fence.cache.lock().unwrap().compiled_count, 1);
    }

    // Lower verb-call with run-verb's arguments and forward the result at 0.
    const CALL: &[u8] = &[0x20, 0, 0x20, 1, 0x20, 2, 0x20, 3, 0x41, 0, 0x10, 3];

    mod gate {
        use super::*;
        use crate::program::{fenced_runner_with_forms, install_folder::load_pack_folder};
        use core_base::hex;
        use core_gate::verbs::PinnedSource;
        use core_pack_api::decls::grant::powers;
        use core_pack_api::{ActInput, BodyForm, Declaration, VerbDecl, Version};
        use core_vault::log::log_place;
        use proofs_host::{Build, Vault, done, large_files::filing, refused};
        use serde_json::json;
        use std::fs;

        fn vault() -> Vault {
            let (files, body) = filing();
            let build = Build::default()
                .with_pack(files.clone(), body)
                .opening_with(|opening| {
                    let core = core_gate::tables::core_decl().unwrap();
                    let forms = Forms::of(&core, &[], &[]);
                    opening.ports.runner = fenced_runner_with_forms(Arc::new(forms));
                });
            let mut vault = Vault::open(build);
            vault.install(&files);
            vault
        }

        fn pack(name: Name, verb: Name, module: ContentHash) -> Declaration {
            let mut decl = Declaration::new(name, Version::new(1, 0, 0));
            decl.body = BodyForm::Wasm { module };
            decl.verbs.push(VerbDecl::read(
                verb,
                Name::new("pack.nothing"),
                Name::new("pack.catalogue_listing"),
            ));
            decl
        }

        fn invoke(vault: &mut Vault, verb: Name, args: Vec<u8>) -> core_gate::types::CallAnswer {
            let frame = ActInput {
                args,
                ..ActInput::default()
            };
            vault.owner_frame(verb, frame, log_place())
        }

        #[test]
        fn installed_folder_runs_the_verified_component_on_the_json_wire() {
            let mut vault = vault();
            let dir = vault.machine.folder().join("pack");
            let code = component(&[
                0x41, 0, 0x20, 2, 0x36, 2, 4, // return the input string
                0x41, 0, 0x20, 3, 0x36, 2, 8,
            ]);
            let module = ContentHash::of(&code);
            let sha = ring::digest::digest(&ring::digest::SHA256, &code);
            let manifest = json!({
                "name": "demo", "version": "1.0.0",
                "body": {
                    "form": "wasm", "module": hex::encode(&module.0),
                    "content_hash_sha256": hex::encode(sha.as_ref())
                },
                "verbs": [{"name": ECHO, "input": "demo.value", "output": "demo.value"}],
                "forms": {"demo.value": "u64"}
            });
            fs::create_dir_all(dir.join("body")).unwrap();
            fs::write(dir.join("body/module.wasm"), &code).unwrap();
            let path = dir.join("declaration.json");
            fs::write(&path, manifest.to_string()).unwrap();
            let loaded = load_pack_folder(&dir).unwrap();
            assert_eq!(loaded.decl.body, BodyForm::Wasm { module });
            assert!(
                loaded
                    .uploads
                    .iter()
                    .any(|blob| blob.rel_path == "declaration.json")
            );
            for blob in &loaded.uploads {
                vault.file(&blob.rel_path, &blob.bytes, log_place());
            }
            vault.install(&loaded.decl);
            let forms = Forms::default();
            forms.register_declaration(&loaded.decl);
            let args = forms.args(&ECHO, "42", None).unwrap().unwrap();
            let (output, _) = done(invoke(&mut vault, ECHO, args), &ECHO);
            assert_eq!(forms.output(&ECHO, &output), Some(json!(42)));

            for field in ["content_hash_sha256", "module"] {
                let mut wrong = manifest.clone();
                wrong["body"][field] = json!("0".repeat(64));
                fs::write(&path, wrong.to_string()).unwrap();
                assert!(load_pack_folder(&dir).unwrap_err().contains(field));
            }
        }

        #[test]
        fn only_the_pack_that_asked_for_read_can_import_the_catalogue() {
            // Call pack.list_catalogue with run-verb's JSON argument. Forward
            // the result tag too, so a denied import refuses the outer call.
            let target = b"pack.list_catalogue";
            let mut program = Vec::new();
            for (offset, byte) in target.iter().enumerate() {
                program.extend([0x41, 16, 0x41, byte | 0x80, 0, 0x3a, 0, offset as u8]);
            }
            program.extend([0x41, 16, 0x41, target.len() as u8]);
            program.extend_from_slice(&CALL[4..]);
            let code = component(&program);
            let module = ContentHash::of(&code);
            let mut vault = vault();
            vault.file("list.wasm", &code, log_place());
            const LIST: Name = Name::new("demo.list");
            const DENIED: Name = Name::new("other.list");
            let mut granted = pack(Name::new("demo"), LIST, module);
            granted.grant_asked.powers.insert(powers::READ);
            vault.install(&granted);
            vault.install(&pack(Name::new("other"), DENIED, module));

            let core = core_gate::tables::core_decl().unwrap();
            let forms = Forms::of(&core, &[granted], &[]);
            let args = forms.args(&LIST, "null", None).unwrap().unwrap();
            let (output, _) = done(invoke(&mut vault, LIST, args), &LIST);
            let catalogue = forms.output(&LIST, &output).unwrap();
            assert!(
                catalogue["packs"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|p| p["name"] == "demo")
            );
            let refusal = refused(invoke(&mut vault, DENIED, b"null".to_vec()));
            assert_eq!(refusal.word, GUEST_TRAPPED);
            assert!(refusal.why.contains("verb not imported"), "{refusal}");
        }

        #[test]
        fn another_component_cannot_supply_a_missing_pin() {
            let mut vault = vault();
            let module = ContentHash::of(&component(&[]));
            let (_, other) = vault.file("module.wasm", &component(&[0]), log_place());
            vault.install(&pack(Name::new("demo"), ECHO, module));
            let missing = refused(invoke(&mut vault, ECHO, b"null".to_vec()));
            assert_eq!(missing.word, core_pack::words::FILE_BYTES_MISSING);

            // Even if a fetch returned the other component under the requested
            // key, the Gate cannot obtain a source to stage for the runner.
            let fetched = PinnedSource::load(module, |_| Ok(vault.file_bytes(&other)));
            assert!(matches!(fetched, Err(r) if r.word == core_pack::words::FILE_BYTES_NOT_PINNED));
        }
    }

    // The Runner owns the waiting instance and is the only route back in.
    mod runner {
        use super::*;
        use core_pack_api::runner::{ANSWER_WITHHELD, IMPORT_HELD};
        use core_pack_api::{Declaration, FormWalker, VerbDecl, Version};

        #[derive(serde::Serialize, serde::Deserialize)]
        struct Point {
            x: u8,
        }

        fn typed_runner() -> Runner {
            const POINT: Name = Name::new("demo.point");
            let mut pack = Declaration::new(Name::new("demo"), Version::new(1, 0, 0));
            pack.verbs.push(VerbDecl::read(ECHO, POINT, POINT));
            wasm_runner(Arc::new(Forms::of(
                &pack,
                &[],
                &[|w| w.form::<Point>(POINT)],
            )))
        }

        #[test]
        fn verb_call_suspends_with_postcard_and_transforms_the_answer() {
            let mut program = CALL.to_vec();
            program.extend([
                0x41, 4, 0x28, 2, 0, 0x41, 4, 0x28, 2, 0, // result pointer twice
                0x2d, 0, 5, 0x41, 1, 0x6a, 0x3a, 0, 5, // increment x in {"x":4}
            ]);
            let mut runner = typed_runner();
            let step = start(&mut runner, &component(&program), ECHO_INPUT, vec![ECHO]);
            let RunnerStep::Import {
                ref import,
                ref args,
                ..
            } = step
            else {
                panic!("{step:?}")
            };
            assert_eq!(import, &ECHO);
            assert_eq!(proofs_host::decode::<Point>(args).x, 1);
            let output = postcard::to_allocvec(&Point { x: 4 }).unwrap();
            let resume = step.resume_with(ImportAnswer::Answered { output }).unwrap();
            assert_eq!(
                runner.resume(CALLER, &resume, &BUDGET),
                RunnerStep::Done {
                    output: br#"{"x":5}"#.to_vec()
                }
            );
            assert_eq!(runner.waiting(), 0);
        }

        #[test]
        fn a_registered_form_mismatch_never_falls_back_to_raw_bytes() {
            let mut runner = typed_runner();
            let code = component(CALL);
            let wrong = br#"{"verb":"demo.echo","input":"{}"}"#;
            trapped(|| start(&mut runner, &code, wrong, vec![ECHO]));
            let step = start(&mut runner, &code, ECHO_INPUT, vec![ECHO]);
            let resume = step
                .resume_with(ImportAnswer::Answered { output: vec![] })
                .unwrap();
            let why = trapped(|| runner.resume(CALLER, &resume, &BUDGET));
            assert!(why.contains("wrong output form"));
        }

        #[test]
        fn guest_can_catch_refusals_holds_and_missing_answers() {
            let mut program = CALL.to_vec();
            program.extend([
                0x41, 0, 0x2d, 0, 0, 0x45, 0x04, 0x40, 0, 0x0b, // trap unless Err
                0x41, 0, 0x41, 0, 0x3a, 0, 0, // return the message as Ok
            ]);
            let code = component(&program);
            let mut runner = wasm_runner(Arc::default());
            for (answer, message) in [
                (
                    ImportAnswer::Refused {
                        word: Name::new("grant.denied"),
                    },
                    "grant.denied: grant.denied",
                ),
                (ImportAnswer::held(), IMPORT_HELD.as_str()),
                (
                    ImportAnswer::DoneNotAtHand {
                        word: ANSWER_WITHHELD,
                    },
                    ANSWER_WITHHELD.as_str(),
                ),
            ] {
                let step = start(&mut runner, &code, ECHO_INPUT, vec![ECHO]);
                assert!(matches!(&step, RunnerStep::Import { args, .. } if args == br#"{"x":1}"#));
                let resume = step.resume_with(answer).unwrap();
                assert_eq!(
                    runner.resume(CALLER, &resume, &BUDGET),
                    RunnerStep::Done {
                        output: message.as_bytes().to_vec()
                    }
                );
            }
        }
    }

    #[test]
    fn every_suspension_settles_fuel_and_only_resume_renews_it() {
        let fence = WasmComponentFence::new(Arc::default()).unwrap();
        let code = component(&[CALL, CALL].concat());
        let start = RunnerStart::new(
            ContentHash::of(&code),
            ECHO_INPUT.to_vec(),
            FENCE_WASM_IN_PROGRAM,
            vec![ECHO],
        );
        let ctx = FenceLoadContext::new(GuestOrigin::Foreign, &start);
        let mut fuel = BUDGET.fuel;
        let mut guest = fence
            .load_with_context(&ctx, &code, ECHO_INPUT, &mut fuel)
            .unwrap();
        let import = GuestStep::Import {
            import: ECHO,
            args: br#"{"x":1}"#.to_vec(),
        };
        assert_eq!(guest.step(None, &mut fuel), import);
        assert!((1..BUDGET.fuel).contains(&fuel));
        let answer = ImportAnswer::Answered {
            output: b"true".to_vec(),
        };
        fuel = 500;
        assert_eq!(guest.step(Some(answer.clone()), &mut fuel), import);
        assert!((1..500).contains(&fuel));
        assert_eq!(
            guest.step(Some(answer), &mut fuel),
            GuestStep::Done {
                output: b"true".to_vec()
            }
        );
    }

    // All fields in this probe are eight printable bytes, so the component
    // can return them as one UTF-8 string without a formatting library.
    #[test]
    fn clock_random_stream_and_declared_names_replay_exactly() {
        let mut program = vec![
            0x41, 16, 0x10, 0, 0x37, 3, 0, // clock to 16
            0x41, 8, 0x41, 0, 0x10, 1, // random(8) into result at 0
            0x41, 24, 0x41, 4, 0x28, 2, 0, 0x29, 0, 0, 0x37, 3, 0, // bytes to 24
            0x41, 0, 0x10, 2, // names into result at 0
            0x41, 8, 0x28, 2, 0, 0x41, 2, 0x47, 0x04, 0x40, 0, 0x0b, // exactly two names
        ];
        for offset in [0, 8] {
            program.extend([
                0x41,
                4,
                0x28,
                2,
                0,
                0x28,
                2,
                offset + 4, // string length
                0x41,
                8,
                0x47,
                0x04,
                0x40,
                0,
                0x0b, // must be eight
                0x41,
                32 + offset,
                0x41,
                4,
                0x28,
                2,
                0,
                0x28,
                2,
                offset, // destination, pointer
                0x29,
                0,
                0,
                0x37,
                3,
                0, // copy name
            ]);
        }
        program.extend([0x41, 4, 0x41, 16, 0x36, 2, 0, 0x41, 8, 0x41, 32, 0x36, 2, 0]);
        let code = component(&program);
        let mut runner = wasm_runner(Arc::default());
        let mut seed = [0; 32];
        seed[..8].copy_from_slice(&36275u64.to_le_bytes());
        let values = RunValues {
            unix_ms: u64::from_le_bytes(*b"fixed-ms"),
            seed,
        };
        for _ in 0..2 {
            let step = with_run_values(values, || {
                start(
                    &mut runner,
                    &code,
                    ADD_INPUT,
                    vec![Name::new("demo.sub"), Name::new("demo.add")],
                )
            });
            let RunnerStep::Done { output } = step else {
                panic!("{step:?}")
            };
            assert_eq!(&output[..8], b"fixed-ms");
            assert_eq!(&output[8..16], b"hhJ4T@FJ");
            assert_eq!(&output[16..], b"demo.adddemo.sub");
        }
    }

    #[test]
    fn excessive_random_request_returns_an_error_to_the_component() {
        let code = component(&[0x41, 0x81, 0x80, 4, 0x41, 0, 0x10, 1]); // random(65537)
        let why = trapped(|| start(&mut wasm_runner(Arc::default()), &code, ADD_INPUT, vec![]));
        assert_eq!(why, "too many random bytes");
    }

    #[test]
    fn even_an_empty_wasi_interface_fails_before_the_guest_runs() {
        let mut code = component(&[0]); // unreachable if entered
        section(&mut code, 7, &[1, 0x42, 0]); // empty instance type 9
        section(
            &mut code,
            10,
            b"\x01\0\x1bwasi:filesystem/types@0.2.0\x05\x09",
        );
        let why = trapped(|| start(&mut wasm_runner(Arc::default()), &code, ADD_INPUT, vec![]));
        assert!(why.contains("wasi:filesystem/types"), "{why}");
    }

    #[test]
    fn bad_components_and_bad_requests_trap_with_a_diagnostic() {
        let mut runner = wasm_runner(Arc::default());
        for code in [b"".as_slice(), b"not wasm", b"\0asm\x0d\0\x01\0\xff"] {
            trapped(|| start(&mut runner, code, ADD_INPUT, vec![]));
        }
        let mut huge = component(&[]);
        huge.resize(COMPONENT + 1, 0);
        assert!(trapped(|| start(&mut runner, &huge, ADD_INPUT, vec![])).contains("oversize"));
        let code = component(&[]);
        for input in [
            b"\xff".as_slice(),
            br#"{"verb":"demo.add"}"#,
            br#"{"verb":"BAD","input":"40"}"#,
        ] {
            trapped(|| start(&mut runner, &code, input, vec![]));
        }
    }

    #[test]
    fn spinning_spends_the_step_budget() {
        let code = component(&[3, 0x40, 0x0c, 0, 0x0b]); // loop { br 0 }
        let result = start(&mut wasm_runner(Arc::default()), &code, ADD_INPUT, vec![]);
        assert_eq!(
            result,
            RunnerStep::OutOfBudget {
                setting: BUDGET.setting
            }
        );
    }

    #[test]
    fn bulk_memory_fill_yields_to_a_mid_run_deadline() {
        // Wasmtime 48 charges fuel per byte. A single fill exceeds LOOK_EVERY,
        // so the async fuel yield must let step observe a live deadline expiring.
        let code = component(&[
            0x41, 0xff, 3, 0x40, 0, 0x1a, // grow by 511 pages to 32 MiB
            0x03, 0x40, // loop
            0x41, 0, 0x41, 1, // destination and value
            0x41, 0x80, 0x80, 0x80, 0x10, // 32 MiB
            0xfc, 0x0b, 0, // memory.fill
            0x0c, 0, 0x0b, // br 0; end
        ]);
        let fence = WasmComponentFence::fence(Arc::default()).unwrap();
        let mut fuel = u64::MAX;
        let mut guest = fence.load(&code, ADD_INPUT, &mut fuel).unwrap();
        let began = std::time::Instant::now();
        with_run_deadline(75, || {
            assert!(!run_expired());
            assert_eq!(guest.step(None, &mut fuel), GuestStep::OutOfFuel);
            assert!(run_expired());
        });
        let elapsed = began.elapsed();
        assert!(elapsed < Duration::from_millis(500), "took {elapsed:?}");
    }

    #[test]
    fn an_expired_deadline_stops_a_guest_with_fuel_left() {
        let fence = WasmComponentFence::fence(Arc::default()).unwrap();
        let mut fuel = u64::MAX;
        let mut guest = fence.load(&component(&[]), ADD_INPUT, &mut fuel).unwrap();
        assert_eq!(
            with_run_deadline(0, || guest.step(None, &mut fuel)),
            GuestStep::OutOfFuel
        );
    }

    #[test]
    fn growing_one_page_beyond_the_limit_traps_even_if_the_guest_ignores_failure() {
        let code = component(&[0x41, 0x80, 4, 0x40, 0, 0x1a]); // one page + 512 pages
        let why = trapped(|| start(&mut wasm_runner(Arc::default()), &code, ADD_INPUT, vec![]));
        assert!(why.contains("memory"), "{why}");
    }

    #[test]
    fn an_undeclared_verb_never_suspends() {
        let mut runner = wasm_runner(Arc::default());
        let why = trapped(|| {
            start(
                &mut runner,
                &component(CALL),
                ECHO_INPUT,
                vec![Name::new("demo.add")],
            )
        });
        assert_eq!(why, "verb not imported");
        assert_eq!(runner.waiting(), 0);
    }

    #[test]
    fn verb_call_cannot_send_more_than_one_message() {
        let code = component(&[
            0x41, 16, 0x40, 0, 0x1a, // grow to 17 pages
            0x20, 0, 0x20, 1, 0x41, 0, 0x41, 0x81, 0x80, 0xc0, 0, // input: 1 MiB + 1
            0x41, 0, 0x10, 3,
        ]);
        let why = trapped(|| {
            start(
                &mut wasm_runner(Arc::default()),
                &code,
                ECHO_INPUT,
                vec![ECHO],
            )
        });
        assert_eq!(why, "oversize verb-call input");
    }

    #[test]
    fn run_verb_cannot_return_more_than_the_output_limit() {
        let code = component(&[
            0x41, 0x80, 3, 0x40, 0, 0x1a, // grow to 385 pages
            0x41, 4, 0x41, 16, 0x36, 2, 0, // pointer 16
            0x41, 8, 0x41, 0x81, 0x80, 0x80, 12, 0x36, 2, 0, // length 24 MiB + 1
        ]);
        let why = trapped(|| start(&mut wasm_runner(Arc::default()), &code, ADD_INPUT, vec![]));
        assert_eq!(why, "oversize run-verb output");
    }
}
