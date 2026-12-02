//! The forms of the pack: the input and output of `egress.judge` and the row `egress.help`. Every form is postcard,
//! fields in the order written; a field is only ever added at the end, with a default.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the declaration names them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const JUDGE_ARGS: Name = Name::new("egress.form.judge_args");
    pub const VERDICT: Name = Name::new("egress.form.verdict");
    pub const HELP_READ_ARGS: Name = Name::new("egress.form.help_read_args");
    pub const HELP_ROWS: Name = Name::new("egress.form.help_rows");
}

/// The input of `egress.judge`: the text the caller will show, as it will show it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JudgeArgs {
    /// The text, whole. It is judged and kept nowhere: not in a row, not in the answer.
    pub text: String,
    /// The row the text comes from, when there is one (a turn, a draft). A verdict that routes to help names it as
    /// the source of its `egress.help` row, so the row is read only by those who may read that one and goes with its
    /// erase. `None`: a route to help writes no row (the verdict still says it).
    pub about: Option<RowKey>,
}

/// What a rule or a pattern says to do when it fires, from the least strict to the strictest (the old ladder of
/// `crates/oneiron/src/policy_model/prompt.rs`, `decision_severity`: allow 0, warn 1, reword 2, route to help 3,
/// block 4, hold 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Action {
    Warn,
    WriteAgain,
    RouteToHelp(Tier),
    Stop,
    Hold,
}

impl Action {
    /// The place on the ladder; equal places keep the rule written first.
    pub const fn strictness(self) -> u8 {
        match self {
            Action::Warn => 1,
            Action::WriteAgain => 2,
            Action::RouteToHelp(_) => 3,
            Action::Stop => 4,
            Action::Hold => 5,
        }
    }

    /// True when the original text is delivered (old `enforce.rs`: a warning and a skipped rule deliver; write
    /// again, stop, route to help and hold do not).
    pub const fn delivers(self) -> bool {
        matches!(self, Action::Warn)
    }

    /// The word a verdict of this action ends in.
    pub const fn word(self) -> Name {
        use crate::words::*;
        match self {
            Action::Warn => WARNED,
            Action::WriteAgain => WRITE_AGAIN,
            Action::RouteToHelp(_) => ROUTE_TO_HELP,
            Action::Stop => STOPPED,
            Action::Hold => HELD,
        }
    }
}

/// How grave a route to help is. The tier belongs to the trusted-contact feature, not to this pack: the owner names
/// a rule imminent, and every other is a concern (old `TrustedContactTier`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Tier {
    Concern,
    Imminent,
}

/// The output of `egress.judge`. No text of the judged content: names of the owner's rules, a word, ids.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verdict {
    /// One of `egress.passed`, `.warned`, `.write_again`, `.route_to_help`, `.stopped`, `.held`, `.not_judged`.
    pub word: Name,
    /// The name of the rule or pattern whose action stands (the strictest; the first written of equals).
    pub rule: Option<String>,
    /// True when the caller may show the original text; false: it shows nothing of it.
    pub deliver: bool,
    /// The names of every pattern that matched, in the order written (a `log` pattern too).
    pub matched: Vec<String>,
    /// The names of every rule and pattern in force that could not be judged.
    pub not_judged: Vec<String>,
    /// The `egress.help` row written for a route to help, when the input named the row the text comes from.
    pub help: Option<RowKey>,
}

/// A row of `egress.help`: written by `egress.judge` for a verdict that routes to help. No text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelpRow {
    /// The judged act.
    pub act: Id,
    /// The name of the rule that routed to help.
    pub rule: String,
    pub tier: Tier,
    /// The person concerned: the one the judged act is for.
    pub person: Id,
}

/// The input of `egress.help.read`: the key of a row of `egress.help`, or the key of the judged row (`about`) whose help
/// rows are asked for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelpReadArgs {
    pub key: RowKey,
}
