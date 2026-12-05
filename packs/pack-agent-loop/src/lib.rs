//! The **agent-loop** pack (`loop`): our own seat. For one try of one agent it builds what the model reads, calls a
//! model, keeps the reply, runs the reply's program call by call through the Gate as that agent, posts what was said,
//! and rests or parks. It hides one decision: how one wake of our own agent becomes model calls and acts, step by step.
//!
//! The pure modules (PORTED.md) take values and give values; the declaration, the forms and the body sit beside them.

pub mod body;
pub mod declaration;
pub mod forms;
pub mod replay;
pub mod steps;

pub mod reply_heal;
pub mod step_signals;
pub mod model_request;
pub mod step_moves;
pub mod speech;
pub mod continuation;

pub use body::{AgentLoop, body};
pub use declaration::declaration;

use core_pack_api::base::register::Name;

pub const PACK: Name = Name::new("loop");

/// The one kind: a step of a run, in two parts each written once.
pub mod kinds {
    use core_pack_api::base::register::Name;
    pub const STEP: Name = Name::new("loop.step");
}

/// The verbs: the read of steps, the four moments, and one entry per operation of `dispatch.seat`.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const STEPS: Name = Name::new("loop.steps");
    pub const MOMENT_WAKE: Name = Name::new("loop.moment.wake");
    pub const MOMENT_GENERATE: Name = Name::new("loop.moment.generate");
    pub const MOMENT_REPLY: Name = Name::new("loop.moment.reply");
    pub const MOMENT_REST: Name = Name::new("loop.moment.rest");
    /// The entry of `dispatch.seat.describe`: our own seat is inside the vault.
    pub const SEAT_DESCRIBE: Name = Name::new("loop.seat.describe");
    /// The entry of `dispatch.seat.run`: one try of one run.
    pub const SEAT_RUN: Name = Name::new("loop.seat.run");
    /// The entry of `dispatch.seat.note`: a steer or an interrupt for a parked run.
    pub const SEAT_NOTE: Name = Name::new("loop.seat.note");
}

/// The Settings (all NORMAL, the brief's ruling (a)). No key holds a count of steps or a time (LOOP-I5).
pub mod keys {
    use core_pack_api::base::register::Name;
    pub const LANGUAGE: Name = Name::new("loop.language");
    pub const RETRY_WAITS: Name = Name::new("loop.retry_waits");
    pub const STEPS_PAGE_DEFAULT: Name = Name::new("loop.steps.page_default");
    pub const STEPS_PAGE_MAX: Name = Name::new("loop.steps.page_max");
    pub const REPLY_KEPT_BYTES_MAX: Name = Name::new("loop.reply.kept_bytes_max");
    pub const CONSOLE_INLINE_BYTES: Name = Name::new("loop.console.inline_bytes");
}

/// The words the pack answers with.
pub mod words {
    use core_pack_api::base::register::Name;
    // Receipt words.
    /// A step was opened and closed.
    pub const STEP_CLOSED: Name = Name::new("loop.step_closed");
    pub const HEALED: Name = Name::new("loop.healed");
    pub const PARKED: Name = Name::new("loop.parked");
    pub const RESTED: Name = Name::new("loop.rested");
    pub const DECLINED: Name = Name::new("loop.declined");
    // The brief's `cut` and `landed` come with the run of a kept program (G34, G60) and a wrap time: not declared yet.
    pub const RECEIPTS: [Name; 5] = [STEP_CLOSED, HEALED, PARKED, RESTED, DECLINED];
    // Error words (the brief's `loop.reply_unreadable` and `loop.no_model` are not declared: an unhealed reply is a
    // closed step whose try parks, and a model-routing refusal parks the try; neither is a refusal of this pack's).
    /// An input or a stored row does not read as its form.
    pub const UNREADABLE: Name = Name::new("loop.unreadable");
    /// The program's calls cannot go out as the agent's own acts yet (need G34): the run fails with this word and
    /// nothing of the program runs.
    pub const PROGRAM_NOT_CARRIED: Name = Name::new("loop.program_not_carried");
    /// The try names no row it was made from (no wake with a cause and no child's prompt): a step is written from
    /// the message it was made from, so none can be written.
    pub const NO_SOURCE: Name = Name::new("loop.no_source");
    /// The model's call was made before (the try ran again after a stop) and its reply is kept nowhere: the call is
    /// not made again, and the run fails.
    pub const REPLY_NOT_KEPT: Name = Name::new("loop.reply_not_kept");
    pub const ERRORS: [Name; 4] = [UNREADABLE, PROGRAM_NOT_CARRIED, NO_SOURCE, REPLY_NOT_KEPT];
}

pub mod effects {
    use core_pack_api::base::register::Name;
    /// The rows of `loop.step` a try writes.
    pub const STEP_ROWS: Name = Name::new("loop.step_rows");
    /// A moment of a step passed (the four moment verbs); nothing is written.
    pub const MOMENT: Name = Name::new("loop.moment");
}

/// The names of the other packs this pack fills or calls, spelt as their names files write them.
pub mod outside {
    use core_pack_api::base::register::Name;
    // NAMES[agent-dispatch]
    pub const DISPATCH_SEAT: Name = Name::new("dispatch.seat");
    pub const DISPATCH_SEAT_DESCRIBE: Name = Name::new("dispatch.seat.describe");
    pub const DISPATCH_SEAT_RUN: Name = Name::new("dispatch.seat.run");
    pub const DISPATCH_SEAT_NOTE: Name = Name::new("dispatch.seat.note");
    // NAMES[model-routing]: the call whose answer the Gate keeps nowhere; the opened step keeps the reply instead,
    // without the console blocks the model wrote (LOOP-I4).
    pub const MODEL_GENERATE_UNKEPT: Name = Name::new("model.generate.unkept");
    /// The two calls the walk of `model.generate.unkept` makes inside the seat's call: every holder on the way
    /// narrows them, so the seat's pack holds their powers too (model-routing's names, section 2: "a member's role
    /// holds its power, because it runs inside the member's call").
    pub const MODEL_BIND: Name = Name::new("model.bind");
    pub const MODEL_ATTEMPT_FREE_UNKEPT: Name = Name::new("model.attempt.free.unkept");
    pub const MODEL_CALL_POWERS: [Name; 3] = [MODEL_GENERATE_UNKEPT, MODEL_BIND, MODEL_ATTEMPT_FREE_UNKEPT];
    // NAMES[tasks]: a wake caused by a task's fact; the step is written from the task's entity.
    pub const TASKS_FACT: Name = Name::new("tasks.fact");
    /// CHOICE[LOOP-role]: the role of `model.roles` our own agents' turns are bound to (`model-routing` names
    /// `chat` and `compaction`; the agent's definition does not name a role yet).
    pub const MODEL_ROLE: &str = "chat";
}

#[cfg(test)]
mod tests;
