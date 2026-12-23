//! One QuickJS component instance per guest. Its Wasmtime future suspends on a
//! verb import, and now and then for a look at the run's deadline; dropping it
//! drops the suspended stack and Store together.

mod model_view;

pub use model_view::Project;

use crate::code_mode_help;
use crate::fenced_code::GUEST_TRAPPED;
use crate::forms::{DOOR_FRAME, Forms};
use crate::runner::{GuestStep, InProgramFence, InProgramGuest};
use core_base::register::Name;
use core_pack_api::ImportAnswer;
use core_pack_api::runner::{HELP, IMPORT_HELD, TrapText, run_expired};
use model_view::{Call, View};
use rustls::crypto::ring::cipher_suite::TLS13_AES_128_GCM_SHA256;
use serde_json::{Value, json};
use std::future::poll_fn;
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{Context, Poll, Waker};
use wasmtime::component::{Component, HasSelf, Linker};
use wasmtime::{Config, Engine, Store, StoreContextMut, StoreLimits, StoreLimitsBuilder};

wasmtime::component::bindgen!({
    path: "../../components/code-run-quickjs/artifacts/code-run.wit",
    world: "guest",
    exports: { default: async },
});

const COMPONENT: &[u8] =
    include_bytes!("../../../components/code-run-quickjs/artifacts/quickjs-first-party.wasm");
const SHA256: &str = "bd478738c6c071bdefc7c75db0ea921d026defa61eb2b4180819998b45d138fa";
/// The fuel a program burns between two looks at the run's deadline: some milliseconds of work.
const LOOK_EVERY: u64 = 10_000_000;
const MESSAGE: usize = 1 << 20;
// QuickJS tracks 24 MiB itself; allow room for the interpreter and canonical ABI.
const MEMORY: usize = 32 << 20;
const OUTPUT: usize = 24 << 20;
/// The component heads the text of an uncaught error with a line of its own: this, then a position.
const SAID: &str = "oneiron-guest-error/1 ";

/// The fence of [`QuickJs::fence`].
struct Projecting {
    forms: Arc<Forms>,
    project: Arc<Project>,
}

/// A component admitted only after the pin, typed links and real JS probe agree.
pub struct QuickJs(GuestPre<Step>);

impl QuickJs {
    /// The JavaScript fence over the host's `forms`. `project` writes the answers
    /// of the calls that ask for the model view; no other call reaches it.
    pub fn fence(forms: Arc<Forms>, project: Arc<Project>) -> Arc<dyn InProgramFence> {
        Arc::new(Projecting { forms, project })
    }

    /// The expected digest belongs to the host, never to the supplied bytes.
    pub fn from_component(bytes: &[u8]) -> wasmtime::Result<Self> {
        // Use the host's existing ring SHA-256 provider, without opening a connection.
        let suite = TLS13_AES_128_GCM_SHA256.tls13().expect("TLS 1.3 suite");
        let digest = suite.common.hash_provider.hash(bytes);
        wasmtime::ensure!(
            core_base::hex::encode(digest.as_ref()) == SHA256,
            "wrong QuickJS pin"
        );

        let mut config = Config::new();
        config
            .consume_fuel(true)
            .wasm_component_model(true)
            .cranelift_opt_level(wasmtime::OptLevel::None);
        let engine = Engine::new(&config)?;
        let component = Component::from_binary(&engine, bytes)?;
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
        let request = json!([probe, ""]).to_string();
        // Not cut by the deadline of the run that happens to be the first: its answer stands for all.
        let mut guest = fence.program(request, Arc::default(), Arc::new(|_, _| None), None);
        wasmtime::ensure!(
            matches!(guest.step(None, &mut fuel), GuestStep::Done { output } if output == b"42"),
            "QuickJS probe failed"
        );
        Ok(fence)
    }

    /// A program that suspends for a look at the run's deadline each `look_every` units of fuel.
    fn program(
        &self,
        request: String,
        forms: Arc<Forms>,
        project: Arc<Project>,
        look_every: Option<u64>,
    ) -> Program {
        let port = Arc::default();
        let step = Step::new(request, forms, project, Arc::clone(&port));
        Program {
            port,
            run: Box::pin(Self::run(self.0.clone(), step, look_every)),
            said: None,
        }
    }

    async fn run(pre: GuestPre<Step>, step: Step, look_every: Option<u64>) -> Ended {
        let budget = step.port.lock().unwrap().fuel;
        let mut store = Store::new(pre.engine(), step);
        store.limiter(|step| &mut step.limits);
        store.set_fuel(budget)?;
        store.fuel_async_yield_interval(look_every)?;
        let result = async {
            let guest = pre.instantiate_async(&mut store).await?;
            guest.call_run_step(&mut store, RUN).await
        }
        .await;
        store.data().port.lock().unwrap().fuel = store.get_fuel()?;
        let step = match result? {
            Ok(step) => step,
            // RUN finished with the whole text of the error before it threw on.
            Err(_) if store.data().said => {
                let said = String::from_utf8_lossy(&store.data().output);
                return Ok(Err(TrapText::new(&said)));
            }
            Err(said) => return Ok(Err(uncaught(&said))),
        };
        wasmtime::ensure!(step.proposals.is_empty(), "unexpected guest proposals");
        Ok(Ok(store.into_data().output))
    }
}

/// How a program ended: with its output, or on an uncaught error with what that said. The outer
/// error is the fence's own (its fuel, its stack, its memory), which has no word of the program's.
type Ended = wasmtime::Result<Result<Vec<u8>, TrapText>>;

fn uncaught(said: &str) -> TrapText {
    let headed = said
        .strip_prefix(SAID)
        .and_then(|rest| rest.split_once('\n'));
    TrapText::new(headed.map_or(said, |(_, text)| text))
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
const RUN: &str = r#"
    const [source, data] = await runnerStart();
    globalThis.Denied = class Denied extends Error {
        constructor(word, message) {
            super(message);
            this.name = "Denied";
            this.word = word;
        }
    };
    globalThis.Held = class Held extends Error {
        constructor(word, message) {
            super(message);
            this.name = "Held";
            this.word = word;
        }
    };
    {
        let held = null;
        globalThis.__callVerb = async (verb, input, view) => {
            const call = view === "model" ? [verb, input, view] : [verb, input];
            const [word, value, hold] = await runnerCall(call);
            if (hold === true) throw (held = new Held(word, value));
            if (word !== null) throw new Denied(word, value);
            return value;
        };
        const said = (e) => {
            const word = e instanceof Denied && !e.message.includes(e.word);
            return word ? `${e.name}: ${e.word}: ${e.message}` : String(e);
        };
        const AsyncFunction = (async () => {}).constructor;
        try {
            await new AsyncFunction("const input = arguments[0];\n" + source)(data);
        } catch (e) {
            if (held !== null && e === held) {
                await runnerHeld();
                throw e;
            }
            let told = false;
            try {
                finish(said(e));
                await runnerSaid();
                told = true;
            } catch {}
            throw told ? "told" : e;
        }
    }
"#;

fn request(code: &[u8], input: &[u8]) -> anyhow::Result<String> {
    anyhow::ensure!(
        code.len() <= MESSAGE && input.len() <= MESSAGE,
        "oversize JS step"
    );
    Ok(serde_json::to_string(&(
        std::str::from_utf8(code)?,
        std::str::from_utf8(input)?,
    ))?)
}

impl InProgramFence for Projecting {
    fn load(
        &self,
        code: &[u8],
        input: &[u8],
        _fuel: &mut u64,
    ) -> Result<Box<dyn InProgramGuest>, Name> {
        let request = request(code, input).map_err(|_| GUEST_TRAPPED)?;
        // Only a JS start pays compilation, never a Python step or host startup.
        static READY: OnceLock<Option<QuickJs>> = OnceLock::new();
        let fence = READY
            .get_or_init(|| QuickJs::from_component(COMPONENT).ok())
            .as_ref()
            .ok_or(crate::child::FENCE_NOT_PROVED)?;
        let (forms, project) = (self.forms.clone(), self.project.clone());
        Ok(Box::new(fence.program(
            request,
            forms,
            project,
            Some(LOOK_EVERY),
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
    run: Pin<Box<dyn Future<Output = Ended> + Send>>,
    /// What the program's uncaught error said, until the runner asks.
    said: Option<TrapText>,
}

impl InProgramGuest for Program {
    fn step(&mut self, answer: Option<ImportAnswer>, fuel: &mut u64) -> GuestStep {
        *self.port.lock().unwrap() = Port {
            fuel: *fuel,
            answer,
            ..Port::default()
        };
        // A program that waits on its import goes on with the caller's resume alone. One suspended for a look
        // goes on at once, or, its run's time over, never: the runner drops it.
        let result = loop {
            let polled = self
                .run
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()));
            if polled.is_ready() || self.port.lock().unwrap().waits || run_expired() {
                break polled;
            }
        };
        let mut port = self.port.lock().unwrap();
        *fuel = port.fuel;
        let trapped = GuestStep::Trapped {
            word: GUEST_TRAPPED,
        };
        match result {
            Poll::Ready(Ok(Ok(output))) => GuestStep::Done { output },
            // Ended on the hold the host gave it (runnerHeld), else on its own error.
            Poll::Ready(Ok(Err(said))) => port.import.take().unwrap_or_else(|| {
                self.said = Some(said);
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
    let port = &store.data().port;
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
    seed: u64,
    output: Vec<u8>,
    finished: bool,
    /// The host has handed this guest a hold: only then may it end on one.
    held: bool,
    /// The output is what the program's uncaught error said, should the guest end on one.
    said: bool,
}

impl Step {
    fn new(
        request: String,
        forms: Arc<Forms>,
        project: Arc<Project>,
        port: Arc<Mutex<Port>>,
    ) -> Self {
        Self {
            request: Some(request),
            forms,
            project,
            port,
            limits: StoreLimitsBuilder::new()
                .memory_size(MEMORY)
                .trap_on_grow_failure(true)
                .build(),
            seed: 0x4f6e_6569_726f_6e31,
            output: Vec::new(),
            finished: false,
            held: false,
            said: false,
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
        1_700_000_000_000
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
        Ok(vec![
            "runnerStart".into(),
            "runnerCall".into(),
            "runnerHeld".into(),
            "runnerSaid".into(),
        ])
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
