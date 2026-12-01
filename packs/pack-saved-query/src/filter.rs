//! The filter's grammar and its evaluation over ONE entity's own evidence. PORT of old
//! `crates/oneiron/src/saved_query/filter.rs` (368 lines) and the bounds of old
//! `crates/oneiron-store/src/query_memo_codec.rs` (`MAX_TEXT_BYTES`, `parse_entity_ref`).
//!
//! Kept: a verdict rests on one entity's own evidence; no operator compares entities, no top-K, no rank (SQ-I2), and
//! that refusal is named, by a hand-written reader of the JSON, not a side effect of a derived one. A term no admitted
//! row witnesses is false only when nothing it reads is hidden; otherwise it is undecided and the caller fails closed.
//! `not_eq` is "no live value equals": a hidden value can only make it false.

use core_pack_api::base::fingerprint::Id;
use serde_json::{Map, Value};
use std::collections::BTreeSet;

/// Operators that express ranked or global-relative membership (old lines 22 to 35): one entity's membership would
/// depend on every other entity's, which no per-entity verdict or entered/left change can honestly represent.
pub const RANKED_OPERATORS: [&str; 8] = ["top_k", "topk", "ppr_score", "ppr", "rank", "percentile", "global_count", "relative_score"];

/// Ceilings in code on what a caller chooses (rule 5): the filter's JSON bytes, the depth of nested terms, the
/// number of terms, and the bytes of one text (a predicate, field name, edge kind or operand) whatever the Setting
/// `savedquery.filter.text_max_bytes` says (old `MAX_TEXT_BYTES`, 512: the key's default). No Setting lifts them.
pub const TEXT_BYTES_CEILING: usize = 16 * 1024;
pub const MAX_FILTER_BYTES: usize = 64 * 1024;
pub const MAX_DEPTH: usize = 32;
pub const MAX_TERMS: usize = 1024;

/// A comparison of a claim's or a field's value (old `ClaimComparison`; values are text in Memory).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comparison {
    Exists,
    Eq,
    NotEq,
    Lt,
    Lte,
    Gt,
    Gte,
    Contains,
}

impl Comparison {
    const ALL: [(Comparison, &'static str); 8] = [
        (Comparison::Exists, "exists"),
        (Comparison::Eq, "eq"),
        (Comparison::NotEq, "not_eq"),
        (Comparison::Lt, "lt"),
        (Comparison::Lte, "lte"),
        (Comparison::Gt, "gt"),
        (Comparison::Gte, "gte"),
        (Comparison::Contains, "contains"),
    ];
    pub fn parse(text: &str) -> Option<Comparison> {
        Self::ALL.iter().find(|(_, word)| *word == text).map(|(cmp, _)| *cmp)
    }
    pub fn as_str(self) -> &'static str {
        Self::ALL.iter().find(|(cmp, _)| *cmp == self).map(|(_, word)| *word).expect("every comparison has a word")
    }
}

/// One term of the grammar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Filter {
    All(Vec<Filter>),
    Any(Vec<Filter>),
    Not(Box<Filter>),
    /// A claim about the entity (Memory's claims).
    Claim { predicate: String, cmp: Comparison, value: String },
    /// One of the entity's own small facts (`EntityBody::fields`). CHOICE[SQ-5]: the new Memory keeps them on the
    /// entity; the old grammar had no such facts to read.
    Field { name: String, cmp: Comparison, value: String },
    EdgeExists { edge_kind: String, target: Option<Id> },
    TaskOwner { owner: Id },
}

/// Why a filter was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// An operator that compares entities: `savedquery.ranked_operator`.
    Ranked(String),
    /// Anything else that does not read as the grammar: `savedquery.input_unreadable`.
    Unreadable(String),
}

fn unreadable<T>(why: impl Into<String>) -> Result<T, Refused> {
    Err(Refused::Unreadable(why.into()))
}

/// Reads a filter from its JSON text, within the bounds above; `text_max` is the Setting's bound on one text.
pub fn parse(text: &str, text_max: usize) -> Result<Filter, Refused> {
    if text.len() > MAX_FILTER_BYTES {
        return unreadable(format!("a filter is at most {MAX_FILTER_BYTES} bytes"));
    }
    let value: Value = serde_json::from_str(text).or_else(|_| unreadable("the filter is not JSON"))?;
    let mut terms = 0;
    parse_term(&value, 0, &mut terms, &TextBound(text_max))
}

/// The bound on one text of a term: the Setting's, under the ceiling in code.
struct TextBound(usize);

impl TextBound {
    fn check(&self, text: &str, what: &str) -> Result<(), Refused> {
        if text.len() > TEXT_BYTES_CEILING {
            return unreadable(format!("the {what} is longer than the ceiling in code TEXT_BYTES_CEILING, {TEXT_BYTES_CEILING} bytes"));
        }
        if text.len() > self.0 {
            return unreadable(format!("the {what} is longer than {} bytes (the Setting savedquery.filter.text_max_bytes)", self.0));
        }
        Ok(())
    }
}

fn parse_term(raw: &Value, depth: usize, terms: &mut usize, bound: &TextBound) -> Result<Filter, Refused> {
    *terms += 1;
    if depth > MAX_DEPTH || *terms > MAX_TERMS {
        return unreadable(format!("a filter is at most {MAX_DEPTH} deep and {MAX_TERMS} terms"));
    }
    let object = raw.as_object().map_or_else(|| unreadable("a filter term must be a JSON object"), Ok)?;
    let op = object.get("op").and_then(Value::as_str).map_or_else(|| unreadable("a filter term requires a string op"), Ok)?;
    if RANKED_OPERATORS.contains(&op) {
        return Err(Refused::Ranked(format!("the operator {op:?} is ranked or global-relative; standing membership must be decidable per entity")));
    }
    let nested = |key: &str, terms: &mut usize| -> Result<Vec<Filter>, Refused> {
        let list = object.get(key).and_then(Value::as_array).map_or_else(|| unreadable("a boolean term requires a terms array"), Ok)?;
        list.iter().map(|term| parse_term(term, depth + 1, terms, bound)).collect()
    };
    match op {
        "all" => Ok(Filter::All(nested("terms", terms)?)),
        "any" => Ok(Filter::Any(nested("terms", terms)?)),
        "not" => {
            let term = object.get("term").map_or_else(|| unreadable("not requires a term"), Ok)?;
            Ok(Filter::Not(Box::new(parse_term(term, depth + 1, terms, bound)?)))
        }
        "claim" => {
            let (predicate, cmp, value) = compared(object, "predicate", bound)?;
            if RANKED_OPERATORS.contains(&predicate.as_str()) {
                return Err(Refused::Ranked(format!("the claim predicate {predicate:?} is a ranked operator")));
            }
            Ok(Filter::Claim { predicate, cmp, value })
        }
        "field" => {
            let (name, cmp, value) = compared(object, "name", bound)?;
            Ok(Filter::Field { name, cmp, value })
        }
        "edge_exists" => {
            let edge_kind = bounded(object.get("edge_kind").and_then(Value::as_str), "edge_kind", bound)?;
            let target = match object.get("target") {
                None | Some(Value::Null) => None,
                Some(value) => Some(entity_ref(value)?),
            };
            Ok(Filter::EdgeExists { edge_kind, target })
        }
        "task_owner" => Ok(Filter::TaskOwner { owner: entity_ref(object.get("owner").unwrap_or(&Value::Null))? }),
        other => unreadable(format!("the operator {other:?} is not an operator decidable per entity")),
    }
}

fn compared(object: &Map<String, Value>, name_key: &str, bound: &TextBound) -> Result<(String, Comparison, String), Refused> {
    let name = bounded(object.get(name_key).and_then(Value::as_str), name_key, bound)?;
    let cmp = object.get("cmp").and_then(Value::as_str).and_then(Comparison::parse).map_or_else(|| unreadable("a term requires a known cmp"), Ok)?;
    // A number or a boolean reads as its JSON text. An absent operand compares with nothing (old: JSON null, which
    // matched no text): only `exists` goes without one. Read as the empty text it would admit every entity that has
    // the field (`contains`), so a comparison with no value is refused.
    let value = match object.get("value") {
        None | Some(Value::Null) if cmp == Comparison::Exists => String::new(),
        None | Some(Value::Null) => return unreadable(format!("the comparison {} requires a value", cmp.as_str())),
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
    };
    bound.check(&value, "operand")?;
    Ok((name, cmp, value))
}

/// Old `validate_bounded_text`: present, not empty, within the text bound, no control character.
fn bounded(text: Option<&str>, field: &str, bound: &TextBound) -> Result<String, Refused> {
    match text {
        Some(text) if !text.is_empty() && !text.chars().any(char::is_control) => bound.check(text, field).map(|()| text.to_string()),
        _ => unreadable(format!("the {field} is missing, empty or holds a control character")),
    }
}

/// Old `parse_entity_ref`: the canonical lower hex of the stored id; another spelling is refused, not normalized.
fn entity_ref(value: &Value) -> Result<Id, Refused> {
    value
        .as_str()
        .filter(|text| core_pack_api::base::hex::is_lower_hex(text, Some(66)))
        .and_then(core_pack_api::base::hex::decode_vec)
        .and_then(|bytes| Id::from_stored(&bytes))
        .map_or_else(|| unreadable("an entity is named by the lower hex of its stored id"), Ok)
}

/// The evidence a definition can read, derived from the filter and the matcher so the two cannot disagree (old
/// `filter_dependencies`). Only these enter the evidence fingerprint: other movement keeps the verdict.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dependencies {
    pub claims: BTreeSet<String>,
    pub fields: BTreeSet<String>,
    pub edge_kinds: BTreeSet<String>,
}

impl Dependencies {
    pub fn of(filters: &[&Filter]) -> Dependencies {
        let mut deps = Dependencies::default();
        filters.iter().for_each(|filter| deps.collect(filter));
        deps
    }
    fn collect(&mut self, filter: &Filter) {
        match filter {
            Filter::All(terms) | Filter::Any(terms) => terms.iter().for_each(|term| self.collect(term)),
            Filter::Not(term) => self.collect(term),
            Filter::Claim { predicate, .. } => {
                self.claims.insert(predicate.clone());
            }
            Filter::Field { name, .. } => {
                self.fields.insert(name.clone());
            }
            Filter::EdgeExists { edge_kind, .. } => {
                self.edge_kinds.insert(edge_kind.clone());
            }
            Filter::TaskOwner { .. } => {
                self.edge_kinds.insert("task_owner".to_string());
            }
        }
    }
}

/// One entity's evidence, narrowed to the dependencies: `(name, value)` pairs, sorted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Evidence {
    pub claims: Vec<(String, String)>,
    pub fields: Vec<(String, String)>,
    pub edges: Vec<(String, Id)>,
}

/// What the reader's view withheld: rows that may exist and that the reader may not read. A term one of them could
/// change is undecided, not false (old `HiddenDependencies`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hidden {
    /// A claim about the entity was withheld (its predicate is unknown too, so it bears on every claim term).
    pub claims: bool,
    pub edge_kinds: BTreeSet<String>,
}

impl Hidden {
    pub fn is_empty(&self) -> bool {
        !self.claims && self.edge_kinds.is_empty()
    }
}

/// Stage 1 over the admitted evidence. `None`: undecided; the caller fails closed.
pub fn evaluate(filter: &Filter, evidence: &Evidence, hidden: &Hidden) -> Option<bool> {
    match filter {
        Filter::All(terms) => {
            let mut decided = Some(true);
            for term in terms {
                match evaluate(term, evidence, hidden) {
                    Some(false) => return Some(false),
                    None => decided = None,
                    Some(true) => {}
                }
            }
            decided
        }
        Filter::Any(terms) => {
            let mut decided = Some(false);
            for term in terms {
                match evaluate(term, evidence, hidden) {
                    Some(true) => return Some(true),
                    None => decided = None,
                    Some(false) => {}
                }
            }
            decided
        }
        Filter::Not(term) => evaluate(term, evidence, hidden).map(|value| !value),
        Filter::Claim { predicate, cmp, value } => compare_values(&evidence.claims, predicate, *cmp, value, hidden.claims),
        // The entity's own facts come with the entity: the view gives the entity whole or not at all.
        Filter::Field { name, cmp, value } => compare_values(&evidence.fields, name, *cmp, value, false),
        Filter::EdgeExists { edge_kind, target } => witnessed(
            evidence.edges.iter().any(|(kind, to)| kind == edge_kind && target.is_none_or(|wanted| wanted == *to)),
            hidden.edge_kinds.contains(edge_kind),
        ),
        Filter::TaskOwner { owner } => witnessed(
            evidence.edges.iter().any(|(kind, to)| kind == "task_owner" && to == owner),
            hidden.edge_kinds.contains("task_owner"),
        ),
    }
}

fn compare_values(values: &[(String, String)], name: &str, cmp: Comparison, operand: &str, hidden: bool) -> Option<bool> {
    let seen = matches(values, name, cmp, operand);
    if cmp == Comparison::NotEq {
        // "No live value equals": `seen` is "a value equals"; a hidden value can only make it false.
        witnessed(seen, hidden).map(|equal| !equal)
    } else {
        witnessed(seen, hidden)
    }
}

/// A term an admitted row witnesses holds whatever else is hidden; one no admitted row witnesses is false only when
/// no row it reads is hidden.
fn witnessed(seen: bool, hidden: bool) -> Option<bool> {
    if seen {
        Some(true)
    } else if hidden {
        None
    } else {
        Some(false)
    }
}

/// True when a value of `name` satisfies the comparison; for `NotEq`, true when a value EQUALS (the caller negates).
fn matches(values: &[(String, String)], name: &str, cmp: Comparison, operand: &str) -> bool {
    let mut matching = values.iter().filter(|(candidate, _)| candidate == name).map(|(_, value)| value.as_str());
    let number = |text: &str| text.trim().parse::<f64>().ok().filter(|n| n.is_finite());
    match cmp {
        Comparison::Exists => matching.next().is_some(),
        Comparison::Eq | Comparison::NotEq => matching.any(|value| value == operand),
        Comparison::Contains => matching.any(|value| value.contains(operand)),
        Comparison::Lt | Comparison::Lte | Comparison::Gt | Comparison::Gte => {
            let Some(bound) = number(operand) else { return false };
            matching.filter_map(number).any(|value| match cmp {
                Comparison::Lt => value < bound,
                Comparison::Lte => value <= bound,
                Comparison::Gt => value > bound,
                _ => value >= bound,
            })
        }
    }
}
