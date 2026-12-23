//! The forms of `egress`: a text to judge and its verdict, and the row that routes a person to help; and the names of
//! its kinds ([`kinds`]). Every other crate that sends or reads one names this crate: `pack-egress-policy` is the
//! publisher, and no other crate spells a type of it. Postcard, the fields and the cases in the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the kinds `egress` declares. A pack that hears or reads one names it here and spells it nowhere; a
/// name is no more than a name, so the pack that declares it need not be installed.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One row per verdict that routes to help: the judged act's id, the rule's name, the tier, the person concerned
    /// ([`super::HelpRow`]). No text. Heard by `trusted-contact` and `companion-care`. The kind's name is also its
    /// table's name.
    pub const HELP: Name = Name::new("egress.help");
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

/// How grave a route to help is. The tier belongs to the trusted-contact feature, not to `egress`: the owner names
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
