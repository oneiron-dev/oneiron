//! The board's structured goal. Its revision belongs to the project entity, not to the
//! signed history of the seats. A campaign can therefore pin the entity's row version.

use crate::{ProjectId, words};
use core_base::register::Refusal;
use core_people::PersonId;
use core_rows::scope::Moment;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalAxisKind {
    Primary,
    Floor,
    Cost,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoalAxisSpec {
    pub name: String,
    pub kind: GoalAxisKind,
    pub unit: Option<String>,
    pub target: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoalPreference {
    pub prefer: String,
    pub over: String,
    pub when: Option<String>,
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoalSpecDraft {
    pub summary: String,
    pub why: Option<String>,
    pub axes: Vec<GoalAxisSpec>,
    pub preferences: Vec<GoalPreference>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoalSpecSeen {
    pub project: ProjectId,
    pub revision: u64,
    pub summary: String,
    pub why: Option<String>,
    pub axes: Vec<GoalAxisSpec>,
    pub preferences: Vec<GoalPreference>,
    pub updated_by: PersonId,
    pub updated_at: Moment,
}

fn invalid(why: impl Into<String>) -> Refusal {
    Refusal::new(words::GOAL_SPEC_INVALID, why)
}

fn trim(text: &mut String, name: &str, limit: usize) -> Result<(), Refusal> {
    let value = text.trim();
    if value.is_empty() || value.len() > limit {
        return Err(invalid(format!(
            "{name} must contain 1 to {limit} UTF-8 bytes"
        )));
    }
    if value.len() != text.len() {
        *text = value.to_owned();
    }
    Ok(())
}

fn optional(text: &mut Option<String>, name: &str, limit: usize) -> Result<(), Refusal> {
    if let Some(value) = text {
        trim(value, name, limit)?;
    }
    Ok(())
}

impl GoalSpecDraft {
    /// Keep the board's order and spelling. Names must be distinct even ignoring ASCII case,
    /// but a preference must use the declared spelling.
    pub fn normalize_and_validate(mut self) -> Result<Self, Refusal> {
        trim(&mut self.summary, "goal summary", 4096)?;
        optional(&mut self.why, "why", 4096)?;
        if !(1..=64).contains(&self.axes.len()) || self.preferences.len() > 64 {
            return Err(invalid(
                "a goal needs 1 to 64 axes and at most 64 preferences",
            ));
        }
        if !self.axes.iter().any(|a| a.kind == GoalAxisKind::Primary) {
            return Err(invalid("a goal needs a primary axis"));
        }
        let mut names = BTreeSet::new();
        for axis in &mut self.axes {
            trim(&mut axis.name, "axis name", 64)?;
            optional(&mut axis.unit, "unit", 64)?;
            optional(&mut axis.target, "target", 256)?;
            if !names.insert(axis.name.to_ascii_lowercase()) {
                return Err(invalid("goal axis names must be distinct"));
            }
        }
        let declared = |name: &str| self.axes.iter().any(|axis| axis.name == name);
        let mut choices = BTreeSet::new();
        for pref in &mut self.preferences {
            trim(&mut pref.prefer, "preferred axis", 64)?;
            trim(&mut pref.over, "other axis", 64)?;
            optional(&mut pref.when, "when", 512)?;
            optional(&mut pref.note, "note", 512)?;
            if pref.prefer == pref.over || !declared(&pref.prefer) || !declared(&pref.over) {
                return Err(invalid(
                    "a preference must name two different declared axes",
                ));
            }
            if !choices.insert((&pref.prefer, &pref.over, &pref.when)) {
                return Err(invalid(
                    "a goal preference repeats under the same condition",
                ));
            }
        }
        Ok(self)
    }
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut raw = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        raw.push(HEX[usize::from(b >> 4)] as char);
        raw.push(HEX[usize::from(b & 15)] as char);
    }
    raw
}

fn decode_hex(raw: &str) -> Option<Vec<u8>> {
    let (pairs, rest) = raw.as_bytes().as_chunks::<2>();
    if !rest.is_empty() {
        return None;
    }
    pairs
        .iter()
        .map(|&[hi, lo]| {
            let byte = char::from(hi).to_digit(16)? * 16 + char::from(lo).to_digit(16)?;
            Some(byte as u8)
        })
        .collect()
}

impl GoalSpecSeen {
    pub fn to_field(&self) -> Result<String, Refusal> {
        let bytes = postcard::to_allocvec(self)
            .map_err(|_| Refusal::new(words::ROW_UNREADABLE, "the goal spec cannot be encoded"))?;
        Ok(encode_hex(&bytes))
    }

    pub fn from_field(raw: &str) -> Result<Self, Refusal> {
        let unreadable = || Refusal::new(words::ROW_UNREADABLE, "the goal spec cannot be read");
        let bytes = decode_hex(raw).ok_or_else(unreadable)?;
        let (seen, rem) = postcard::take_from_bytes::<Self>(&bytes).map_err(|_| unreadable())?;
        if !rem.is_empty() {
            return Err(unreadable());
        }
        Ok(seen)
    }
}
