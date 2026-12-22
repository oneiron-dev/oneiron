//! A program that ended on a held act names that act to the Owner alone: `status`, `execute` and `resume` tell everyone
//! else that something is held, not what, until he opens each of them.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{Holder, Reach, pack_holder, powers};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::View;
use core_pack_api::runner::{self, GuestStep, ImportAnswer, InProgramFence, InProgramGuest};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use pack_code_mode::forms::{self, *};
use pack_code_mode::typed_prepare::ProgramLanguage;
use pack_code_mode::{PACK, body, declaration, keys, verbs, words};
use proofs_host::openings::{Openings, plain};
use proofs_host::{Build, LetIn, Vault, decode, refused};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

const STEP: Name = Name::new("holdstub.step");
const POWERS: [Name; 6] = [
    verbs::STATUS,
    verbs::EXECUTE,
    verbs::RESUME,
    verbs::RESULT_READ,
    powers::READ,
    STEP,
];

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("codemode.test"), &[b"workshop"]))
}

/// A pack whose one verb always waits for its person: nobody confirms it here, so it never runs.
struct Holds;

fn holds() -> Declaration {
    let rows = Name::new("holdstub.rows");
    let (args, done) = (Name::new("holdstub.args"), Name::new("holdstub.done"));
    let mut d = Declaration::new(Name::new("holdstub"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: rows.clone(),
        guarded: false,
    }];
    d.verbs = vec![VerbDecl::write(
        STEP,
        args,
        done,
        classes::ERASE,
        Undo::OneWay,
        &[rows],
    )];
    d
}

impl CompiledBody for Holds {
    fn pin(&self) -> Pin {
        holds().pin()
    }
    fn call(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        panic!("the held act ran")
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

/// A runner whose program ends on the held step (`hold`, `framed`), fails once and then does (`fail`), or finishes.
#[derive(Default)]
struct Programs(Mutex<BTreeSet<[u8; 32]>>);

enum Guest {
    Holds,
    Fails,
    Finishes,
}

impl InProgramFence for Programs {
    fn load(&self, _: &[u8], input: &[u8], _: &mut u64) -> Result<Box<dyn InProgramGuest>, Name> {
        let guest: GuestInput = forms::read(input).unwrap();
        Ok(Box::new(match guest.input.as_slice() {
            b"fail" if self.0.lock().unwrap().insert(guest.seed) => Guest::Fails,
            b"finish" => Guest::Finishes,
            _ => Guest::Holds,
        }))
    }
}

impl InProgramGuest for Guest {
    fn step(&mut self, answer: Option<ImportAnswer>, _: &mut u64) -> GuestStep {
        match (self, answer) {
            (Guest::Fails, _) => GuestStep::Trapped {
                word: words::PROGRAM_FAILED,
            },
            (Guest::Finishes, _) => GuestStep::Done {
                output: b"done".to_vec(),
            },
            (Guest::Holds, None) => GuestStep::Import {
                import: STEP,
                args: ActInput::default().encode(),
            },
            (Guest::Holds, Some(_)) => GuestStep::Trapped {
                word: runner::IMPORT_HELD,
            },
        }
    }
}

fn program(input: &str) -> Execute {
    Execute {
        code: "holdstub.step()".into(),
        input: input.into(),
        imports: vec![STEP],
        // the program writes the whole frame of its call itself
        framed: if input == "framed" {
            vec![STEP]
        } else {
            vec![]
        },
        source: CodeSource::Vault,
        language: ProgramLanguage::Python,
    }
}

fn run(v: &mut Vault, who: Option<LetIn>, input: &str) -> RunNamed {
    let key = who.map(|p| p.key);
    let ran: RunAnswer = v.done_by(key, verbs::EXECUTE, &program(input), home());
    RunNamed { run: ran.run }
}

fn build(build: Build) -> Build {
    build.with_in_program_runner(runner::FENCE_IN_PROGRAM, Arc::new(Programs::default()))
}

fn prepare(v: &mut Vault) {
    v.set_open(&keys::OUTSIDE_CODE_REVIEW, false);
    v.give(pack_holder(&PACK), None, &POWERS, Reach::Vault);
}

/// The answer's state, and the held act the Owner reads of that run.
fn told(v: &mut Vault, run: Id, state: RunState, named: bool) {
    let seen: RunStatus = v.owner(verbs::STATUS, &RunNamed { run }, home());
    let RunState::EndedOnHeld { held: Some(held) } = seen.state else {
        panic!("the Owner reads what is held: {seen:?}")
    };
    let held = named.then_some(held);
    assert_eq!(state, RunState::EndedOnHeld { held });
}

fn ran(named: bool) -> impl Fn(&mut Vault, &ActInput, &[u8]) {
    move |v, _, output| {
        let answer: RunAnswer = decode(output);
        told(v, answer.run, answer.state, named);
    }
}

fn read(named: bool) -> impl Fn(&mut Vault, &ActInput, &[u8]) {
    move |v, _, output| {
        let status: RunStatus = decode(output);
        told(v, status.run, status.state, named);
    }
}

#[test]
fn owner_key_held_id() {
    Openings::of(declaration(), body())
        .beside(holds(), Holds)
        .built(build)
        .prepared(prepare)
        .ordinary(&POWERS, home())
        .reads(
            verbs::STATUS,
            |v, _| plain(&run(v, None, "hold")),
            read(false),
        )
        .open(read(true))
        .reads(verbs::EXECUTE, |_, _| plain(&program("hold")), ran(false))
        .open(ran(true))
        .reads_for(
            verbs::RESUME,
            |v, _, who| plain(&run(v, who, "fail")),
            ran(false),
        )
        .open(ran(true))
        .hold();
}

/// With all three open, a run still belongs to who started it, an ended run stays ended, and its result is as it was.
#[test]
fn an_opening_changes_no_other_rule_of_a_run() {
    let mut v = Vault::open(build(
        Build::default()
            .with_pack(holds(), Holds)
            .with_pack(declaration(), body()),
    ));
    v.install(&holds());
    v.install(&declaration());
    v.never_ask_for_reversible_work();
    prepare(&mut v);
    for verb in [verbs::STATUS, verbs::EXECUTE, verbs::RESUME] {
        let key = core_pack_api::decls::grant::owner_open_key(verb.as_str()).unwrap();
        v.set_open(&key, true);
    }
    let person = v.let_in("River", None);
    let mut powers = POWERS.to_vec();
    powers.push(verbs::CANCEL);
    let holder = Holder::person(person.person);
    v.give(holder, None, &powers, Reach::Vault);

    let (owners, ended) = (
        run(&mut v, None, "fail"),
        run(&mut v, Some(person), "framed"),
    );
    for (run, word) in [(&owners, words::NOT_YOUR_RUN), (&ended, words::RUN_ENDED)] {
        for verb in [verbs::RESUME, verbs::CANCEL] {
            let answer = v.call_as(&person.key, verb, run, home());
            assert_eq!(refused(answer).word, word);
        }
    }
    let result = |named: RunNamed| ResultRead {
        run: named.run,
        from: 0,
        len: 16,
    };
    let none = v.call_as(&person.key, verbs::RESULT_READ, &result(ended), home());
    assert_eq!(refused(none).word, words::NO_RESULT);
    let finished = result(run(&mut v, Some(person), "finish"));
    let read: ResultSlice = v.done_by(Some(person.key), verbs::RESULT_READ, &finished, home());
    assert_eq!((read.total, read.bytes.as_slice()), (4, &b"done"[..]));
    let own = run(&mut v, Some(person), "fail");
    let stopped: RunStatus = v.done_by(Some(person.key), verbs::CANCEL, &own, home());
    assert_eq!(stopped.state, RunState::Cancelled);
}
