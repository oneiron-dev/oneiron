//! The pack's compiled body: one entry per verb and job, by name. A body does not write (it answers a batch),
//! judges no permission (the Gate did) and starts nothing (a deadline is an armed job).

// A seat read can suspend even a nested operation, such as resolving a dependency.
// Only the verb boundary turns that interruption into a waiting answer.
macro_rules! ready {
    ($read:expr) => {
        match $read {
            Ok(value) => value,
            Err(stop) => return stop.answer(),
        }
    };
}

mod ask;
mod by_origin;
mod exit;
mod expected;
mod moves;
mod newest;
mod pauses;
mod read;
mod review;
mod roster;
mod rows;
mod run_fact;
#[cfg(test)]
mod run_fact_tests;
pub(crate) mod section;
mod table;
mod tracker;

#[cfg(test)]
pub(crate) use moves::checkin_days;

use crate::{declaration, jobs, keys, receipts, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, KindDecl, View};
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin,
    read_input,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

type Reading<T> = Result<T, Stop>;

// A checked move remaps a local read failure to "moved", never a roster refusal.
pub(crate) enum Stop {
    Local(Refusal),
    Seats(Refusal),
    Held(core_pack_api::HeldAct),
}

impl From<Refusal> for Stop {
    fn from(reason: Refusal) -> Self {
        Self::Local(reason)
    }
}

impl Stop {
    fn answer(self) -> Result<Answer, Refusal> {
        match self {
            Self::Held(held) => Ok(Answer::waiting_on(held)),
            Self::Local(reason) | Self::Seats(reason) => Err(reason),
        }
    }
}

pub struct TasksBody {
    declaration: Declaration,
}

/// One act of the body: the context, the view the Gate narrowed and what may be asked of the core.
pub(crate) struct Act<'a> {
    pub body: &'a TasksBody,
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub core: &'a dyn CoreCalls,
    /// True in the entry that hears alone: it runs at the vault's level as the pack's own act, so a task is read
    /// wherever the pack's own Grant shows it. Every other act is cut to its own place.
    pub everywhere: bool,
}

pub(crate) fn refuse(word: Name, why: impl Into<String>) -> Refusal {
    Refusal::new(word, why)
}

/// A write answers ids, counts and states, never text; a read answers the text and keeps no row.
pub(crate) fn done<T: Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer {
        output: postcard::to_allocvec(output).expect("an output form encodes: plain data"),
        batch,
        ..Answer::default()
    })
}

impl TasksBody {
    pub fn new() -> TasksBody {
        TasksBody {
            declaration: declaration(),
        }
    }

    pub(crate) fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration
            .kinds
            .iter()
            .find(|kind| &kind.name == name)
            .expect("a kind this pack declares")
    }

    fn raw_args(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<Vec<u8>, Refusal> {
        let decl = self
            .declaration
            .verbs
            .iter()
            .find(|decl| &decl.name == verb)
            .ok_or_else(|| {
                refuse(
                    words::NO_SUCH_ENTRY,
                    format!("the tasks pack has no verb {verb}"),
                )
            })?;
        Ok(read_input(decl, &cx.place, input)?.args)
    }

    fn args<T: DeserializeOwned>(
        &self,
        verb: &Name,
        cx: &ActContext,
        input: &[u8],
    ) -> Result<T, Refusal> {
        let args = self.raw_args(verb, cx, input)?;
        let unreadable = || {
            refuse(
                words::INPUT_UNREADABLE,
                format!("the arguments of {verb} do not read as its input form"),
            )
        };
        // Only tries reads a page after TaskRef. A steer must consume the entire action.
        if [verbs::STEER, verbs::ACCEPT, verbs::ASK_WITHDRAW].contains(verb) {
            return match postcard::take_from_bytes(&args) {
                Ok((value, [])) => Ok(value),
                _ => Err(unreadable()),
            };
        }
        postcard::from_bytes(&args).map_err(|_| unreadable())
    }
}

impl Default for TasksBody {
    fn default() -> Self {
        TasksBody::new()
    }
}

impl CompiledBody for TasksBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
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
            everywhere: name == &jobs::TRACKER_TELL && cx.is_own_act_of(&crate::PACK),
        };
        let answer = act.proposal(name, input)?;
        if answer.waits_on.is_none() {
            ready!(act.note_run_facts(&answer.batch));
        }
        Ok(answer)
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

impl Act<'_> {
    fn proposal(&self, name: &Name, input: &[u8]) -> Result<Answer, Refusal> {
        // The word a done act's receipt ends in, for the verbs that end in one word whatever happened. The others
        // say theirs where they decide (a report that blocks, a refusal by the dial, an answer that settles).
        let ends_in = [
            (verbs::CREATE, receipts::CREATED),
            (verbs::ASSIGN, receipts::ASSIGNED),
            (verbs::REASSIGN, receipts::ASSIGNED),
            (verbs::DISPATCH, receipts::ASSIGNED),
            (verbs::ACCEPT, receipts::ACCEPTED),
            (verbs::TAKE, receipts::ACCEPTED),
            (verbs::DECLINE, receipts::DECLINED),
            (verbs::GIVE_BACK, receipts::GIVEN_BACK),
            (verbs::FINISH, receipts::DONE),
            (verbs::FAIL, receipts::FAILED),
            (verbs::CANCEL, receipts::CANCELLED),
            (verbs::CANCEL_FORCE, receipts::CANCELLED),
            (verbs::ASK, receipts::ASKED),
            (verbs::CONSULT, receipts::ASKED),
        ]
        .into_iter()
        .find_map(|(verb, word)| (&verb == name).then_some(word));
        let answer = self.body.entry(self, name, self.cx, input)?;
        Ok(match ends_in {
            // A word the body said where it decided stands: a finish that waits for its reviewer, a result accepted.
            Some(word) if answer.waits_on.is_none() && answer.ends_in.is_none() => {
                answer.ending_in(word)
            }
            _ => answer,
        })
    }
}

impl TasksBody {
    /// One entry per verb and job, by name.
    fn entry(
        &self,
        act: &Act<'_>,
        name: &Name,
        cx: &ActContext,
        input: &[u8],
    ) -> Result<Answer, Refusal> {
        macro_rules! args {
            () => {
                self.args(name, cx, input)?
            };
        }
        // The body of the pack the risky key `tasks.tracker.filler` names does what the old tracker did and nothing
        // else: it revises a task's line and reads (old `task_verb/linear_store.rs`: the assignee, the status and the
        // description are mirror fields the tracker keeps in its own rows, "Preserve ... every engine field"). Every
        // other verb, and every verb added later, is refused to it, whatever its actor owns or its Grant holds.
        if act.by_the_tracker()
            && ![
                verbs::REVISE,
                verbs::GET,
                verbs::LIST,
                verbs::TREE,
                verbs::BRIEF,
            ]
            .contains(name)
        {
            return Err(refuse(
                words::NOT_OWNER,
                format!(
                    "the body of the pack the key {} names revises a task's line and reads, nothing else: a tracker's status ends no task and its assignee is a mirror field in its own rows; {name} is the task's owner's or holder's move",
                    keys::TRACKER_FILLER
                ),
            ));
        }
        match name {
            // Every published form of a verb's arguments reads through the real type: a field added at the end of a
            // form reads as its default when a caller's bytes from before end before it (`forms::tail`).
            v if v == &verbs::CREATE => act.create_request(&self.raw_args(name, cx, input)?),
            v if v == &verbs::ASSIGN => act.assign(v, args!()),
            v if v == &verbs::REASSIGN => act.reassign(v, args!()),
            v if v == &verbs::DISPATCH => act.dispatch(v, args!()),
            v if v == &verbs::STEER => act.steer(v, args!()),
            v if v == &verbs::ACCEPT => act.accept(v, args!(), false),
            v if v == &verbs::TAKE => act.take_request(&self.raw_args(name, cx, input)?),
            v if v == &verbs::DECLINE => act.decline(v, args!()),
            v if v == &verbs::REPORT => act.report_progress(args!()),
            v if v == &verbs::WAIT => act.wait(args!()),
            v if v == &verbs::GIVE_BACK => act.give_back_request(&self.raw_args(name, cx, input)?),
            v if v == &verbs::PAUSE => act.pause_request(&self.raw_args(name, cx, input)?),
            v if v == &verbs::PAUSE_HANDED_IN => act.pause_handed_in_request(&self.raw_args(name, cx, input)?),
            v if v == &verbs::REFUSE => act.refuse_task(args!()),
            v if v == &verbs::FINISH => act.finish_request(&self.raw_args(name, cx, input)?),
            v if v == &verbs::REDO => act.redo(v, args!()),
            v if v == &verbs::FAIL => act.fail(v, args!()),
            v if v == &verbs::CANCEL => act.cancel(v, args!(), false),
            v if v == &verbs::CANCEL_FORCE => act.cancel(v, args!(), true),
            v if v == &verbs::CHECKIN => act.checkin(args!()),
            v if v == &verbs::ASK => act.ask(args!()),
            v if v == &verbs::CONSULT => act.consult(args!()),
            v if v == &verbs::ANSWER => act.answer(args!()),
            v if v == &verbs::ASK_WITHDRAW => act.withdraw(args!()),
            v if v == &verbs::GET => act.get_query(&self.raw_args(name, cx, input)?),
            v if v == &verbs::LIST => act.table_list(&self.raw_args(name, cx, input)?),
            v if v == &verbs::TREE => act.tree(args!()),
            v if v == &verbs::REVISE => act.revise(args!()),
            v if v == &verbs::BRIEF => act.brief(args!()),
            v if v == &verbs::TRIES => act.exit_tries(&self.raw_args(name, cx, input)?),
            v if v == &verbs::QUESTIONS => act.questions(args!()),
            v if v == &verbs::BY_ORIGIN => act.by_origin(args!()),
            v if v == &jobs::ASK_CUTOFF => act.cutoff(input),
            v if v == &jobs::WATCH => act.watch(input),
            v if v == &jobs::DUE => act.due_wake(input),
            v if v == &jobs::TRACKER_TELL => act.tracker_tell(input),
            v if v == &verbs::BOARD_SECTION => act.board_section(input),
            _ => Err(refuse(
                words::NO_SUCH_ENTRY,
                format!("the tasks pack has no verb or job {name}"),
            )),
        }
    }
}
