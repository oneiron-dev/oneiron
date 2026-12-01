//! The pack's compiled body: one entry per verb and job, by name. A body does not write (it answers a batch),
//! judges no permission (the Gate did) and starts nothing (a deadline is an armed job).

mod ask;
mod moves;
mod read;
mod rows;
mod tracker;
pub(crate) mod section;

use crate::{declaration, jobs, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, KindDecl, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub struct TasksBody {
    declaration: Declaration,
}

/// The pure modules `refusal` and `consult` are ported by a second builder and still have `todo` bodies: until
/// they land, the two verbs that lean on them refuse `tasks.not_built` and run no code that could stop the host.
/// Set to true in the commit that merges both modules; the dispatch below is otherwise complete.
const REFUSAL_AND_CONSULT_ARE_PORTED: bool = false;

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
    Ok(Answer { output: postcard::to_allocvec(output).expect("an output form encodes: plain data"), batch, ..Answer::default() })
}

impl TasksBody {
    pub fn new() -> TasksBody {
        TasksBody { declaration: declaration() }
    }

    pub(crate) fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|kind| &kind.name == name).expect("a kind this pack declares")
    }

    fn args<T: DeserializeOwned>(&self, verb: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let decl = self.declaration.verbs.iter().find(|decl| &decl.name == verb).ok_or_else(|| refuse(words::NO_SUCH_ENTRY, format!("the tasks pack has no verb {verb}")))?;
        postcard::from_bytes(&read_input(decl, &cx.place, input)?.args).map_err(|_| refuse(words::INPUT_UNREADABLE, format!("the arguments of {verb} do not read as its input form")))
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

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let act = Act { body: self, cx, view, core, everywhere: name == &jobs::TRACKER_TELL && cx.is_own_act_of(&crate::PACK) };
        if !REFUSAL_AND_CONSULT_ARE_PORTED && (name == &verbs::REFUSE || name == &verbs::CONSULT) {
            return Err(refuse(words::NOT_BUILT, format!("the verb {name} is declared and not built yet")));
        }
        macro_rules! args {
            () => {
                self.args(name, cx, input)?
            };
        }
        match name {
            v if v == &verbs::CREATE => act.create(args!()),
            v if v == &verbs::ASSIGN => act.assign(v, args!()),
            v if v == &verbs::REASSIGN => act.reassign(v, args!()),
            v if v == &verbs::ACCEPT => act.accept(v, args!(), false),
            v if v == &verbs::TAKE => act.accept(v, args!(), true),
            v if v == &verbs::DECLINE => act.decline(v, args!()),
            v if v == &verbs::REPORT => act.report_progress(args!()),
            v if v == &verbs::WAIT => act.wait(args!()),
            v if v == &verbs::GIVE_BACK => act.give_back(args!()),
            v if v == &verbs::REFUSE => act.refuse_task(args!()),
            v if v == &verbs::FINISH => act.finish(args!()),
            v if v == &verbs::REDO => act.redo(v, args!()),
            v if v == &verbs::FAIL => act.fail(v, args!()),
            v if v == &verbs::CANCEL => act.cancel(v, args!()),
            v if v == &verbs::CHECKIN => act.checkin(args!()),
            v if v == &verbs::ASK => act.ask(args!()),
            v if v == &verbs::CONSULT => act.consult(args!()),
            v if v == &verbs::ANSWER => act.answer(args!()),
            v if v == &verbs::ASK_WITHDRAW => act.withdraw(args!()),
            v if v == &verbs::GET => act.get(args!()),
            v if v == &verbs::LIST => act.list(args!()),
            v if v == &verbs::TREE => act.tree(args!()),
            v if v == &jobs::ASK_CUTOFF => act.cutoff(input),
            v if v == &jobs::WATCH => act.watch(input),
            v if v == &jobs::TRACKER_TELL => act.tracker_tell(input),
            v if v == &verbs::BOARD_SECTION => act.board_section(input),
            _ => Err(refuse(words::NO_SUCH_ENTRY, format!("the tasks pack has no verb or job {name}"))),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
