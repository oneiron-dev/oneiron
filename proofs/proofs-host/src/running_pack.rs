//! A small pack whose run makes ONE call for the agent who started it, so that an agent's NARROWED RUN exists in a test.
//!
//! ```text
//! let runs = Runs::of(pack_talk::PACK);
//! let build = build.with_pack(runs.declaration(), runs.clone());      // installed after the pack it calls
//! vault.give(Holder::person(agent.person), None, &[START], Reach::At(room));
//! let read: TurnRead = runs.answer(&mut vault, &agent.key, &cut, verbs::READ_TURN, &asked, room);
//! ```
//!
//! The agent starts the run with the cut in the frame of its call ([`RunCut::frame`]), and the run forwards the call over
//! the session that start opened: the called verb sees the agent, under the agent's own Grants, and reads through a view
//! that the cut narrows. What it answered is handed to the test; no row keeps it, as the Gate asks of a carried answer.

use crate::calling_pack::args_for;
use crate::{KeyHandle, Vault, decode, done, frame_of};
use core_gate::types::{CallId, CallReq};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::carry::{CarryDecl, CarryLive, Narrowing, RunCut};
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration,
    EffectDecl, EnqueueWork, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, VerbPattern,
    Version, WorkDecl, WorkTry,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::sync::{Arc, Mutex, PoisonError};

const PACK: Name = Name::new("running");
/// The verb that starts a run: whoever starts one holds its power.
pub const START: Name = Name::new("running.start");
/// The run's one step: it forwards the call.
const STEP: Name = Name::new("running.step");
const EFFECT: Name = Name::new("running.runs");
const FORM: Name = Name::new("running.form.any");

/// The pack, its declaration and its body alike, and what its last run was answered.
#[derive(Clone)]
pub struct Runs {
    declaration: Declaration,
    answered: Arc<Mutex<Option<InnerCall>>>,
}

impl Runs {
    /// The pack whose runs call the verbs of the pack `target`.
    pub fn of(target: Name) -> Runs {
        let verb =
            |name, class| VerbDecl::write(name, FORM, FORM, class, Undo::Unstated, &[EFFECT]);
        let mut declaration = Declaration::new(PACK, Version::new(0, 1, 0));
        declaration.body = BodyForm::Compiled;
        declaration.effects = vec![EffectDecl {
            name: EFFECT,
            guarded: false,
        }];
        declaration.verbs = vec![
            verb(START, REVERSIBLE_WORK),
            VerbDecl {
                callers: Callers::CoreOnly,
                ..verb(STEP, STANDING_GRANT_WORK)
            },
        ];
        declaration.work = vec![WorkDecl::new(STEP)];
        declaration.carries = vec![CarryDecl {
            entry: START,
            targets: vec![VerbPattern::Under(target)],
            reads_only: false,
            live: CarryLive::Run,
        }];
        declaration.grant_asked.powers = [START, STEP].into_iter().collect();
        Runs {
            declaration,
            answered: Arc::default(),
        }
    }

    pub fn declaration(&self) -> Declaration {
        self.declaration.clone()
    }

    /// What `verb` answers in a run that `agent` starts at `place` and narrows to `cut`.
    pub fn answer<T: Serialize, O: DeserializeOwned>(
        &self,
        vault: &mut Vault,
        agent: &KeyHandle,
        cut: &RunCut,
        verb: Name,
        args: &T,
        place: Place,
    ) -> O {
        vault.machine.later(10);
        let call = CallId::of(&[b"a narrowed run", &vault.now().to_le_bytes()]);
        let entry = ActInput {
            args: args_for(&verb, &frame_of(args)),
            ..ActInput::default()
        };
        let start = CallReq {
            call,
            verb: START,
            input: cut.frame(&entry),
            presented: vault.proof_of(call, agent),
            for_whom: None,
            place,
        };
        done(vault.host().call(start), &START);
        vault.ticks(4);
        let answered = self.answered.lock();
        match answered.unwrap_or_else(PoisonError::into_inner).take() {
            Some(InnerCall::Done(output)) => decode(&output),
            other => panic!("{verb} is done in the run: {other:?}"),
        }
    }
}

impl CompiledBody for Runs {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if name == &START {
            let asked: ActInput = postcard::from_bytes(input).expect("the frame of a call");
            let step = EnqueueWork {
                kind: STEP,
                key: cx.act.to_stored().to_vec(),
                bytes: asked.args,
            };
            return Ok(Answer {
                work: vec![step],
                ..Answer::default()
            });
        }
        let asked = WorkTry::read(input)?.bytes;
        let (verb, frame): (Name, Vec<u8>) =
            postcard::from_bytes(&asked).expect("the arguments of args_for");
        let answer = core.forward(&verb, &frame, &Narrowing::default());
        let answered = self.answered.lock();
        *answered.unwrap_or_else(PoisonError::into_inner) = Some(answer);
        Ok(Answer::default())
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
