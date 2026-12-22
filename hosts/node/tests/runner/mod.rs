//! The host's in-program runner behind the Gate: a pack's verb starts a guest, answers what it imports with a read of its
//! own, and runs again after a refusal.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_gate::types::{CallAnswer, CallId};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::runner::{self, REPLAY_DIVERGED, STEP_NOT_WAITING};
use core_pack_api::*;
use proofs_host::{Build, Vault, holds};
use std::sync::{Arc, Mutex};

const PACK: Name = Name::new("guests");
const RUN: Name = Name::new("guests.run");
const NOTE: Name = Name::new("guests.note");
const WRITE: Name = Name::new("guests.write");
const READ: Name = Name::new("guests.read");
const FORM: Name = Name::new("guests.form");
const FENCE: Name = Name::new("test.fence");
const PRIVATE: &[u8] = b"the bytes of a private note";

/// A guest that asks for an import, and then for another with the answer it got.
struct Asks;

impl InProgramGuest for Asks {
    fn step(&mut self, answer: Option<ImportAnswer>, _: &mut u64) -> GuestStep {
        let args = match answer {
            Some(ImportAnswer::Answered { output }) => output,
            _ => Vec::new(),
        };
        GuestStep::Import { import: READ, args }
    }
}

struct Interpreter;

impl InProgramFence for Interpreter {
    fn load(&self, _: &[u8], _: &[u8], _: &mut u64) -> Result<Box<dyn InProgramGuest>, Name> {
        Ok(Box::new(Asks))
    }
}

fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(NOTE, NOTE, Shape::Table)];
    d.effects = vec![EffectDecl {
        name: NOTE,
        guarded: false,
    }];
    let ports = [runner::START, runner::RESUME].map(|op| PortCall::new(runner::PORT, op));
    let run = VerbDecl {
        ports: ports.into(),
        ..VerbDecl::read(RUN, FORM, FORM)
    };
    let write = VerbDecl::write(WRITE, FORM, FORM, REVERSIBLE_WORK, Undo::OneWay, &[NOTE]);
    d.verbs = vec![run, write, VerbDecl::read(READ, FORM, FORM)];
    d.grant_asked.powers.insert(READ);
    d
}

fn note() -> RowKey {
    RowKey::new(NOTE, b"the note".to_vec())
}

fn place() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.host.runner"), &[b"home"]))
}

/// What the runs saw, over every reopen: each guest's instance, the end of each, and the word an older one was met with.
#[derive(Default)]
struct Saw {
    instances: Vec<RunnerInstance>,
    ends: Vec<RunnerStep>,
    refused: Vec<Name>,
}

struct Body(Arc<Mutex<Saw>>);

impl CompiledBody for Body {
    fn pin(&self) -> Pin {
        declaration().pin()
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        _: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if *name == WRITE {
            let batch = Batch::new().put(Draft::new(note(), NOTE, cx.place, PRIVATE.to_vec()));
            return Ok(Answer {
                batch,
                ..Answer::default()
            });
        }
        if *name == READ {
            let row = view
                .get(&note())
                .ok_or_else(|| Refusal::new(NOTE, "no note"))?;
            return Ok(Answer {
                output: row.body.clone(),
                ..Answer::default()
            });
        }
        let port = |op, request: Vec<u8>| match core.call_port(
            &PortCall::new(runner::PORT, op),
            &request,
            None,
        ) {
            PortAnswer::Answered(bytes) => Ok(RunnerStep::read(&bytes).unwrap()),
            PortAnswer::Refused(refusal) => Err(refusal.word),
            other => panic!("{other:?}"),
        };
        let guest = ContentHash(core.stage_blob(b"a guest")?.0);
        let start = RunnerStart::new(guest, Vec::new(), FENCE, vec![READ]);
        let first = port(runner::START, start.encode()).unwrap();
        let RunnerStep::Import { instance, step, .. } = first else {
            panic!("{first:?}")
        };
        let mut saw = self.0.lock().unwrap();
        if let Some(older) = saw.instances.last().copied() {
            let import_answer = ImportAnswer::Answered { output: Vec::new() };
            let resume = RunnerResume {
                instance: older,
                step,
                import_answer,
            };
            saw.refused
                .extend(port(runner::RESUME, resume.encode()).err());
        }
        saw.instances.push(instance);
        let read = core.call_verb(&READ, &ActInput::default().encode());
        let import_answer = ImportAnswer::from_inner_call(read).unwrap();
        let resume = RunnerResume {
            instance,
            step,
            import_answer,
        };
        saw.ends
            .push(port(runner::RESUME, resume.encode()).unwrap());
        if saw.ends.len() == 1 {
            return Err(Refusal::new(RUN, "the first run ends refused"));
        }
        Ok(Answer::default())
    }
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// An act that runs again reads again: where the Gate withholds today what the first run's guest was handed, the guest
/// ends as diverged and is handed nothing. A guest of an earlier run, or of before a reopen, is reached by nobody.
#[test]
fn a_rerun_never_hands_its_guest_bytes_the_gate_withholds_today() {
    let saw = Arc::new(Mutex::new(Saw::default()));
    let build = Build::default().with_pack(declaration(), Body(saw.clone()));
    let mut vault = Vault::open(build.with_in_program_runner(FENCE, Arc::new(Interpreter)));
    vault.install(&declaration());
    proofs_host::done(vault.owner_answer(WRITE, &(), place()), &WRITE);
    let run = |vault: &mut Vault, call: &str| {
        vault.machine.later(10);
        let frame = ActInput::default().encode();
        let answer = vault.host().call_with_this_machines_key(
            CallId::of(&[call.as_bytes()]),
            RUN,
            frame,
            place(),
        );
        matches!(answer, Some(CallAnswer::Done { .. }))
    };
    assert!(!run(&mut vault, "an act"));
    vault.erase(&note(), place());
    assert!(run(&mut vault, "an act"));
    vault.reopen();
    assert!(run(&mut vault, "another act"));
    let saw = saw.lock().unwrap();
    let [
        RunnerStep::Import { args, .. },
        RunnerStep::Trapped { word },
        after,
    ] = &saw.ends[..]
    else {
        panic!("{:?}", saw.ends)
    };
    assert!(args == PRIVATE && *word == REPLAY_DIVERGED && !holds(&after.encode(), PRIVATE));
    assert_eq!(saw.refused, [STEP_NOT_WAITING, STEP_NOT_WAITING]);
}
