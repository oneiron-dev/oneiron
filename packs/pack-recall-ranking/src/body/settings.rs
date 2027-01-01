//! Search settings for one act. Maps stay borrowed from that act. Only a
//! ranking that uses evidence floors can refuse malformed floor entries.

use super::refused;
use crate::claim_decay::{AccessPolicy, AgingPolicies};
use crate::declaration::{
    CAPTURE_RUNS, DEFAULT_ENTRY, FRAME_PLACE, FUSION_LIST_DEPTH, NO_SEARCH, PASSAGE_TOKENS,
    ROWS_DEFAULT,
};
use crate::effort_plan::{DEFAULT_HALF_LIFE_DAYS, Effort};
use crate::evidence_floors::{EvidenceFloors, NoMatchFloors};
use crate::linear_blend::BlendWeights;
use crate::reply_presentation::READER_TOKEN_BUDGET;
use crate::time_score::MAX_SEARCH_LIMIT;
use crate::{keys, words};
use core_pack_api::SettingsInForce;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use std::cell::OnceCell;
use std::collections::BTreeMap;

type Entries = BTreeMap<String, Value>;

fn map(settings: &SettingsInForce, key: Name) -> &Entries {
    static EMPTY: Entries = Entries::new();
    settings.get(&key).and_then(Value::as_map).unwrap_or(&EMPTY)
}

fn word(value: &Value) -> Option<&str> {
    match value {
        Value::Text(text) => Some(text),
        Value::Name(name) => Some(name.as_str()),
        _ => None,
    }
}

pub(super) fn inside_frame(settings: &SettingsInForce) -> bool {
    settings.get(&keys::INSIDE_DEFAULT).and_then(word) == Some(FRAME_PLACE)
}

pub(super) fn capture_runs(settings: &SettingsInForce) -> bool {
    settings
        .get(&keys::CAPTURE_RUNS)
        .and_then(Value::as_bool)
        .unwrap_or(CAPTURE_RUNS)
}

/// None disables search. A budget of zero admits all tokens.
pub(super) fn reader_tokens(settings: &SettingsInForce, reader: Option<&str>) -> Option<u64> {
    let budgets = map(settings, keys::READER_BUDGET);
    let entry = reader
        .and_then(|name| budgets.get(name))
        .or_else(|| budgets.get(DEFAULT_ENTRY));
    match entry {
        Some(value) if word(value) == Some(NO_SEARCH) => None,
        Some(Value::Int(n)) if *n >= 0 => Some(*n as u64),
        _ => Some(READER_TOKEN_BUDGET as u64),
    }
}

pub(crate) struct Keys<'a> {
    pub effort_default: Effort,
    pub rows_default: u32,
    pub budget_named: bool,
    pub passage_tokens: usize,
    pub list_depth: usize,
    pub blend_weights: BlendWeights,
    pub aging: AgingPolicies,
    settings: &'a SettingsInForce,
    half_lives: &'a Entries,
    floors: OnceCell<Result<NoMatchFloors, String>>,
}

impl<'a> Keys<'a> {
    pub fn read(settings: &'a SettingsInForce) -> Self {
        let int = |key: &Name, default: i64| {
            settings
                .get(key)
                .and_then(Value::as_int)
                .filter(|&n| n >= 0)
                .unwrap_or(default)
        };
        let depth = int(&keys::FUSION_LIST_DEPTH, FUSION_LIST_DEPTH);
        // Older acts without the passage setting served whole rows.
        let passage_tokens = if settings.contains_key(&keys::PASSAGE_TOKENS) {
            usize::try_from(int(&keys::PASSAGE_TOKENS, PASSAGE_TOKENS)).unwrap_or(usize::MAX)
        } else {
            0
        };
        Self {
            settings,
            effort_default: settings
                .get(&keys::EFFORT_DEFAULT)
                .and_then(word)
                .and_then(Effort::from_name)
                .unwrap_or_default(),
            rows_default: u32::try_from(int(&keys::ROWS_DEFAULT, ROWS_DEFAULT)).unwrap_or(u32::MAX),
            budget_named: settings.contains_key(&keys::READER_BUDGET),
            passage_tokens,
            list_depth: usize::try_from(depth)
                .ok()
                .filter(|n| *n <= MAX_SEARCH_LIMIT)
                .unwrap_or(FUSION_LIST_DEPTH as usize),
            blend_weights: weights_of(map(settings, keys::BLEND_WEIGHTS)),
            aging: aging_of(map(settings, keys::DECAY_ACCESS)),
            half_lives: map(settings, keys::DECAY_HALF_LIFE),
            floors: OnceCell::new(),
        }
    }

    pub fn reader_tokens(&self, reader: Option<&str>) -> Option<u64> {
        reader_tokens(self.settings, reader)
    }

    pub fn floors(&self) -> Result<&NoMatchFloors, Refusal> {
        self.floors
            .get_or_init(|| floors_of(map(self.settings, keys::FLOOR)))
            .as_ref()
            .map_err(|why| refused(words::INPUT_REFUSED, why))
    }

    pub fn saved_plan(&self, effort: Effort) -> Option<&str> {
        map(self.settings, keys::EFFORT_PLANS)
            .get(effort.name())
            .and_then(word)
    }

    pub fn half_life_days(&self, kind: &str) -> f64 {
        match self
            .half_lives
            .get(kind)
            .or_else(|| self.half_lives.get(DEFAULT_ENTRY))
        {
            Some(Value::Int(days)) if *days > 0 => *days as f64,
            _ => f64::from(DEFAULT_HALF_LIFE_DAYS),
        }
    }
}

// The policy floor is in thousandths. Invalid policies keep their class default.
fn aging_of(map: &Entries) -> AgingPolicies {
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
    AgingPolicies {
        durable: policy("durable_days", today.durable),
        standard: policy("standard_days", today.standard),
        ephemeral: policy("ephemeral_days", today.ephemeral),
    }
}

/// The weights of `recall.blend.w` in thousandths. Missing or negative values retain their seed weight.
fn weights_of(map: &Entries) -> BlendWeights {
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

// Space IDs are case-insensitive hex. Kind names retain case. Reject all
// collisions and malformed entries together so map order never decides.
pub(super) fn floors_of(map: &Entries) -> Result<NoMatchFloors, String> {
    let mut floors = NoMatchFloors::default();
    let mut unread = Vec::new();
    let is_space = |space: &str| !space.is_empty() && space.bytes().all(|b| b.is_ascii_hexdigit());
    let is_kind = |kind: &str| !kind.is_empty() && !kind.contains('/');
    for (entry, value) in map {
        match (entry.split_once('/'), floors_in_hundredths(value)) {
            (None, Some(pair)) if entry == DEFAULT_ENTRY => floors.pair = Some(pair),
            (None, Some(pair)) if is_space(entry) => {
                if floors
                    .by_space
                    .insert(entry.to_ascii_lowercase(), pair)
                    .is_some()
                {
                    unread.push(format!("{entry:?}"));
                }
            }
            (Some((space, kind)), Some(pair)) if is_space(space) && is_kind(kind) => {
                let of_space = floors.keyed.entry(space.to_ascii_lowercase()).or_default();
                if of_space.insert(kind.to_owned(), pair).is_some() {
                    unread.push(format!("{entry:?}"));
                }
            }
            _ => unread.push(format!("{entry:?}")),
        }
    }
    if unread.is_empty() {
        return Ok(floors);
    }
    Err(format!(
        "these entries of {} do not read: {}. An entry is named `<space>/<kind>`, `<space>` (the \
         space's id in hex) or `default`, and holds {{\"weak\": w, \"strong\": s}} and nothing else, \
         in whole hundredths (30 is a cosine of 0.30), 0 <= w <= s <= 100",
        keys::FLOOR,
        unread.join(", ")
    ))
}

fn floors_in_hundredths(value: &Value) -> Option<EvidenceFloors> {
    let Value::Map(pair) = value else { return None };
    let hundredths = |name: &str| match pair.get(name) {
        Some(Value::Int(n)) => Some(*n as f32 / 100.0),
        _ => None,
    };
    let floors = EvidenceFloors::checked(hundredths("weak")?, hundredths("strong")?);
    floors.ok().filter(|_| pair.len() == 2)
}
