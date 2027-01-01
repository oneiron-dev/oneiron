//! Use the same real runner for kept and ephemeral answers.
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::declaration::ContentHash;
use core_pack_api::rows::store::View;
use core_pack_api::runner::{self, GuestOrigin, ImportAnswer, RunnerStart, RunnerStep};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration,
    EffectDecl, HookOutcome, HookPoint, Pin, PortCall, Undo, VerbDecl, Version,
};
use pack_sandbox_runner::forms::Manifest;
use serde::{Deserialize, Serialize};

pub const RUN: Name = Name::new("caller.run");
pub const RUN_KEPT: Name = Name::new("caller.run_kept");
pub const ECHO: Name = Name::new("caller.import.echo");
const EFFECT: Name = Name::new("caller.rows");
const FORM: Name = Name::new("caller.form.any");

#[derive(Serialize, Deserialize)]
pub struct Run {
    pub program: Vec<u8>,
    pub input: Vec<u8>,
    pub origin: Option<GuestOrigin>,
    pub proved: bool,
}

#[derive(Serialize, Deserialize)]
pub struct Ran {
    pub ended: RunnerStep,
    pub asked: Vec<(Name, Vec<u8>, u32)>,
    pub manifest: Option<Manifest>,
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(Name::new("caller"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: EFFECT, guarded: false }];
    let mut run = VerbDecl::write(RUN, FORM, FORM, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT])
        .calling(runner::PORT, runner::START)
        .calling(runner::PORT, runner::RESUME);
    let kept = VerbDecl { name: RUN_KEPT, ..run.clone() };
    run.answer_not_kept = true;
    d.verbs = vec![run, kept];
    d
}

pub struct Caller;

impl CompiledBody for Caller {
    fn pin(&self) -> Pin {
        declaration().pin()
    }

    fn call(
        &self, _: &Name, _: &ActContext, _: &dyn View, input: &[u8], core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let args = postcard::from_bytes::<ActInput>(input).unwrap().args;
        let run: Run = postcard::from_bytes(&args).unwrap();
        let guest = ContentHash(core.stage_blob(&run.program)?.0);
        let start = RunnerStart::new(guest, run.input, runner::FENCE_IN_PROGRAM, vec![ECHO]);
        let step = |operation, bytes: Vec<u8>| -> Result<RunnerStep, Refusal> {
            let call = PortCall::new(runner::PORT, operation);
            Ok(RunnerStep::read(&core.call_port(&call, &bytes, None).answered()?).unwrap())
        };
        let start = || step(runner::START, start.encode());
        let (started, manifest) = pack_sandbox_runner::with_manifest(|| {
            runner::with_in_program_proved(run.proved, || match run.origin {
                Some(origin) => runner::with_guest_origin(origin, start),
                None => start(),
            })
        });
        let mut ended = started?;
        let mut asked = Vec::new();
        while let RunnerStep::Import { import, args, step: number, .. } = &ended {
            assert_eq!(*import, ECHO);
            asked.push((import.clone(), args.clone(), *number));
            let output = [b"echo:".as_slice(), args].concat();
            let resume = ended.resume_with(ImportAnswer::Answered { output }).unwrap();
            ended = step(runner::RESUME, resume.encode())?;
        }
        let output = postcard::to_allocvec(&Ran { ended, asked, manifest }).unwrap();
        Ok(Answer { output, ..Answer::default() })
    }

    fn hook(&self, hook: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        panic!("unexpected hook {hook}")
    }
}
