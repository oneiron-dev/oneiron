// PORTED FROM crates/oneiron-model/src/llm/budget/ladders.rs @ fc850abbb26
//! Thresholds fire once per line, period and cap. Every newly crossed threshold gets
//! a mark, including silent ones. Only the highest with words speaks to the agent.

use crate::forms::{Passed, Said};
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
    fn word(self) -> &'static str {
        match self {
            Tells::Nobody => "nobody",
            Tells::Agent => "agent",
            Tells::AgentAndPayer => "agent_and_payer",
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
    pub fn says(&self) -> Said {
        match (self.tells, self.word.as_str()) {
            (Tells::Nobody, _) => Said::Nothing,
            (_, "plan") => Said::Plan,
            (_, "land") => Said::Land,
            _ => Said::Nothing,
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

fn payer_level() -> Level {
    Level::new(95, "land", Tells::AgentAndPayer)
}

/// The default thresholds for `budget.levels`.
pub fn default_levels() -> Vec<Level> {
    vec![Level::new(50, "quiet", Tells::Nobody), Level::new(80, "plan", Tells::Agent), payer_level()]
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
        let share = map.get("share").and_then(Value::as_int)
            .and_then(|n| u8::try_from(n).ok())
            .filter(|s| *s <= 100)
            .ok_or("a level's share is not a whole percent from 0 to 100")?;
        let word = map.get("word").and_then(Value::as_text)
            .ok_or_else(|| format!("the level at {share} has no word"))?;
        let tells = map.get("tells").and_then(Value::as_text).and_then(Tells::of)
            .ok_or_else(|| format!("the level at {share} names nobody, agent or agent_and_payer"))?;
        if by_share.insert(share, Level::new(share, word, tells)).is_some() {
            return Err(format!("two levels at {share}"));
        }
    }
    Ok(by_share.into_values().collect())
}

/// An absent, malformed or empty list cannot silence the payer.
// NEED[BUDGET-N5]: a valid list at a person's place can still move the payer's level.
pub fn levels_in_force(value: Option<&Value>) -> Vec<Level> {
    match value.map(read_levels) {
        Some(Ok(levels)) if !levels.is_empty() => levels,
        _ => vec![payer_level()],
    }
}

/// Held plus spent as a share of the cap: whole percent, rounded down, at most 100; a cap of zero is 100.
pub fn percent_used(used: u64, cap: u64) -> u8 {
    if cap == 0 {
        return 100;
    }
    let share = u128::from(used) * 100 / u128::from(cap);
    share.min(100) as u8
}

/// What one moment does to one line's levels.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Step {
    /// The levels newly passed, lowest first: each gets a mark.
    pub passed: Vec<Passed>,
    /// The words of the highest newly passed level that has words.
    pub said: Said,
}

/// The step at a moment: the line's held and spent against its cap, the levels in force, and the shares already
/// told for this line in this period UNDER THIS CAP. A mark of another cap or period decides nothing.
pub fn step(levels: &[Level], held: u64, spent: u64, cap: u64, told: &[u8]) -> Step {
    let share = percent_used(held.saturating_add(spent), cap);
    let mut out = Step::default();
    let mut spoke = None;
    for level in levels.iter().filter(|l| share >= l.share && !told.contains(&l.share)) {
        let said = level.says();
        if said != Said::Nothing {
            out.said = said;
            spoke = Some(out.passed.len());
        }
        out.passed.push(Passed { share: level.share, agent_told: false, payer_owed: level.tells == Tells::AgentAndPayer });
    }
    if let Some(n) = spoke {
        out.passed[n].agent_told = true;
    }
    out
}
