//! The body of the ranked search. It runs only after the Gate judged the call; it reads through the act's view
//! and `core.memory()`, ranks what it is handed and never widens. It writes nothing: both verbs are reads.

mod ask;
mod render;
mod step;
#[cfg(test)]
mod stand_in_tests;

use crate::declaration::{DEFAULT_ENTRY, FLOOR_STRONG, FLOOR_WEAK, FUSION_LIST_DEPTH, NO_SEARCH, ROWS_DEFAULT};
use crate::effort_plan::{DEFAULT_HALF_LIFE_DAYS, Effort, EffortProfile};
use crate::evidence_floors::{EvidenceFloors, NoMatchFloors};
use crate::claim_decay::{AccessPolicy, AgingPolicies};
use crate::linear_blend::BlendWeights;
use crate::forms::{Mark, Reply};
use crate::reply_presentation::{CALL_DEADLINE_MS, DEFAULT_DEADLINE_MS, READER_TOKEN_BUDGET};
use crate::{PACK, declaration, keys, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin, SettingsInForce, read_input};
use std::collections::BTreeMap;

/// The compiled body.
pub struct RecallBody;

impl CompiledBody for RecallBody {
    fn pin(&self) -> Pin {
        declaration().pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let d = declaration();
        let verb = d.verbs.iter().find(|verb| &verb.name == name).ok_or_else(|| refused(words::INPUT_REFUSED, format!("{PACK} has no verb {name}")))?;
        let frame = read_input(verb, &cx.place, input)?;
        let reply = if *name == verbs::ASK {
            ask::ask(cx, view, core, &decode(&frame.args)?, None)?
        } else if *name == verbs::STEP {
            step::step(cx, view, core, &decode(&frame.args)?)?
        } else {
            return Err(refused(words::INPUT_REFUSED, format!("{PACK} has no verb {name}")));
        };
        answer(reply)
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(refused(words::INPUT_REFUSED, format!("{PACK} declares no hook {hook}")))
    }
}

/// The reply as the output, its receipt ending in the word of its mark (none for a full reply).
fn answer(reply: Reply) -> Result<Answer, Refusal> {
    let word = match reply.mark {
        Mark::Full => None,
        Mark::Degraded => Some(words::DEGRADED),
        // No reply is cut at its deadline before RANK-N2, so none is partial and the word is not declared.
        Mark::Partial => None,
        Mark::Abstained => Some(words::ABSTAINED),
        Mark::Skipped => Some(words::SKIPPED),
    };
    let output = postcard::to_allocvec(&reply).map_err(|e| refused(words::INPUT_REFUSED, format!("the reply does not encode: {e}")))?;
    let answer = Answer { output, ..Answer::default() };
    Ok(match word {
        Some(word) => answer.ending_in(word),
        None => answer,
    })
}

fn decode<T: serde::de::DeserializeOwned>(args: &[u8]) -> Result<T, Refusal> {
    postcard::from_bytes(args).map_err(|e| refused(words::INPUT_REFUSED, format!("the input does not decode: {e}")))
}

pub(crate) fn refused(word: Name, why: impl Into<String>) -> Refusal {
    Refusal::new(word, why.into())
}

/// The values of the pack's keys in force for the act, each read with today's value where the act holds none.
pub(crate) struct Keys {
    pub effort_default: Effort,
    pub profiles: BTreeMap<String, Value>,
    pub deadline_call: u64,
    pub deadline_default: u64,
    pub rows_default: u32,
    pub reader_budget: BTreeMap<String, Value>,
    pub list_depth: usize,
    pub floors: NoMatchFloors,
    pub half_lives: BTreeMap<String, Value>,
    pub blend_weights: BlendWeights,
    pub aging: AgingPolicies,
}

impl Keys {
    pub fn read(settings: &SettingsInForce) -> Keys {
        let int = |key: &Name, default: i64| match settings.get(key) {
            Some(Value::Int(n)) if *n >= 0 => *n,
            _ => default,
        };
        let map = |key: &Name| match settings.get(key) {
            Some(Value::Map(map)) => map.clone(),
            _ => BTreeMap::new(),
        };
        let effort_default = match settings.get(&keys::EFFORT_DEFAULT) {
            Some(Value::Name(name)) => Effort::from_name(name.as_str()),
            Some(Value::Text(text)) => Effort::from_name(text),
            _ => None,
        };
        Keys {
            effort_default: effort_default.unwrap_or_default(),
            profiles: map(&keys::EFFORT_PROFILES),
            deadline_call: int(&keys::DEADLINE_CALL, CALL_DEADLINE_MS as i64) as u64,
            deadline_default: int(&keys::DEADLINE_DEFAULT, DEFAULT_DEADLINE_MS as i64) as u64,
            rows_default: u32::try_from(int(&keys::ROWS_DEFAULT, ROWS_DEFAULT)).unwrap_or(u32::MAX),
            reader_budget: map(&keys::READER_BUDGET),
            list_depth: usize::try_from(int(&keys::FUSION_LIST_DEPTH, FUSION_LIST_DEPTH)).unwrap_or(usize::MAX),
            floors: floors_of(&map(&keys::FLOOR)),
            half_lives: map(&keys::DECAY_HALF_LIFE),
            blend_weights: weights_of(&map(&keys::BLEND_WEIGHTS)),
            aging: aging_of(&map(&keys::DECAY_ACCESS)),
        }
    }

    /// The numbers of `effort`: the profile's entry where it is whole, else today's.
    pub fn profile(&self, effort: Effort) -> EffortProfile {
        let today = EffortProfile::today(effort);
        let Some(Value::Map(numbers)) = self.profiles.get(effort.name()) else { return today };
        let number = |name: &str, default: u64| match numbers.get(name) {
            Some(Value::Int(n)) if *n >= 0 => *n as u64,
            _ => default,
        };
        EffortProfile {
            walk_depth: u32::try_from(number("walk_depth", u64::from(today.walk_depth))).unwrap_or(u32::MAX),
            rerank_block: number("rerank_block", today.rerank_block as u64) as usize,
            time_rounds: number("time_rounds", today.time_rounds as u64) as usize,
            policy_steps: number("policy_steps", today.policy_steps as u64) as usize,
        }
    }

    /// The reader's budget: `None` when it is `none` (no ranked search), else the tokens (0: no cut).
    pub fn reader_tokens(&self, reader: Option<&str>) -> Option<u64> {
        let entry = reader.and_then(|reader| self.reader_budget.get(reader)).or_else(|| self.reader_budget.get(DEFAULT_ENTRY));
        match entry {
            Some(Value::Text(text)) if text == NO_SEARCH => None,
            Some(Value::Name(name)) if name.as_str() == NO_SEARCH => None,
            Some(Value::Int(n)) if *n >= 0 => Some(*n as u64),
            _ => Some(READER_TOKEN_BUDGET as u64),
        }
    }

    /// The half-life in days of a kind: its entry, else the map's `default`, else today's default.
    pub fn half_life_days(&self, kind: &str) -> f64 {
        // NAMES[memory]: the map's kinds are the old engine's names until Memory's kind names are published.
        match self.half_lives.get(kind).or_else(|| self.half_lives.get(DEFAULT_ENTRY)) {
            Some(Value::Int(days)) if *days > 0 => *days as f64,
            _ => f64::from(DEFAULT_HALF_LIFE_DAYS),
        }
    }
}

/// The policies of `recall.decay.access`: one floor in thousandths for the three classes. A policy out of range is not
/// taken (refused, never clamped): today's stands.
fn aging_of(map: &BTreeMap<String, Value>) -> AgingPolicies {
    let today = AgingPolicies::today();
    let floor = match map.get("floor") {
        Some(Value::Int(n)) => *n as f32 / 1000.0,
        _ => today.standard.floor,
    };
    let policy = |name: &str, today: AccessPolicy| {
        let days = match map.get(name) {
            Some(Value::Int(n)) => *n as f64,
            _ => today.half_life_secs / 86_400.0,
        };
        AccessPolicy::checked(days, floor).unwrap_or(today)
    };
    AgingPolicies { durable: policy("durable_days", today.durable), standard: policy("standard_days", today.standard), ephemeral: policy("ephemeral_days", today.ephemeral) }
}

/// The weights of `recall.blend.w` in thousandths; an entry missing or below zero leaves its seed weight.
fn weights_of(map: &BTreeMap<String, Value>) -> BlendWeights {
    let seed = BlendWeights::seed();
    let weight = |name: &str, seed: f32| match map.get(name) {
        Some(Value::Int(n)) if *n >= 0 => *n as f32 / 1000.0,
        _ => seed,
    };
    BlendWeights {
        recency: weight("recency", seed.recency),
        salience: weight("salience", seed.salience),
        confidence: weight("confidence", seed.confidence),
        gravity: weight("gravity", seed.gravity),
        relevance: weight("relevance", seed.relevance),
    }
}

/// The floors of the key: `default`, and `<space>/<kind>` pairs, in hundredths. A pair out of range is not taken
/// (the check refuses, never clamps): the pair before it stands.
fn floors_of(map: &BTreeMap<String, Value>) -> NoMatchFloors {
    let pair = |value: &Value| {
        let Value::Map(pair) = value else { return None };
        let hundredths = |name: &str| match pair.get(name) {
            Some(Value::Int(n)) => Some(*n as f32 / 100.0),
            _ => None,
        };
        EvidenceFloors::checked(hundredths("weak")?, hundredths("strong")?).ok()
    };
    let today = EvidenceFloors::checked(FLOOR_WEAK as f32 / 100.0, FLOOR_STRONG as f32 / 100.0).unwrap_or_default();
    let mut floors = NoMatchFloors { pair: map.get(DEFAULT_ENTRY).and_then(pair).unwrap_or(today), keyed: BTreeMap::new() };
    for (entry, value) in map {
        if let (Some((space, kind)), Some(found)) = (entry.split_once('/'), pair(value)) {
            floors.keyed.entry(space.to_owned()).or_default().insert(kind.to_owned(), found);
        }
    }
    floors
}
