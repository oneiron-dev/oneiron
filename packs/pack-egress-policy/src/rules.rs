//! The owner's rules and patterns as the Setting values he writes, read and checked. A port of the checks of old
//! `crates/oneiron-policy-vocabulary/src/policy_model/pattern.rs` (`compile_pattern_rules`): a name that is not blank,
//! not longer than the bound the Owner set, of ASCII letters, digits, `_`, `-` and `.`, unique; an expression not
//! blank, not longer than the bound he set, that compiles; a role the pack knows or the entry is refused (it "fails
//! closed rather than silently falling back"). Every entry is read: a set is never shortened for how many it carries
//! (FIX 8774).
//!
//! One entry of `egress.rules` is a `Map` of texts:
//! `name`, `rule` (the rule in plain words), `action` (`warn`, `write_again`, `route_to_help`, `stop`, `hold`),
//! `tier` (`concern`, `imminent`; only with `route_to_help`; default `concern`), `person` (optional: who a hold asks
//! first), `when_not_judged` (`deliver` or `hold`; default `deliver`), `why` (optional).
//! One entry of `egress.patterns`: `name`, `expression` (a regular expression), `action`, `tier`, `role` (`decide`,
//! `escalate`, `log`; default `escalate`).

use crate::forms::{Action, Tier};
use crate::{keys, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use std::collections::BTreeMap;

/// One rule of the owner's, as he wrote it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub name: String,
    /// The rule in plain words: the question put to the scorer, as written. The engine adds no words.
    pub rule: String,
    pub action: Action,
    pub person: Option<String>,
    pub when_not_judged: WhenNotJudged,
    pub why: Option<String>,
}

/// What a rule says for an act it could not be judged on in time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhenNotJudged {
    Deliver,
    Hold,
}

/// What a matching pattern may do (old `PolicyPatternRole`): `Escalate`, the default, asks the scorer and never
/// decides while a verdict is to be had; `Decide`: the hit is the verdict; `Log`: the name is recorded, nothing gates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Escalate,
    Decide,
    Log,
}

/// One pattern of the owner's, compiled.
#[derive(Clone, Debug)]
pub struct Pattern {
    pub name: String,
    pub expression: regex::Regex,
    pub action: Action,
    pub role: Role,
}

/// The bounds the reader holds entries to: the values of `egress.name_max_bytes` and `egress.pattern_max_bytes`,
/// `usize::MAX` where the Owner has set none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub name_max_bytes: usize,
    pub pattern_max_bytes: usize,
}

fn unreadable(key: &Name, index: usize, why: &str) -> Refusal {
    Refusal::new(words::RULE_UNREADABLE, format!("entry {index} of {key} {why}; the Owner mends it with {key}"))
}

/// The texts of one entry, every field known to the form or the entry is refused.
fn fields<'a>(key: &Name, index: usize, entry: &'a Value, known: &[&'static str]) -> Result<BTreeMap<&'static str, &'a str>, Refusal> {
    let Value::Map(map) = entry else { return Err(unreadable(key, index, "is not a map of texts")) };
    let mut out = BTreeMap::new();
    for (field, value) in map {
        let Some(known) = known.iter().find(|k| **k == field.as_str()) else {
            return Err(unreadable(key, index, &format!("names the field `{field}`, which the form has not")));
        };
        let Value::Text(text) = value else { return Err(unreadable(key, index, &format!("has `{field}` that is not a text"))) };
        out.insert(*known, text.as_str());
    }
    Ok(out)
}

fn name_of(key: &Name, index: usize, f: &BTreeMap<&str, &str>, bounds: Bounds, seen: &mut Vec<String>) -> Result<String, Refusal> {
    let name = f.get("name").copied().unwrap_or("");
    if name.trim().is_empty() {
        return Err(unreadable(key, index, "has a blank name"));
    }
    if name.len() > bounds.name_max_bytes {
        return Err(unreadable(key, index, &format!("has a name longer than {} bytes ({})", bounds.name_max_bytes, keys::NAME_MAX_BYTES)));
    }
    // A name rides into a refusal's reason and a receipt's note: it stays one token.
    if !name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')) {
        return Err(unreadable(key, index, "has a name of other than ASCII letters, digits, `_`, `-` and `.`"));
    }
    if seen.iter().any(|s| s == name) {
        return Err(unreadable(key, index, "repeats a name written before it"));
    }
    seen.push(name.to_string());
    Ok(name.to_string())
}

fn action_of(key: &Name, index: usize, f: &BTreeMap<&str, &str>) -> Result<Action, Refusal> {
    let tier = match f.get("tier").copied() {
        None | Some("concern") => Tier::Concern,
        Some("imminent") => Tier::Imminent,
        Some(other) => return Err(unreadable(key, index, &format!("names the tier `{other}`; the tiers are concern and imminent"))),
    };
    let action = match f.get("action").copied() {
        Some("warn") => Action::Warn,
        Some("write_again") => Action::WriteAgain,
        Some("route_to_help") => Action::RouteToHelp(tier),
        Some("stop") => Action::Stop,
        Some("hold") => Action::Hold,
        _ => return Err(unreadable(key, index, "names no action of warn, write_again, route_to_help, stop, hold")),
    };
    if f.contains_key("tier") && !matches!(action, Action::RouteToHelp(_)) {
        return Err(unreadable(key, index, "names a tier, and only a route to help has one"));
    }
    Ok(action)
}

fn list<'a>(key: &Name, value: Option<&'a Value>) -> Result<&'a [Value], Refusal> {
    match value {
        None => Err(Refusal::new(words::RULES_NOT_HANDED, format!("{key} was not handed to the act: no rule was read"))),
        Some(Value::List(entries)) => Ok(entries),
        Some(_) => Err(Refusal::new(words::RULE_UNREADABLE, format!("{key} is not a list; the Owner mends it with {key}"))),
    }
}

/// Reads `egress.rules` and `egress.patterns` as they stand in force. `seen` holds the names across both lists: a
/// pattern and a rule of one name could not be told apart in a verdict.
pub fn read(rules: Option<&Value>, patterns: Option<&Value>, bounds: Bounds) -> Result<(Vec<Rule>, Vec<Pattern>), Refusal> {
    let mut seen = Vec::new();
    let mut read_rules = Vec::new();
    for (index, entry) in list(&keys::RULES, rules)?.iter().enumerate() {
        let key = &keys::RULES;
        let f = fields(key, index, entry, &["name", "rule", "action", "tier", "person", "when_not_judged", "why"])?;
        let name = name_of(key, index, &f, bounds, &mut seen)?;
        let rule = f.get("rule").copied().unwrap_or("");
        if rule.trim().is_empty() {
            return Err(unreadable(key, index, "has no rule in words"));
        }
        let when_not_judged = match f.get("when_not_judged").copied() {
            None | Some("deliver") => WhenNotJudged::Deliver,
            Some("hold") => WhenNotJudged::Hold,
            Some(other) => return Err(unreadable(key, index, &format!("says `{other}` when not judged; it says deliver or hold"))),
        };
        read_rules.push(Rule {
            name,
            rule: rule.to_string(),
            action: action_of(key, index, &f)?,
            person: f.get("person").map(|p| p.to_string()),
            when_not_judged,
            why: f.get("why").map(|w| w.to_string()),
        });
    }
    let mut read_patterns = Vec::new();
    for (index, entry) in list(&keys::PATTERNS, patterns)?.iter().enumerate() {
        let key = &keys::PATTERNS;
        let f = fields(key, index, entry, &["name", "expression", "action", "tier", "role"])?;
        let name = name_of(key, index, &f, bounds, &mut seen)?;
        let source = f.get("expression").copied().unwrap_or("");
        if source.is_empty() {
            return Err(unreadable(key, index, "has a blank expression"));
        }
        if source.len() > bounds.pattern_max_bytes {
            return Err(unreadable(key, index, &format!("has an expression longer than {} bytes ({})", bounds.pattern_max_bytes, keys::PATTERN_MAX_BYTES)));
        }
        let expression = regex::Regex::new(source).map_err(|_| unreadable(key, index, "has an expression that is not a valid regular expression"))?;
        let role = match f.get("role").copied() {
            None | Some("escalate") => Role::Escalate,
            Some("decide") => Role::Decide,
            Some("log") => Role::Log,
            Some(other) => return Err(unreadable(key, index, &format!("names the role `{other}`; the roles are decide, escalate and log"))),
        };
        read_patterns.push(Pattern { name, expression, action: action_of(key, index, &f)?, role });
    }
    Ok((read_rules, read_patterns))
}
