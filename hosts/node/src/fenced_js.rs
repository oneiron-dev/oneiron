//! A code-mode step runs to completion inside the pinned QuickJS component. Only the
//! compiled code and typed links are shared: no Store, heap or host state survives.

use crate::fenced_code::GUEST_TRAPPED;
use crate::runner::{GuestStep, InProgramFence, InProgramGuest};
use core_base::register::Name;
use core_pack_api::ImportAnswer;
use rustls::crypto::ring::cipher_suite::TLS13_AES_128_GCM_SHA256;
use std::sync::OnceLock;
use wasmtime::component::{Component, HasSelf, Linker};
use wasmtime::{Config, Engine, Store, StoreLimits, StoreLimitsBuilder};

wasmtime::component::bindgen!({
    path: "../../components/code-run-quickjs/artifacts/code-run.wit",
    world: "guest",
});

const COMPONENT: &[u8] =
    include_bytes!("../../../components/code-run-quickjs/artifacts/quickjs-first-party.wasm");
const SHA256: &str = "bd478738c6c071bdefc7c75db0ea921d026defa61eb2b4180819998b45d138fa";
const STEP_FUEL: u64 = 200_000_000;
const MESSAGE: usize = 1 << 20;
// QuickJS tracks 24 MiB itself; allow room for the interpreter and canonical ABI.
const MEMORY: usize = 32 << 20;
const OUTPUT: usize = 24 << 20;

pub(crate) struct FencedJavaScript;

/// A component admitted only after the pin, typed links and real JS probe agree.
pub struct QuickJs(GuestPre<Step>);

impl QuickJs {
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
        let fence = Self(GuestPre::new(linker.instantiate_pre(&component)?)?);
        let mut fuel = STEP_FUEL;
        let probe = "const inc = x => x + 1n; finish(String(inc(await Promise.resolve(41n))))";
        wasmtime::ensure!(
            fence.run(serde_json::json!([probe, ""]).to_string(), &mut fuel)? == b"42",
            "QuickJS probe failed"
        );
        Ok(fence)
    }

    fn run(&self, request: String, fuel: &mut u64) -> wasmtime::Result<Vec<u8>> {
        let mut store = Store::new(self.0.engine(), Step::new(request));
        store.limiter(|step| &mut step.limits);
        let budget = (*fuel).min(STEP_FUEL);
        store.set_fuel(budget)?;
        let result = self
            .0
            .instantiate(&mut store)
            .and_then(|guest| guest.call_run_step(&mut store, RUN));
        *fuel -= budget - store.get_fuel()?;
        let step = result?.map_err(wasmtime::Error::msg)?;
        wasmtime::ensure!(step.proposals.is_empty(), "unexpected guest proposals");
        Ok(store.into_data().output)
    }
}

// run-step's own script limit is one message. Pass code and input as separate
// data to this fixed loader, not as literals which could overflow that limit.
// The sole SDK entry consumes the request once, before any user code executes.
const RUN: &str = r#"
    const [source, data] = await runnerStart();
    const AsyncFunction = (async () => {}).constructor;
    await new AsyncFunction("const input = arguments[0];\n" + source)(data);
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

impl InProgramFence for FencedJavaScript {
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
        Ok(Box::new(Program { fence, request }))
    }
}

struct Program {
    fence: &'static QuickJs,
    request: String,
}

impl InProgramGuest for Program {
    fn step(&mut self, _answer: Option<ImportAnswer>, fuel: &mut u64) -> GuestStep {
        match self.fence.run(std::mem::take(&mut self.request), fuel) {
            Ok(output) => GuestStep::Done { output },
            Err(e) if e.downcast_ref::<wasmtime::Trap>() == Some(&wasmtime::Trap::OutOfFuel) => {
                GuestStep::OutOfFuel
            }
            Err(_) => GuestStep::Trapped {
                word: GUEST_TRAPPED,
            },
        }
    }
}

struct Step {
    request: Option<String>,
    limits: StoreLimits,
    seed: u64,
    output: Vec<u8>,
    finished: bool,
}

impl Step {
    fn new(request: String) -> Self {
        Self {
            request: Some(request),
            limits: StoreLimitsBuilder::new()
                .memory_size(MEMORY)
                .trap_on_grow_failure(true)
                .build(),
            seed: 0x4f6e_6569_726f_6e31,
            output: Vec::new(),
            finished: false,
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
        Ok(vec!["runnerStart".into()])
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
        if name != "runnerStart" {
            return denied();
        }
        self.request.take().ok_or_else(|| "denied".into())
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
