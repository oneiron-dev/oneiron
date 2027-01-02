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

pub mod continuation;
pub mod model_request;
pub mod reply_heal;
pub mod speech;
pub mod step_moves;
pub mod step_signals;

pub use body::{AgentLoop, body, body_at_the_door};
pub use declaration::{declaration, declaration_at_the_door};

use core_pack_api::base::register::Name;

pub const PACK: Name = Name::new("loop");

/// Both declarations in the order used by the version pin.
pub fn declarations() -> Vec<core_pack_api::Declaration> {
    vec![
        crate::declaration::declaration(),
        crate::declaration::declaration_at_the_door(),
    ]
}

/// The one kind: a step of a run, opened once and closed through any waits. It is published with the step's forms.
pub use forms_agent_loop::kinds;

/// The verbs: the read of steps, the four moments, and one entry per operation of `dispatch.seat`.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const STEPS: Name = Name::new("loop.steps");
    /// A read that writes nothing: the ONE builder of a person's window, called by `loop.seat.run` before every
    /// model call (the person-window design, section b).
    pub const WINDOW: Name = Name::new("loop.window");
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
    /// One try at the door: the agent's own call, a carry entry (`body::one_try`).
    pub const TRY: Name = Name::new("loop.try");
    /// The work of one carried call of a try's program: only the core calls it.
    pub const CARRY: Name = Name::new("loop.carry");
}

/// The Settings (all NORMAL, the brief's ruling (a)). No key holds a count of steps or a time (LOOP-I5).
pub mod keys {
    use core_pack_api::base::register::Name;
    pub const LANGUAGE: Name = Name::new("loop.language");
    pub const RETRY_WAITS: Name = Name::new("loop.retry_waits");
    pub const STEPS_PAGE_DEFAULT: Name = Name::new("loop.steps.page_default");
    pub const STEPS_PAGE_MAX: Name = Name::new("loop.steps.page_max");
    /// The most bytes a page shows of a kept reply. Not set by default: whole.
    pub const REPLY_KEPT_BYTES_MAX: Name = Name::new("loop.reply.kept_bytes_max");
    /// The most bytes a page shows of a console. Not set by default: whole.
    pub const CONSOLE_INLINE_BYTES: Name = Name::new("loop.console.inline_bytes");
    /// The Owner's deadline of one try at the door, in ms from the bind (the call's one deadline). Not set by
    /// default: no deadline.
    pub const TRY_WRAP_AFTER_MS: Name = Name::new("loop.try.wrap_after_ms");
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
    /// A step's opened part was committed: the next try sends its request.
    pub const STEP_OPENED: Name = Name::new("loop.step_opened");
    /// A job's wake came at or past its wrap time: the run ends with no new work and no model call (the design's
    /// part 9; LOOP-I5's wrap exception).
    pub const LANDED: Name = Name::new("loop.landed");
    // The brief's `cut` comes with the run of a kept program (CARRY-SEAT, G60): not declared yet.
    pub const RECEIPTS: [Name; 7] = [
        STEP_CLOSED,
        HEALED,
        PARKED,
        RESTED,
        DECLINED,
        STEP_OPENED,
        LANDED,
    ];
    // Error words (the brief's `loop.reply_unreadable` and `loop.no_model` are not declared: an unhealed reply is a
    // closed step whose try parks, and a model-routing refusal parks the try; neither is a refusal of this pack's).
    /// An input or a stored row does not read as its form.
    pub const UNREADABLE: Name = Name::new("loop.unreadable");
    /// No Code Mode entry or no proved agent for this seat: nothing of the program ran.
    pub const PROGRAM_NOT_CARRIED: Name = Name::new("loop.program_not_carried");
    /// The try names no row it was made from (no wake with a cause and no child's prompt): a step is written from
    /// the message it was made from, so none can be written.
    pub const NO_SOURCE: Name = Name::new("loop.no_source");
    /// The step's request may have left and its end is not known (model-routing's `model.not_confirmed`, an answer
    /// not at hand, or a try that was to send it and closed nothing): it is not sent again, and the run fails.
    pub const NOT_CONFIRMED: Name = Name::new("loop.not_confirmed");
    /// The view shows no text of the row the step is written from (the waking message, a task, a child's prompt):
    /// the model is not called, and the run fails.
    pub const CAUSE_NOT_SHOWN: Name = Name::new("loop.cause_not_shown");
    /// What a step closed with no request sent waits on: a row its request is made from changed after the step
    /// opened, and the next try opens the next step from the rows as they stand (a name in the stored step only).
    pub const REQUEST_CHANGED: Name = Name::new("loop.request_changed");
    /// A child's run names a version of its definition that the view does not show: its instructions cannot ride,
    /// so the model is not called, and the run fails. The same for a run of a facet that is not to be had whole, or
    /// whose models do not admit the one it is asked to run on.
    pub const DEFINITION_NOT_SHOWN: Name = Name::new("loop.definition_not_shown");
    /// A step of a carried program names a verb of this pack's own: the step gives its work up with it, before any forward.
    pub const CARRY_OWN_PACK: Name = Name::new("loop.carry_own_pack");
    pub const ERRORS: [Name; 7] = [
        UNREADABLE,
        PROGRAM_NOT_CARRIED,
        NO_SOURCE,
        NOT_CONFIRMED,
        CAUSE_NOT_SHOWN,
        DEFINITION_NOT_SHOWN,
        CARRY_OWN_PACK,
    ];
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
    /// model-routing's read of the offers a call would be tried at, with the context room of each. This pack asks for no
    /// power over it: where a holder on the way has none, the window of the model is not known.
    pub const MODEL_OFFERS: Name = Name::new("model.offers");
    pub const MODEL_ATTEMPT_FREE_UNKEPT: Name = Name::new("model.attempt.free.unkept");
    /// No paid attempt is among them (`model.attempt.paid`, `.unkept`): until a request is journalled before its send
    /// (the core's c-sendmark-1), this seat asks no route paid by use (the chief's order B1).
    pub const MODEL_CALL_POWERS: [Name; 3] =
        [MODEL_GENERATE_UNKEPT, MODEL_BIND, MODEL_ATTEMPT_FREE_UNKEPT];
    /// model-routing's words (its names, `words` and `words::failure`) that say its call SENT NOTHING and that a
    /// wait may change: no offer bound, every offer or the asked one resting, an offer changed while held, a limit
    /// of the provider's, nothing left this machine, a route not admitted. Only these park a try.
    pub const MODEL_LEFT_NOTHING: [&str; 8] = [
        "model.no_offer",
        "model.all_cooling",
        "model.offer_cooling",
        "model.offer_changed",
        "model.failure.rate_limited",
        "model.failure.quota_spent",
        "model.failure.not_sent",
        "model.failure.route_refused",
    ];
    /// model-routing's words for a failure the provider ANSWERED that a wait may change: an outage (`server_error`,
    /// `empty`) or a sign-in (`auth`, `seat_signed_out`). The end is known (the provider answered), so the strict
    /// rule does not hold them: the try parks on `loop.retry_waits` and the run waits it out (the lead's ruling A1;
    /// the owner's ruling of 28 Nov: no limit on approved work).
    pub const MODEL_WAITED_OUT: [&str; 4] = [
        "model.failure.server_error",
        "model.failure.empty",
        "model.failure.auth",
        "model.failure.seat_signed_out",
    ];
    /// model-routing's sentences (its `walk.rs` and `attempt.rs`) that say a `model.failure.timeout` STARTED NO
    /// REQUEST: the deadline had passed at the bind or at the attempt, or every offer rests past it. Such a timeout
    /// is no unknown outcome (the lead's ruling A2); any other timeout came after a send and stays not confirmed.
    pub const MODEL_TIMEOUT_SENT_NOTHING: [&str; 2] =
        ["no request was started", "rests past the call's deadline"];
    /// model-routing's words whose end IS known and that no wait changes: the request itself failed (its
    /// `AfterFailure::EndCall`), or the call cannot be made as asked. The step closes failed with the word. Every
    /// other word of model-routing's (`model.not_confirmed`, a cut after the send, a timeout after a send, a word
    /// this build does not know) is an end NOT KNOWN: the step closes not confirmed.
    pub const MODEL_FAILED: [&str; 18] = [
        "model.failure.invalid_request",
        "model.failure.context_exceeded",
        "model.failure.content_filtered",
        "model.failure.unsupported",
        "model.offer_paid_by_use",
        "model.offer_not_paid_by_use",
        "model.paid_not_carried",
        "model.quote_below_cost",
        "model.unpaid",
        "model.schema_not_met",
        "model.voice_not_served",
        "model.answer_kept",
        "model.offer_not_bound",
        "model.over_bound",
        "model.unreadable",
        "model.row_invalid",
        "model.no_such_row",
        "model.no_such_verb",
    ];
    /// model-routing's report of one healed reply (`HealReport { model, repairs }`): a seat's power, held so each
    /// heal is counted against the model that wrote the reply.
    pub const MODEL_HEAL_REPORT: Name = Name::new("model.heal.report");
    /// context-board's read of a frame that keeps none: the window's board, state only.
    pub const BOARD_FRAME_PEEK: Name = Name::new("board.frame.peek");
    /// agent-definitions' read of one version of a definition: a child's or resident's instructions (the window's prefix).
    pub const AGENTDEF_GET: Name = Name::new("agentdef.get");
    /// agent-definitions' read of a resident agent's bound definition and version.
    pub const AGENTDEF_SEAT_OF: Name = Name::new("agentdef.seat_of");
    /// agent-definitions' refusal when no definition at the call's place names the resident agent.
    pub const AGENTDEF_NO_SUCH_AGENT: Name = Name::new("agentdef.no_such_agent");
    /// agent-definitions' read of what a run was started with, under the power of [`AGENTDEF_GET`]: a forked child's
    /// effective instructions, models and tool connectors.
    pub const AGENTDEF_RESOLVE: Name = Name::new("agentdef.resolve");
    /// agent-definitions' read of what a run of an active facet is given, under the power of [`AGENTDEF_GET`].
    pub const AGENTDEF_FACET_RESOLVE: Name = Name::new("agentdef.facet.resolve");
    /// context-folding's read of a run's standing fold epoch and window plan.
    pub const FOLD_WINDOW: Name = Name::new("fold.window");
    /// The Gate's word for a verb no installed pack declares: an agent-definitions from before that read, or none.
    pub const NO_SUCH_VERB: Name = Name::new("gate.no_such_verb");
    /// Grant's word when a caller on the way lacks the power for a nested call.
    pub const MISSING_POWER: Name = Name::new("grant.missing_power");
    /// The Gate's word when an active child run cut omits a verb.
    pub const RUN_NARROWED: Name = Name::new("gate.run_narrowed");
    /// The tools pack's read of its servers and their tools. This pack's own Grant does not ask for its power: the
    /// catalogue is read where the Owner gave it to every holder on the way, and is no candidate anywhere else.
    pub const TOOLS_CATALOG: Name = Name::new("tools.catalog");
    /// recall's ask: what the vault holds that bears on the new turn (the window's MEMORIES).
    pub const RECALL_ASK: Name = Name::new("recall.ask");
    /// Code Mode's read of a program: a plan of recall's that holds one runs it as whoever asked, and in a run's window
    /// that is the agent, the pack that runs it, and this one.
    pub const CODEMODE_VIEW: Name = Name::new("codemode.view");
    pub const CODEMODE_EXECUTE: Name = Name::new("codemode.execute");
    pub const CODEMODE_RESUME: Name = Name::new("codemode.resume");
    pub const NOTES_LIST: Name = Name::new("notes.list");
    /// A wake caused by an edit request on a note: the delivery names ids alone, and the step is written from the note.
    pub const NOTES_EDIT_DELIVERY: Name = Name::new("notes.edit_delivery");
    /// The power that reads an edit request and the note's live head.
    pub const NOTES_BRIEF_VIEW: Name = Name::new("notes.brief.view");
    pub const NOTES_EDIT_REQUEST_READ: Name = Name::new("notes.edit_request.read");
    pub const NOTES_EDIT_REQUEST_ANSWER: Name = Name::new("notes.edit_request.answer");
    /// Under the power of [`NOTES_EDIT`].
    pub const NOTES_EDIT_REQUEST_APPLY: Name = Name::new("notes.edit_request.apply");
    pub const NOTES_EDIT: Name = Name::new("notes.edit");
    pub const NOTES_SUGGEST: Name = Name::new("notes.suggest");
    /// Under the power of [`NOTES_BRIEF_VIEW`].
    pub const NOTES_SUGGESTION_LIST: Name = Name::new("notes.suggestion.list");
    /// The notes pack's words for a settlement that wrote nothing and that other words, or an answer, may still make:
    /// the passage is gone, or the text given is empty, too long or past a limit of the note.
    pub const NOTES_MAY_BE_SAID_ANEW: [Name; 4] = [
        Name::new("notes.suggestion_stale"),
        Name::new("notes.anchor_invalid"),
        Name::new("notes.refused_by_rule"),
        Name::new("notes.too_long"),
    ];
    /// The notes pack's word for a request that waits no more.
    pub const NOTES_REQUEST_SETTLED: Name = Name::new("notes.request_settled");
    /// The notes pack's word for what a request does not allow: here, what its run may not ask for.
    pub const NOTES_NOT_ALLOWED: Name = Name::new("notes.not_allowed");
    // NAMES[tasks]: a wake caused by a task's fact; the step is written from the task's entity.
    pub const TASKS_FACT: Name = Name::new("tasks.fact");
    /// CHOICE[LOOP-role]: the role of `model.roles` our own agents' turns are bound to (`model-routing` names
    /// `chat` and `compaction`; the agent's definition does not name a role yet).
    pub const MODEL_ROLE: &str = "chat";
    /// Talk's read verbs used to validate a room wake's turn and branch.
    pub const TALK_READ_ROOM: Name = Name::new("talk.read.room");
    pub const TALK_READ_TURN: Name = Name::new("talk.read.turn");
    pub const TALK_READ_SPAN: Name = Name::new("talk.read.span");
    /// Also reached by a one-try program at the door.
    pub const NOTES_CREATE: Name = Name::new("notes.create");
    pub const TALK_TURN_POST: Name = Name::new("talk.turn.post");
    /// The author of a turn names the facet they spoke as; under the power of [`TALK_TURN_POST`].
    pub const TALK_TURN_STAMP_FACET: Name = Name::new("talk.turn.stamp_facet");
}

#[cfg(test)]
mod tests;

/// Every form this pack's declaration names, once each, with its Rust type (the FormWalker seam): a host that links
/// the pack reads and writes its verbs' arguments as text at the door through it. The two forms of nothing are `()`.
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    use forms::names as n;
    use forms::*;
    w.form::<StepRow>(n::STEP);
    w.form::<StepsAsked>(n::STEPS_ASKED);
    w.form::<StepsShown>(n::STEPS_SHOWN);
    w.form::<MomentAt>(n::MOMENT);
    w.form::<()>(n::NOTHING);
    w.form::<WindowAsked>(n::WINDOW_ASKED);
    w.form::<Window>(n::WINDOW);
    w.form::<()>(n::SEAT_NOTHING);
    w.form::<SeatDescribed>(n::SEAT_DESCRIBED);
    w.form::<SeatRun>(n::SEAT_RUN);
    w.form::<SeatEnded>(n::SEAT_ENDED);
    w.form::<SeatNote>(n::SEAT_NOTE);
    w.form::<SeatNoted>(n::SEAT_NOTED);
    w.form::<TryAsked>(n::TRY_ASKED);
    w.form::<TryDone>(n::TRY_DONE);
    w.form::<body::carry::CarriedCall>(n::CARRIED);
}
