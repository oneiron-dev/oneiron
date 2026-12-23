//! The forms of the pack: the input and output of `egress.judge` and the row `egress.help`. Every form is postcard,
//! fields in the order written; a field is only ever added at the end, with a default. Those that another pack sends or
//! reads are written in the crate `forms-egress-policy`, which every such pack names.

use core_pack_api::base::register::Name;
use core_pack_api::rows::store::RowKey;
pub use forms_egress_policy::{HelpRow, JudgeArgs, Tier, Verdict};
use serde::{Deserialize, Serialize};

/// The names of the forms, as the declaration names them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const JUDGE_ARGS: Name = Name::new("egress.form.judge_args");
    pub const VERDICT: Name = Name::new("egress.form.verdict");
    pub const HELP_READ_ARGS: Name = Name::new("egress.form.help_read_args");
    pub const HELP_ROWS: Name = Name::new("egress.form.help_rows");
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

/// The input of `egress.help.read`: the key of a row of `egress.help`, or the key of the judged row (`about`) whose help
/// rows are asked for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelpReadArgs {
    pub key: RowKey,
}
