//! The pack's compiled body: one entry per verb and job, by name. A body does not write (it answers a batch),
//! judges no permission (the Gate did) and starts nothing.

mod launch;
mod plan;
mod run_fact;
#[cfg(test)]
mod run_fact_tests;
mod shape;
mod team;
mod workflow;

use crate::{declaration, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::{KeyDecl, Value};
use core_pack_api::rows::memory::{WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, HeldAct, HookOutcome,
    HookPoint, InnerCall, Pin, read_input,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub struct PlanBody {
    declaration: Declaration,
}

/// One act of the body: the context, the view the Gate narrowed and what may be asked of the core.
pub(crate) struct Act<'a> {
    pub body: &'a PlanBody,
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub core: &'a dyn CoreCalls,
}

pub(crate) fn encode<T: Serialize>(form: &T) -> Vec<u8> {
    postcard::to_allocvec(form).expect("a form of the pack encodes: plain data")
}

/// A write answers ids, counts and states, never text; a read answers the text and keeps no row.
pub(crate) fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer {
        output: encode(output),
        batch,
        ..Answer::default()
    })
}

/// How a nested call ended, for a body that needs its answer.
pub(crate) enum Nested<T> {
    Done(T),
    Held(HeldAct),
    /// The act ran again and found this inner act applied before, its answer not at hand (not kept, or withheld
    /// today): it is done, once, and nothing of its answer is known.
    DoneBefore,
}

impl<T> Nested<T> {
    /// The end of a call that left no answer, for an act that cannot go on without one.
    fn unanswered<U>(self) -> Nested<U> {
        match self {
            Nested::Held(held) => Nested::Held(held),
            Nested::Done(_) | Nested::DoneBefore => Nested::DoneBefore,
        }
    }
}

impl<'a> Act<'a> {
    pub fn me(&self) -> Id {
        self.cx.actor.id
    }

    pub fn kind(&self, name: &Name) -> &KindDecl {
        self.body
            .declaration
            .kinds
            .iter()
            .find(|kind| &kind.name == name)
            .expect("a kind this pack declares")
    }

    fn declared(&self, key: &Name) -> &KeyDecl {
        self.body
            .declaration
            .keys
            .iter()
            .find(|k| &k.name == key)
            .expect("a key this pack declares")
    }

    /// A key's value in force for this act; a value that does not read as a number reads as the key's strictest.
    pub fn setting(&self, key: &Name) -> i64 {
        let decl = self.declared(key);
        match self.cx.settings.get(key) {
            Some(value) => value.as_int().or_else(|| decl.strictest.as_int()),
            None => decl.default.as_int(),
        }
        .unwrap_or(0)
    }

    /// A bound that is a key's value: any size fits while it is not set, and the refusal names the key.
    pub fn fits(&self, what: &str, size: usize, key: &Name) -> Result<(), Refusal> {
        let in_force = self.cx.settings.get(key);
        if *in_force.unwrap_or(&self.declared(key).default) == Value::Absent {
            return Ok(());
        }
        let most = self.setting(key);
        if i64::try_from(size).is_ok_and(|size| size <= most) {
            Ok(())
        } else {
            Err(Refusal::new(
                words::INPUT_TOO_LARGE,
                format!("{what} is {size}, over the key {key} ({most})"),
            ))
        }
    }

    /// A ceiling in code: the refusal names it.
    pub fn under(&self, what: &str, size: usize, ceiling: usize) -> Result<(), Refusal> {
        if size <= ceiling {
            Ok(())
        } else {
            Err(Refusal::new(
                words::INPUT_TOO_LARGE,
                format!("{what} is {size}, over the ceiling of {ceiling}"),
            ))
        }
    }

    /// The proved writer of the act, for Memory's moves.
    pub fn writer(&self) -> WriteContext {
        let writer = self.core.memory().writer().unwrap_or(Writer {
            id: self.me(),
            class: WriterClass::Human,
        });
        WriteContext {
            writer,
            at: self.cx.at,
        }
    }

    /// A row of one of the pack's own tables, in the stored form by name.
    pub fn draft<T: Serialize>(
        &self,
        key: RowKey,
        kind: &Name,
        place: core_pack_api::rows::scope::Place,
        row: &T,
    ) -> Result<Draft, Refusal> {
        Draft::in_form(key, kind.clone(), place, row).map_err(|_| {
            Refusal::new(
                words::ROW_UNREADABLE,
                format!("a row of {kind} does not write as its form"),
            )
        })
    }

    /// A nested call of another pack's verb at the act's place, naming the rows the request is made from.
    pub fn nested<A: Serialize, T: DeserializeOwned>(
        &self,
        verb: &Name,
        args: &A,
        binds: Vec<RowKey>,
    ) -> Result<Nested<T>, Refusal> {
        self.nested_frame(
            verb,
            ActInput {
                args: encode(args),
                binds,
                ..ActInput::default()
            },
        )
    }

    fn nested_frame<T: DeserializeOwned>(
        &self,
        verb: &Name,
        frame: ActInput,
    ) -> Result<Nested<T>, Refusal> {
        match self.core.call_verb(verb, &frame.encode()) {
            InnerCall::Done(bytes) => {
                postcard::from_bytes(&bytes).map(Nested::Done).map_err(|_| {
                    Refusal::new(
                        words::ROW_UNREADABLE,
                        format!("the answer of {verb} does not read as its published form"),
                    )
                })
            }
            InnerCall::Held(held) => Ok(Nested::Held(held)),
            InnerCall::DoneNotAtHand(_) => Ok(Nested::DoneBefore),
            InnerCall::Refused(refusal) => Err(refusal),
        }
    }
}

impl Act<'_> {
    /// Asks the tasks pack, through its own read verb and under the caller's audience, whether this task stands
    /// at the call's place for the caller. The answer is not read: a task that is not there is refused in the
    /// tasks pack's own word. `Some`: the read is held and the act waits on it.
    pub fn task_stands(&self, task: Id) -> Result<Option<HeldAct>, Refusal> {
        self.stands(
            &crate::leans_on::TASKS_GET,
            &crate::forms::tasks::TaskRef { task },
        )
    }

    /// The same question of the pack `agent-definitions`, through `agentdef.get`: does this definition stand at
    /// the call's place for the caller. One that does not is refused in that pack's own word.
    pub fn definition_stands(&self, definition: Id) -> Result<Option<HeldAct>, Refusal> {
        self.stands(
            &crate::leans_on::AGENTDEF_GET,
            &crate::forms::agentdef::GetArgs {
                definition,
                version: None,
            },
        )
    }

    /// Asks the tasks pack for a task as the caller is shown it at the call's place: whether everything it waits
    /// on has a result, the fields it was made with, the result that closed it.
    pub fn task_seen(&self, task: Id) -> Result<Nested<crate::forms::tasks::TaskSeen>, Refusal> {
        self.read(
            &crate::leans_on::TASKS_GET,
            &crate::forms::tasks::TaskRef { task },
        )
    }

    /// The newest version of a definition, as the caller is shown it at the call's place.
    pub fn definition_seen(
        &self,
        definition: Id,
    ) -> Result<Nested<crate::forms::agentdef::DefinitionSeen>, Refusal> {
        self.read(
            &crate::leans_on::AGENTDEF_GET,
            &crate::forms::agentdef::GetArgs {
                definition,
                version: None,
            },
        )
    }

    /// Who was made from a definition: the agents admitted as its versions.
    pub fn made_from(
        &self,
        definition: Id,
    ) -> Result<Nested<Vec<crate::forms::agentdef::MadeSeen>>, Refusal> {
        self.read(
            &crate::leans_on::AGENTDEF_MADE_FROM,
            &crate::forms::agentdef::MadeFromArgs { definition },
        )
    }

    /// A read of another pack's, whose answer is read up to the end of its published form.
    fn read<A: Serialize, T: DeserializeOwned>(
        &self,
        verb: &Name,
        args: &A,
    ) -> Result<Nested<T>, Refusal> {
        let frame = ActInput {
            args: encode(args),
            ..ActInput::default()
        };
        match self.core.call_verb(verb, &frame.encode()) {
            InnerCall::Done(bytes) => postcard::take_from_bytes(&bytes)
                .map(|(seen, _)| Nested::Done(seen))
                .map_err(|_| {
                    Refusal::new(
                        words::ROW_UNREADABLE,
                        format!("the answer of {verb} does not read as its published form"),
                    )
                }),
            InnerCall::Held(held) => Ok(Nested::Held(held)),
            InnerCall::DoneNotAtHand(_) => Ok(Nested::DoneBefore),
            InnerCall::Refused(refusal) => Err(refusal),
        }
    }

    fn stands<A: Serialize>(&self, read: &Name, args: &A) -> Result<Option<HeldAct>, Refusal> {
        let frame = ActInput {
            args: encode(args),
            ..ActInput::default()
        };
        match self.core.call_verb(read, &frame.encode()) {
            InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => Ok(None),
            InnerCall::Held(held) => Ok(Some(held)),
            InnerCall::Refused(refusal) => Err(refusal),
        }
    }
}

impl PlanBody {
    pub fn new() -> PlanBody {
        PlanBody {
            declaration: declaration(),
        }
    }

    fn args<T: DeserializeOwned>(
        &self,
        verb: &Name,
        cx: &ActContext,
        input: &[u8],
    ) -> Result<T, Refusal> {
        let decl = self
            .declaration
            .verbs
            .iter()
            .find(|decl| &decl.name == verb)
            .ok_or_else(|| {
                Refusal::new(
                    words::NO_SUCH_ENTRY,
                    format!("the work-planning pack has no verb {verb}"),
                )
            })?;
        postcard::from_bytes(&read_input(decl, &cx.place, input)?.args).map_err(|_| {
            Refusal::new(
                words::INPUT_UNREADABLE,
                format!("the arguments of {verb} do not read as its input form"),
            )
        })
    }
}

impl Default for PlanBody {
    fn default() -> Self {
        PlanBody::new()
    }
}

impl CompiledBody for PlanBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn select_power(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        _pick: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        if name != &verbs::TEAM_RECORD {
            return Ok(core_pack_api::PowerRequirement::ordinary());
        }
        let args: crate::forms::RecordArgs = self.args(name, cx, input)?;
        Act::select_team_record_power(cx, view, args)
    }

    fn shipped_files(&self) -> Vec<(&'static str, &'static [u8])> {
        use crate::compose::{COMPOSE_FILE, COMPOSE_INSTRUCTION};
        vec![(COMPOSE_FILE, COMPOSE_INSTRUCTION.as_bytes())]
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let act = Act {
            body: self,
            cx,
            view,
            core,
        };
        match name {
            n if n == &verbs::CUT => act.cut(self.args(n, cx, input)?),
            n if n == &verbs::WITHDRAW => act.withdraw(self.args(n, cx, input)?),
            n if n == &verbs::APPLY => act.apply(self.args(n, cx, input)?),
            n if n == &verbs::GET => act.get(self.args(n, cx, input)?),
            n if n == &verbs::FORECAST => act.forecast(self.args(n, cx, input)?),
            n if n == &verbs::LAUNCH => act.launch(self.args(n, cx, input)?),
            n if n == &verbs::LAUNCH_OPEN => act.launch_open(self.args(n, cx, input)?),
            n if n == &verbs::SHAPE => act.shape(self.args(n, cx, input)?),
            n if n == &verbs::TEAM_START => act.team_start(self.args(n, cx, input)?),
            n if n == &verbs::TEAM_VOTE => act.team_vote(self.args(n, cx, input)?),
            n if n == &verbs::TEAM_SUBMIT => act.team_submit(self.args(n, cx, input)?),
            n if n == &verbs::TEAM_RECORD => act.team_record(self.args(n, cx, input)?),
            n if n == &verbs::TEAM_GET => act.team_get(self.args(n, cx, input)?),
            n if n == &verbs::WORKFLOW_SAVE => act.workflow_save(self.args(n, cx, input)?),
            n if n == &verbs::WORKFLOW_GET => act.workflow_get(self.args(n, cx, input)?),
            n if n == &verbs::WORKFLOW_RUN => act.workflow_run(self.args(n, cx, input)?),
            _ => Err(Refusal::new(
                words::NO_SUCH_ENTRY,
                format!("the work-planning pack has no entry {name}"),
            )),
        }
    }

    /// The pack declares no hook.
    fn hook(
        &self,
        name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(
            words::NO_SUCH_ENTRY,
            format!("the work-planning pack has no hook {name}"),
        ))
    }
}
