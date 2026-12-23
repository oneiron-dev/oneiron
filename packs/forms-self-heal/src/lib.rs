//! The forms of `heal.issues.list`, the read of filed issues: what blocks an agent, the fix a report proposes, an
//! issue as it is shown. Every other crate that sends or reads one names this crate: `pack-self-heal` is the
//! publisher, and no other crate spells a type of it. Postcard, the fields and the cases in the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).
//!
//! The kinds of row `pack-self-heal` keeps are in [`kinds`]: a pack that hears or reads one names the constant. To
//! name a kind loads nothing, so a pack may still hear a kind of a pack that is not installed.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// The kinds of row `self-heal` keeps. `CASE` and `ISSUE` are Entities of Memory's (content); every other kind is a
/// plain table of the pack's own, named as the kind, that holds ids, numbers, typed values and states and no word of
/// the vault.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One typed observation: no text field (the owner's ruling of 14 Oct 2026). Stays on the machine that observed
    /// it (design choice 6). Keyed by its id, or under the case it names.
    pub const DIAGNOSTIC: Name = Name::new("heal.diagnostic");
    /// One failed try: an Entity of Memory's, made from the task's entity, so it goes with the task's erase.
    pub const CASE: Name = Name::new("heal.case");
    /// A filed problem: an Entity of Memory's with a text document (the note).
    pub const ISSUE: Name = Name::new("heal.issue");
    /// The link: this act or proposal mends this case, issue or diagnostic. Keyed under what it mends.
    pub const REPAIR: Name = Name::new("heal.repair");
    /// A person's word on one finding: a real fault, or not. Keyed under the finding.
    pub const LABEL: Name = Name::new("heal.label");
    /// A finding about a person or an agent (and its close): a row under that one's id, so it goes with their erase,
    /// read by the readers of the case it is kept under, else by anyone in its place (its place's anchor).
    pub const DIAGNOSTIC_OF_ACTOR: Name = Name::new("heal.diagnostic_of_actor");
    /// One anchor row per place a finding about an actor was filed at, holding nothing: read by anyone in the place,
    /// it is the source that makes such a finding the place's.
    pub const PLACE: Name = Name::new("heal.place");
}

/// What blocks an agent (the old `BlockedCategory`), and the design's `other` for a filed issue.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueCategory {
    Tool,
    Permission,
    Context,
    Environment,
    /// New in the design (the brief's section 2); the old blocked report had four.
    Other,
}

/// A proposed fix: a problem and a fix, each a report text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedFix {
    pub problem: String,
    pub fix: String,
}

/// An issue's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IssueState {
    Open,
    /// The reporter took it back.
    Withdrawn,
    /// A diagnoser closed it as no fault.
    NoFault,
}

/// `heal.issue.close` (the reporter withdraws it) and `heal.issue.dismiss` (a diagnoser closes it as no fault).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueRef {
    pub issue: Id,
}

/// `heal.issues.list`: the issues at the call's place the caller may read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssuesArgs {
    pub subject: Option<String>,
    pub state: Option<IssueState>,
}

/// One issue as a read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueSeen {
    pub issue: Id,
    pub category: IssueCategory,
    pub subject: String,
    pub note: String,
    pub fix: Option<ProposedFix>,
    pub refs: Vec<String>,
    pub reporter: Id,
    pub state: IssueState,
    pub follows: Option<Id>,
    /// A blocked report's task and try.
    pub task: Option<Id>,
    pub try_id: Option<Id>,
    pub filed_at: Moment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Issues {
    pub issues: Vec<IssueSeen>,
}

impl IssueCategory {
    pub const ALL: [IssueCategory; 5] = [
        Self::Tool,
        Self::Permission,
        Self::Context,
        Self::Environment,
        Self::Other,
    ];

    pub const fn word(self) -> &'static str {
        match self {
            Self::Tool => "tool",
            Self::Permission => "permission",
            Self::Context => "context",
            Self::Environment => "environment",
            Self::Other => "other",
        }
    }

    pub fn from_word(word: &str) -> Option<IssueCategory> {
        Self::ALL.into_iter().find(|c| c.word() == word)
    }
}
