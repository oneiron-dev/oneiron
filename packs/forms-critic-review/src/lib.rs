//! The forms of `attribution.reliability`, as `critic-review` asks it: how a critic or an executor did, as an estimate
//! and the runs under it. Every other crate that sends or reads one names this crate: `pack-critic-review` is the
//! publisher, and no other crate spells a type of it. Postcard, the fields and the cases in the order written here.
//! `attribution.reliability` is `pack-outcome-attribution`'s: that pack publishes its forms here, beside the pack that
//! asks for them.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).
//!
//! The kinds of row `pack-critic-review` keeps are in [`kinds`]: a pack that hears or reads one names the constant. To
//! name a kind loads nothing, so a pack may still hear a kind of a pack that is not installed.

use core_pack_api::base::fingerprint::Id;
use serde::{Deserialize, Serialize};

/// The kinds of row `critic-review` keeps: each a derived table of the pack's own, read by the readers of its sources.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One review of one reviewed row: the critics asked, their lenses, the text they were told.
    pub const REVIEW: Name = Name::new("critic.review");
    /// One critic's finding on the reviewed work: what, where, how severe, how sure.
    pub const FINDING: Name = Name::new("critic.finding");
    /// The verdict, the findings it joined and ranked, the weight used for each critic and its source.
    pub const TRIAGE: Name = Name::new("critic.triage");
    /// What became of the reviewed work, with its anchor.
    pub const OUTCOME: Name = Name::new("critic.outcome");
    /// The reviews of one reviewed row: that row's fingerprint, `/`, the review's id. Ids only.
    pub const REVIEW_OF: Name = Name::new("critic.review_of");
    /// One row for each finding written for a review: the review's id, `/`, the finding's id. Ids only, written
    /// once with the finding: the count of these rows is the count of the review's findings on every machine.
    pub const FINDING_ID: Name = Name::new("critic.finding_id");
}

/// `attribution.reliability`'s question: the estimate of one executor (an agent, a model, a critic's definition) at
/// one type of work (`task-types`' `Placed::type_id`), over every skill.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReliabilityAsked {
    pub executor: Id,
    /// `None`: `task-types` placed the work in no type.
    pub work_type: Option<Id>,
}

/// `attribution.reliability`'s answer: the Beta form's two parameters in thousandths and the outcomes counted. All
/// three are 0 when the caller is shown no judgment of that executor at that type: no estimate, not the prior.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReliabilityAnswer {
    pub alpha_milli: u64,
    pub beta_milli: u64,
    pub runs: u64,
}
