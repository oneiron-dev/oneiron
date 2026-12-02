//! Ranked search (`recall`): it answers a question with the rows of the vault that bear on it, in order, and says
//! what was left out and why. The one decision it hides: which index reads a question gets at an effort, in which
//! order, and how what they found is blended, checked and cut into one reply.
//!
//! A host adds the pack with [`declaration`] and [`body`]. Every name the pack declares is a constant below. The
//! pure modules are ported rules of the old engine (values in, values out; `PORTED.md`); the body runs them over
//! the rows the view of its act gives.

pub(crate) mod body;
mod declaration;
pub mod forms;

pub mod affect_scores;
pub mod blend_signals;
pub mod budget_cut;
pub mod capability_budget;
pub mod claim_decay;
pub mod document_ladder;
pub mod effort_plan;
pub mod empty_reply;
pub mod evidence_floors;
pub mod linear_blend;
pub mod match_rank;
pub mod next_read_policy;
pub mod ranking_numbers;
pub mod reply_presentation;
pub mod rerank_order;
pub mod scope_filters;
pub mod time_score;
pub mod turn_fold;

#[cfg(test)]
mod tests;

pub use body::RecallBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("recall");

/// The body the core runs after the Gate judged a call.
pub fn body() -> RecallBody {
    RecallBody
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// A ranked search: `forms::AskArgs` in, `forms::Reply` out.
    pub const ASK: Name = Name::new("recall.ask");
    /// One step of an agent's own loop: `forms::StepArgs` in, `forms::Reply` out.
    pub const STEP: Name = Name::new("recall.step");
}

/// Its Setting keys. All are NORMAL (the brief's ruling (a)): none stands before one of the four losses.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The effort when the caller names none: `light`, `medium`, `high`, `xhigh`, `max`.
    pub const EFFORT_DEFAULT: Name = Name::new("recall.effort.default");
    /// The numbers of each effort: walk depth, rerank block, time rounds, policy steps.
    pub const EFFORT_PROFILES: Name = Name::new("recall.effort.profiles");
    /// The deadline of call mode, in milliseconds.
    pub const DEADLINE_CALL: Name = Name::new("recall.deadline_ms.call");
    /// The deadline when the caller names none, in milliseconds.
    pub const DEADLINE_DEFAULT: Name = Name::new("recall.deadline_ms.default");
    /// How many rows a reply serves when the caller names no number.
    pub const ROWS_DEFAULT: Name = Name::new("recall.rows.default");
    /// The reader's budget in tokens by reader (`default` for any other); `none` skips ranked search, 0 cuts nothing.
    pub const READER_BUDGET: Name = Name::new("recall.reader_budget");
    /// The depth of each list in the merge of the word and vector reads.
    pub const FUSION_LIST_DEPTH: Name = Name::new("recall.fusion.list_depth");
    /// The weak and strong floors of a vector score, in hundredths, by space and kind (`default` for any other).
    pub const FLOOR: Name = Name::new("recall.floor");
    /// The half-life of recency in days by kind (`default` for a kind not listed).
    pub const DECAY_HALF_LIFE: Name = Name::new("recall.decay.half_life");
    /// The read-side decay of a claim by its aging class: half-lives in days and the floor in thousandths.
    pub const DECAY_ACCESS: Name = Name::new("recall.decay.access");
    /// The five weights of the blend in thousandths: relevance, recency, salience, confidence, gravity.
    pub const BLEND_WEIGHTS: Name = Name::new("recall.blend.w");
}

/// The words a receipt or a refusal of this pack ends in.
pub mod words {
    use core_pack_api::base::register::Name;
    pub const ABSTAINED: Name = Name::new("recall.abstained");
    pub const DEGRADED: Name = Name::new("recall.degraded");
    pub const SKIPPED: Name = Name::new("recall.skipped");
    /// `recall.partial` (a reply cut at its deadline) is declared once a body can read its act's deadline (RANK-N2):
    /// until then no reply is partial and the word would be one no code ends in.
    pub const RECEIPT: [Name; 3] = [ABSTAINED, DEGRADED, SKIPPED];

    /// An effort no level and not `call`.
    pub const UNKNOWN_EFFORT: Name = Name::new("recall.unknown_effort");
    /// A reply form not among the eight.
    pub const UNKNOWN_FORM: Name = Name::new("recall.unknown_form");
    /// A step's handle that does not read, or a step that needs one with none.
    pub const NO_SUCH_HANDLE: Name = Name::new("recall.no_such_handle");
    /// A deadline of zero milliseconds, or an input past a ceiling of the code.
    pub const INPUT_REFUSED: Name = Name::new("recall.input_refused");
    pub const ERRORS: [Name; 4] = [UNKNOWN_EFFORT, UNKNOWN_FORM, NO_SUCH_HANDLE, INPUT_REFUSED];
}

/// The purposes of the pack's fingerprints.
pub mod purposes {
    use core_pack_api::base::Purpose;
    /// The id of one run: `Id::of(recall.run, [act])`.
    pub const RUN: Purpose = Purpose::new("recall.run");
}
