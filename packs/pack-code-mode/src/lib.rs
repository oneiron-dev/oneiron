//! The **code mode** pack (`pack-code-mode`): an agent does its work by writing a program, and the program calls
//! the vault's verbs as functions. The program is a guest of the core's runner port; each import it asks is a verb
//! of the catalogue, called by this body as one nested act through the Gate and journalled as a `codemode.call`
//! row of the run. A host adds it with [`declaration`] and [`body`]. Every name the pack declares is a constant here.
//!
//! The pure parts ported ahead of the first build are the modules below `forms`; `PORTED.md` says what each stands for.

mod body;
mod declaration;
pub mod forms;

pub mod call_journal;
pub mod caller_surface;
pub mod checker;
pub mod python_screen;
pub mod reach_evidence;
pub mod script_program;
pub mod typed_prepare;

#[cfg(test)]
mod tests;

pub use body::{CodeModeBody, call_key, end_key};
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("codemode");

/// Its kinds. A run is a Record of Memory's (its text is the program); its calls and its end are rows of tables of
/// its own written FROM the run's record: shown to the run's readers and taken with its erase.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One run: the program's text, where it came from, its input, its imports, its clock and seed.
    pub const RUN: Name = Name::new("codemode.run");
    /// One settled call of a run (key `<run>/c/<number>`): its number, the verb, the request's identity, the answer.
    pub const CALL: Name = Name::new("codemode.call");
    /// A run's end (key `<run>/end`): its state and any output.
    pub const RESULT: Name = Name::new("codemode.result");
}

/// Its verbs. The power of each is its own name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Run a program: input `ExecuteInput`, output `RunAnswer`.
    pub const EXECUTE: Name = Name::new("codemode.execute");
    /// Run a run's stored program again from its journal: input `RunNamed`, output `RunAnswer`.
    pub const RESUME: Name = Name::new("codemode.resume");
    /// Cancel a run that has not ended: input `RunNamed`, output `RunStatus`.
    pub const CANCEL: Name = Name::new("codemode.cancel");
    /// Where a run is: input `RunNamed`, output `RunStatus`. CHOICE[CMODE-7]: declared for #8194.
    pub const STATUS: Name = Name::new("codemode.status");
    /// A stretch of a finished run's output: input `ResultRead`, output `ResultSlice`.
    pub const RESULT_READ: Name = Name::new("codemode.result.read");
    /// A stretch of a run's settled calls, each with how it was answered: input `CallsRead`, output `CallsSlice`.
    pub const CALLS_READ: Name = Name::new("codemode.calls.read");
    /// Read sources and evaluate blocks for the caller, keeping nothing: input `ViewArgs`, output `Viewed`.
    pub const VIEW: Name = Name::new("codemode.view");
}

/// Its Settings.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// RISKY (ruling (a)): on, code from outside the vault does not run before a reviewer's yes. Off by default.
    pub const OUTSIDE_CODE_REVIEW: Name = Name::new("codemode.outside_code.review");
    /// Monotonic budget of one whole program, including its imports, in milliseconds. Not set by default: a program
    /// ends by itself.
    pub const RUN_DEADLINE_MS: Name = Name::new("codemode.run_deadline_ms");
    /// A type check gives feedback and refuses nothing (`feedback`).
    pub const TYPECHECK: Name = Name::new("codemode.typecheck");
    /// Detail in MCP setup by verb branch: names, lines or full input forms.
    pub const SETUP_DETAIL: Name = Name::new("codemode.setup_detail");
    /// Maximum bytes of finished run output kept inline. Larger output goes into a blob.
    /// `journal_marker` always withholds the call answer from the journal, regardless of size.
    pub const RESULT_INLINE_BYTES: Name = Name::new("codemode.result.inline_bytes");
    /// Bytes of text around a hit when a kept result is searched.
    pub const RESULT_SEARCH_CONTEXT_BYTES: Name = Name::new("codemode.result.search_context_bytes");
}

/// The one effect its writes reach: the rows of runs change. Unguarded: every loss is reached through a called
/// verb and judged there.
pub const EFFECT_ROWS: Name = Name::new("codemode.rows");

/// The words of its refusals.
pub mod words {
    use core_pack_api::base::register::Name;
    /// A call of the program differs from the journal's entry at its number: the run stops.
    pub const DIVERGED: Name = Name::new("codemode.diverged");
    /// No run by that id is shown to the caller at the call's place (#8194: a run the caller may not see is missing).
    pub const UNKNOWN_RUN: Name = Name::new("codemode.unknown_run");
    /// The run is shown, but it is not the caller's to resume or cancel.
    pub const NOT_YOUR_RUN: Name = Name::new("codemode.not_your_run");
    /// The run has ended: it has no next try.
    pub const RUN_ENDED: Name = Name::new("codemode.run_ended");
    /// The run has not finished: it has no output to read.
    pub const NO_RESULT: Name = Name::new("codemode.no_result");
    /// The program trapped, ran out of budget, or the runner's answer did not read.
    pub const PROGRAM_FAILED: Name = Name::new("codemode.program_failed");
    /// Code from outside the vault while `codemode.outside_code.review` is on: it waits on a reviewer.
    pub const REVIEW_NEEDED: Name = Name::new("codemode.review_needed");
    /// The arguments do not read as the verb's input form, or the program is no text.
    pub const INPUT_UNREADABLE: Name = Name::new("codemode.input_unreadable");
    /// The body was called with a name that is none of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("codemode.no_such_entry");
    /// The program failed preparation. Before deciding whether to wait for review, the body screens
    /// every Python program, including the Owner's own, for `eval`, `exec`, dynamic flow and calls
    /// the profile cannot resolve.
    pub const SCRIPT_REFUSED: Name = Name::new("codemode.script_refused");
    pub const ERROR_ALL: &[Name] = &[DIVERGED, UNKNOWN_RUN, NOT_YOUR_RUN, RUN_ENDED, NO_RESULT, PROGRAM_FAILED, REVIEW_NEEDED, INPUT_UNREADABLE, NO_SUCH_ENTRY, SCRIPT_REFUSED];
}

/// The purposes of its fingerprints.
pub mod purposes {
    use core_pack_api::base::Purpose;
    /// A program's seed, from the act that runs it and, in a view, its place among the sources.
    pub const RUN_SEED: Purpose = Purpose::new("codemode.run_seed");
}

/// Every form the declaration names, with its Rust type: the door reads the verbs' arguments as JSON through them.
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    use forms::{CallsRead, CallsSlice, ViewArgs, Viewed};
    use forms::{ExecuteInput, ResultRead, ResultSlice, RunAnswer, RunNamed, RunStatus, names};
    w.form::<ExecuteInput>(names::EXECUTE);
    w.form::<RunNamed>(names::RUN_NAMED);
    w.form::<RunAnswer>(names::RUN_ANSWER);
    w.form::<forms::CheckerRequest>(names::CHECKER_REQUEST);
    w.form::<forms::TypeDiagnostics>(names::TYPE_DIAGNOSTICS);
    w.form::<RunStatus>(names::RUN_STATUS);
    w.form::<ResultRead>(names::RESULT_READ);
    w.form::<ResultSlice>(names::RESULT_SLICE);
    w.form::<CallsRead>(names::CALLS_READ);
    w.form::<CallsSlice>(names::CALLS_SLICE);
    w.form::<ViewArgs>(names::VIEW);
    w.form::<Viewed>(names::VIEWED);
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> CodeModeBody {
    CodeModeBody::new()
}
