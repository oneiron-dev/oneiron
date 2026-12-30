//! A small test caller of the core's runner port, as `pack-app-runtime`'s tests have one: the pack `caller` stages
//! the guest program it is handed, STARTs it through the Gate's runner with no filler named, behind
//! `runner::FENCE_IN_PROGRAM`, answers each import itself and RESUMEs until the guest ends. Its answer is what the
//! guest ended in, with every import it was asked. It writes no row.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::declaration::ContentHash;
use core_pack_api::rows::store::View;
use core_pack_api::runner::{self, GuestOrigin, ImportAnswer, RunnerStart, RunnerStep};
use pack_sandbox_runner::forms::Manifest;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, PortCall, Undo, VerbDecl, Version};
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("caller");
pub const RUN: Name = Name::new("caller.run");
/// The same run, its answer KEPT by the Gate for a repeat: the scan's positive control (the answer's row holds the
/// guest's output).
pub const RUN_KEPT: Name = Name::new("caller.run_kept");
/// Runs a guest with explicit origin and host readiness status, returning the recorded manifest.
pub const RUN_ORIGIN: Name = Name::new("caller.run_origin");
/// The import the caller answers: `echo:` followed by the arguments.
pub const ECHO: Name = Name::new("caller.import.echo");
/// An import the caller refuses with [`REFUSED`] when a START names it.
pub const OTHER: Name = Name::new("caller.import.other");
/// The caller's own word for [`OTHER`].
pub const REFUSED: Name = Name::new("caller.refused");
const EFFECT: Name = Name::new("caller.rows");
const FORM: Name = Name::new("caller.form.any");
const UNREADABLE: Name = Name::new("caller.unreadable");

/// `caller.run`: the guest's program bytes, its input and the imports the START names.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Run {
    pub program: Vec<u8>,
    pub input: Vec<u8>,
    pub imports: Vec<Name>,
}

/// What the guest ended in, and the imports it asked (name, arguments), in order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ran {
    pub ended: RunnerStep,
    pub asked: Vec<(Name, Vec<u8>, u32)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunOrigin {
    pub program: Vec<u8>,
    pub input: Vec<u8>,
    pub imports: Vec<Name>,
    pub origin: Option<GuestOrigin>,
    pub proved: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RanWithManifest {
    pub ended: RunnerStep,
    pub asked: Vec<(Name, Vec<u8>, u32)>,
    pub manifest: Option<Manifest>,
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: EFFECT, guarded: false }];
    let mut run = VerbDecl::write(RUN, FORM, FORM, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT])
        .calling(runner::PORT, runner::START)
        .calling(runner::PORT, runner::RESUME)
        .calling(runner::PORT, runner::DROP);
    let kept = VerbDecl { name: RUN_KEPT, ..run.clone() };
    run.answer_not_kept = true;
    let origin = VerbDecl { name: RUN_ORIGIN, ..run.clone() };
    d.verbs = vec![run, kept, origin];
    d.words.error_words = vec![UNREADABLE, REFUSED];
    d
}

pub struct Caller(Declaration);

pub fn body() -> Caller {
    Caller(declaration())
}

fn step(core: &dyn CoreCalls, operation: Name, bytes: Vec<u8>) -> Result<RunnerStep, Refusal> {
    let answer = core.call_port(&PortCall::new(runner::PORT, operation), &bytes, None).answered()?;
    RunnerStep::read(&answer).ok_or_else(|| Refusal::new(UNREADABLE, "the runner's answer does not read as a step"))
}

impl CompiledBody for Caller {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(UNREADABLE, format!("the request of {name} does not read"));
        let args = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        if name == &RUN_ORIGIN {
            let run: RunOrigin = postcard::from_bytes(&args).map_err(|_| unreadable())?;
            let guest = ContentHash(core.stage_blob(&run.program)?.0);
            let start = RunnerStart::new(guest, run.input, runner::FENCE_IN_PROGRAM, run.imports);
            let start_bytes = start.encode();
            let (started, manifest) = pack_sandbox_runner::with_manifest(|| {
                runner::with_in_program_proved(run.proved, || match run.origin {
                    Some(origin) => runner::with_guest_origin(origin, || {
                        step(core, runner::START, start_bytes.clone())
                    }),
                    None => step(core, runner::START, start_bytes.clone()),
                })
            });
            let mut now = started?;
            let mut asked = Vec::new();
            while let RunnerStep::Import { import, args, step: number, .. } = &now {
                asked.push((import.clone(), args.clone(), *number));
                let answer = if import == &ECHO {
                    ImportAnswer::Answered { output: [b"echo:".as_slice(), args].concat() }
                } else {
                    ImportAnswer::Refused { word: REFUSED }
                };
                let resume = now.resume_with(answer).expect("an import step");
                now = step(core, runner::RESUME, runner::RunnerResume::encode(&resume))?;
            }
            return Ok(Answer {
                output: postcard::to_allocvec(&RanWithManifest { ended: now, asked, manifest })
                    .expect("plain data"),
                ..Answer::default()
            });
        }
        let run: Run = postcard::from_bytes(&args).map_err(|_| unreadable())?;
        let guest = ContentHash(core.stage_blob(&run.program)?.0);
        let start = RunnerStart::new(guest, run.input, runner::FENCE_IN_PROGRAM, run.imports);
        let mut now = step(core, runner::START, start.encode())?;
        let mut asked = Vec::new();
        while let RunnerStep::Import { import, args, step: number, .. } = &now {
            asked.push((import.clone(), args.clone(), *number));
            let answer = if import == &ECHO { ImportAnswer::Answered { output: [b"echo:".as_slice(), args].concat() } } else { ImportAnswer::Refused { word: REFUSED } };
            let resume = now.resume_with(answer).expect("an import step");
            now = step(core, runner::RESUME, runner::RunnerResume::encode(&resume))?;
        }
        Ok(Answer { output: postcard::to_allocvec(&Ran { ended: now, asked }).expect("plain data"), ..Answer::default() })
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(UNREADABLE, format!("no hook {hook}")))
    }
}
