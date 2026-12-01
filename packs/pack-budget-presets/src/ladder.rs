// PORTED FROM crates/oneiron-model/src/llm/budget/ladders.rs @ fc850abbb26
//! Which level of a line is newly passed. Pure: values in, a step out.
//!
//! Kept from the old file: the share is used plus reserved (here spent plus held, saturating) over the limit, in
//! whole percent rounded down, at most 100, a limit of zero is 100 (`ledger.rs::percent_used`); a level fires when the
//! share is at or above it; a level fires ONCE (the fired set; here the rows of `budget.told`, keyed by line and
//! period, so each line owns its set, as each old row owned its own); levels fire lowest first; a level with no words
//! (the old `Silent50`) fires all the same and gives no words. Changed by the brief: when one step passes two levels
//! the higher one's words are given (the old ladder queued both); a mark measured against another cap and above the
//! present share is removed (the cap was raised), as the trial's `climb` reset its rungs at a new cap.

use core_pack_api::decls::setting::Value;
use std::collections::BTreeMap;

/// Who a level tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tells {
    Nobody,
    /// The working agent: the level's words as a note on its next turn.
    Agent,
    /// The agent and the payer (the payer by one notice that is no ask). CHOICE[payer-told].
    AgentAndPayer,
}

impl Tells {
    const NOBODY: &'static str = "nobody";
    const AGENT: &'static str = "agent";
    const AGENT_AND_PAYER: &'static str = "agent_and_payer";

    fn word(self) -> &'static str {
        match self {
            Tells::Nobody => Self::NOBODY,
            Tells::Agent => Self::AGENT,
            Tells::AgentAndPayer => Self::AGENT_AND_PAYER,
        }
    }

    fn of(word: &str) -> Option<Tells> {
        [Tells::Nobody, Tells::Agent, Tells::AgentAndPayer].into_iter().find(|t| t.word() == word)
    }
}

/// One entry of `budget.levels`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Level {
    /// A share of the cap in percent, 0 to 100.
    pub share: u8,
    /// The level's word: `plan` and `land` have words of the pack's; another word gives none.
    pub word: String,
    pub tells: Tells,
}

impl Level {
    pub fn new(share: u8, word: &str, tells: Tells) -> Level {
        Level { share, word: word.to_owned(), tells }
    }

    /// The level's words for the agent: the pack's file of that word, when the level tells the agent.
    pub fn words(&self) -> Option<&'static str> {
        if self.tells == Tells::Nobody {
            return None;
        }
        match self.word.as_str() {
            "plan" => Some(crate::texts::PLAN),
            "land" => Some(crate::texts::LAND),
            _ => None,
        }
    }

    fn to_value(&self) -> Value {
        let map = [
            ("share".to_owned(), Value::Int(i64::from(self.share))),
            ("word".to_owned(), Value::Text(self.word.clone())),
            ("tells".to_owned(), Value::Text(self.tells.word().to_owned())),
        ];
        Value::Map(map.into_iter().collect())
    }
}

/// The default of `budget.levels`: the old ladder's three thresholds (`BudgetThreshold::{Silent50, Plan80, Land95}`).
pub fn default_levels() -> Vec<Level> {
    vec![Level::new(50, "quiet", Tells::Nobody), Level::new(80, "plan", Tells::Agent), Level::new(95, "land", Tells::AgentAndPayer)]
}

pub fn levels_value(levels: &[Level]) -> Value {
    Value::List(levels.iter().map(Level::to_value).collect())
}

/// Reads `budget.levels`, lowest share first. Refused (with why) when an entry is not a share of 0 to 100 with a
/// word and a known `tells`, or when two entries name one share (their marks would be one row).
pub fn read_levels(value: &Value) -> Result<Vec<Level>, String> {
    let Value::List(entries) = value else { return Err("the levels are not a list".into()) };
    let mut by_share = BTreeMap::new();
    for entry in entries {
        let Value::Map(map) = entry else { return Err("a level is not a map".into()) };
        let share = match map.get("share") {
            Some(Value::Int(n)) => u8::try_from(*n).ok().filter(|s| *s <= 100),
            _ => None,
        };
        let Some(share) = share else { return Err("a level's share is not a whole percent from 0 to 100".into()) };
        let Some(Value::Text(word)) = map.get("word") else { return Err(format!("the level at {share} has no word")) };
        let tells = match map.get("tells") {
            Some(Value::Text(t)) => Tells::of(t),
            _ => None,
        };
        let Some(tells) = tells else { return Err(format!("the level at {share} names nobody, agent or agent_and_payer")) };
        if by_share.insert(share, Level { share, word: word.clone(), tells }).is_some() {
            return Err(format!("two levels at {share}"));
        }
    }
    Ok(by_share.into_values().collect())
}

/// Held plus spent as a share of the cap: whole percent, rounded down, at most 100; a cap of zero is 100.
pub fn percent_used(used: u64, cap: u64) -> u8 {
    if cap == 0 {
        return 100;
    }
    let share = u128::from(used).saturating_mul(100) / u128::from(cap);
    share.min(100) as u8
}

/// A mark that stands: the level's share and the cap it was measured against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    pub share: u8,
    pub cap: u64,
}

/// What one moment does to one line's levels.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Step {
    /// The levels newly passed, lowest first: each gets a mark.
    pub passed: Vec<u8>,
    /// The words of the highest newly passed level that has words.
    pub words: Option<&'static str>,
    /// Some newly passed level tells the payer.
    pub payer_told: bool,
    /// Marks measured against another cap and above the present share: removed.
    pub removed: Vec<u8>,
    /// Marks measured against another cap and at or below the present share: kept, measured again at this cap.
    pub remeasured: Vec<u8>,
}

impl Step {
    pub fn is_empty(&self) -> bool {
        self.passed.is_empty() && self.removed.is_empty() && self.remeasured.is_empty()
    }
}

/// The step at a moment: the line's held and spent against its cap, the levels in force and the marks that stand.
pub fn step(levels: &[Level], held: u64, spent: u64, cap: u64, marks: &[Mark]) -> Step {
    let share = percent_used(held.saturating_add(spent), cap);
    let mut out = Step::default();
    for mark in marks.iter().filter(|m| m.cap != cap) {
        if mark.share > share { out.removed.push(mark.share) } else { out.remeasured.push(mark.share) }
    }
    let stands = |s: u8| marks.iter().any(|m| m.share == s) && !out.removed.contains(&s);
    for level in levels.iter().filter(|l| share >= l.share && !stands(l.share)) {
        out.passed.push(level.share);
        out.words = level.words().or(out.words);
        out.payer_told |= level.tells == Tells::AgentAndPayer;
    }
    out
}
