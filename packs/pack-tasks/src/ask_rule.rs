//! The ask's rule: its form (options with `then`, `rec` with one line of why, `default`, until), whose words count,
//! and when and how it settles (the first answer, all of a set, at least N; a collection settles only on counted
//! words). Pure: values in, values out.
// PORTED FROM crates/oneiron/src/task_verb/ask_types.rs, ask_types/, ask_settlement.rs, ask_settlement/ and ask_guard.rs @ fc850abbb26

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// One option of an ask: its stable id and what happens next if it is picked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskOption {
    pub id: String,
    pub then: String,
}

/// The option the asker recommends, with one line of why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rec {
    pub option: String,
    pub why: String,
}

/// The asker's branch when nobody answers by "until": never an approval.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum DefaultBranch {
    Proceed,
    Hold,
    AskMe,
}

/// How an ask's words decide it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Decide {
    /// The first counted word decides.
    First,
    /// Decided as `answer` when every one asked gave it; any other counted word decides it is not.
    All { answer: String },
    /// Decided as `answer` when at least `count` of those asked gave it.
    AtLeast { count: u16, answer: String },
}

/// The form of an ask.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskSpec {
    /// The question.
    pub what: String,
    pub options: Vec<AskOption>,
    pub rec: Option<Rec>,
    /// Who is asked. Each counts once.
    pub who: Vec<Id>,
    /// With no `decide`: how many counted words a collection needs (0 reads as every one asked).
    pub need: u16,
    pub decide: Option<Decide>,
    pub until: Option<Moment>,
    pub default: DefaultBranch,
    /// A consult: the answer is evidence, or "I cannot tell"; at "until" it settles as "no answer came".
    pub consult: bool,
}

/// The ceilings of an ask's form, which no Setting lifts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AskLimits {
    pub options: usize,
    pub asked: usize,
    pub text_bytes: usize,
    pub option_id_bytes: usize,
}

/// The ceilings in force.
pub const ASK_LIMITS: AskLimits = AskLimits { options: 16, asked: 256, text_bytes: 4_096, option_id_bytes: 64 };

/// Why an ask's form does not hold together; `why` is one plain sentence with no word of the ask's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskFault {
    pub why: String,
}

/// Checks the form of an ask against the rule and the ceilings.
pub fn check(_spec: &AskSpec, _limits: &AskLimits) -> Result<(), AskFault> {
    todo!("pure module B: the ask's rule")
}

/// One word on an ask, as the rule reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WordSeen {
    /// The answer's own row id.
    pub id: Id,
    pub by: Id,
    pub option: String,
    pub at: Moment,
}

/// How an ask settled. It holds no go for any effect.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Settled {
    Decided { option: String },
    /// No rule: the counted words, by person, once they met the need.
    Collected { words: Vec<(Id, String)> },
    /// The cutoff came first: the asker's default branch.
    ByDefault { branch: DefaultBranch },
    /// A consult's cutoff: no answer came.
    NoAnswer,
}

/// True when `who` is one of those the ask names.
pub fn may_answer(_spec: &AskSpec, _who: Id) -> bool {
    todo!("pure module B: the ask's rule")
}

/// The counted words: of each one asked the earliest word (by moment, then by row id) that names an option of the
/// ask. A word of someone not asked, a second word of one person and a word for no option are not counted.
pub fn counted(_spec: &AskSpec, _words: &[WordSeen]) -> Vec<WordSeen> {
    todo!("pure module B: the ask's rule")
}

/// The settlement the words give, with the ids of the answers that settled it; `None` while the rule is not met.
/// The same words give the same settlement in any order.
pub fn settle(_spec: &AskSpec, _words: &[WordSeen]) -> Option<(Settled, Vec<Id>)> {
    todo!("pure module B: the ask's rule")
}

/// The settlement at "until" when the rule was not met: the asker's default branch, or for a consult "no answer
/// came".
pub fn cut_off(_spec: &AskSpec) -> Settled {
    todo!("pure module B: the ask's rule")
}
