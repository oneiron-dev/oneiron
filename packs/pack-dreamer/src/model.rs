//! The Dreamer's model: ONE switch and ONE table. The key [`crate::model_switch::KEY`] selects a position; [`TABLE`]
//! gives each position its model's name and every parameter that goes with it. No other file of the crate names a
//! model: the recipes and the Dreamer's definition say "the Dreamer's model".
//!
//! A pack with no body runs no code, so the table travels with the declaration as a pinned file ([`FILE`], rendered
//! by [`table_text`]); a run reads the key, then the line of that position.
//!
//! WHERE EACH NUMBER CAME FROM (the crate's notes repeat this with the limits of the measure):
//! - both positions' effort, thought budget, sampler and held schema: the measuring job's first version on its
//!   development set of 70 short chats (6 Dec 2026), not its holdout. First position: the model card's thinking
//!   line, the schema held through `response_format` `json_schema`. Second position: the old repository's
//!   `extraction_request_params` (`crates/oneiron/src/dreamer_consolidation/executor/extraction.rs`), the schema held
//!   through the own-server field `answer_schema`, on by default (`dreamer_consolidation/setting_keys.rs`).
//! - first position's context and one more try on a length stop: the proposal page of the screen that confirmed the
//!   model (4 Dec 2026); the room for the answer is the old code's.
//! - second position's context: `deploy/house-model/models.toml` (the role `dreamer_current`); its ONE request in
//!   flight: its server died of out-of-memory at four in flight on a 24 GB card (the measuring job).
//! - no abliterated build is in the switch: every one measured lost to the stock model.
//! - both positions' extraction prompt: the measuring job's prompt v3 (0.877 at the first position, 0.903 at the
//!   second, on the same development set; the crate's notes give the limits), ONE file named by both rows.

use crate::files::EXTRACTION_PROMPT;
use crate::model_switch::{FIRST, POSITIONS, SECOND};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;

/// The path of the rendered table among the pack's files.
pub const FILE: &str = "model/positions.md";

/// The SHA-256 of the extraction prompt as the measuring job measured it ([`crate::files::EXTRACTION_PROMPT`], 12,497
/// bytes): the digest of a public file, so the pack ships no other prompt than the measured one without a red test.
pub const EXTRACTION_PROMPT_SHA256: &str = "a8ac743fed64e3035e6de342683bfe10ce9698dc09e4f918e8e0b5356ca53a4a";

/// A sampler, each fraction in thousandths (a value has no fraction).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sampler {
    pub temperature: u32,
    pub top_p: u32,
    pub top_k: u32,
    pub min_p: u32,
    pub presence_penalty: u32,
    pub frequency_penalty: u32,
    pub repetition_penalty: u32,
}

/// One position of the switch: the model and every parameter that goes with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelRow {
    pub position: Name,
    /// The model's name in the catalogue of models.
    pub model: &'static str,
    /// The reasoning effort a call asks for: `low`, `medium` or `high`.
    pub effort: &'static str,
    /// The most tokens of thought a call asks for.
    pub thought_budget_tokens: u32,
    /// The room kept for the answer after the thought; a call's output limit is the two together.
    pub answer_tokens: u32,
    /// The context the model is served with.
    pub context_tokens: u32,
    /// How often a call that stopped for length with no answer is asked again.
    pub tries_again_on_a_length_stop: u32,
    /// Whether a call's reply is held to the schema of its question.
    pub schema_held: bool,
    /// The field of the request that holds the schema.
    pub schema_held_through: &'static str,
    /// The most requests in flight to the model's server; None: the measure names no limit.
    pub requests_in_flight: Option<u32>,
    pub sampler: Sampler,
    /// The pack's file every extraction question of a wake is asked with: the same one file for every position.
    pub extraction_prompt: &'static str,
}

/// The one table: one row for each position of the switch, in the order of the positions.
pub static TABLE: [ModelRow; 2] = [
    ModelRow {
        position: FIRST,
        model: "Qwen4-35B-A3B",
        effort: "low",
        thought_budget_tokens: 4_096,
        answer_tokens: 8_192,
        context_tokens: 36_864,
        tries_again_on_a_length_stop: 1,
        schema_held: true,
        schema_held_through: "response_format json_schema",
        requests_in_flight: None,
        sampler: Sampler { temperature: 1_000, top_p: 950, top_k: 20, min_p: 0, presence_penalty: 0, frequency_penalty: 0, repetition_penalty: 1_000 },
        extraction_prompt: EXTRACTION_PROMPT,
    },
    ModelRow {
        position: SECOND,
        model: "Qwen3.8-27B",
        effort: "medium",
        thought_budget_tokens: 4_096,
        answer_tokens: 8_192,
        context_tokens: 32_768,
        tries_again_on_a_length_stop: 0,
        schema_held: true,
        schema_held_through: "answer_schema",
        requests_in_flight: Some(1),
        sampler: Sampler { temperature: 700, top_p: 800, top_k: 20, min_p: 0, presence_penalty: 1_500, frequency_penalty: 0, repetition_penalty: 1_000 },
        extraction_prompt: EXTRACTION_PROMPT,
    },
];

/// The row of a position; none for a name that is no position.
pub fn row(position: &Name) -> Option<&'static ModelRow> {
    TABLE.iter().find(|row| row.position == *position)
}

/// The row a value of the switch selects. A value that names no position reads as the default, the first: the core
/// takes no list of the values a key may hold. THE ONE REFERENCE OF THE SWITCH'S RULE: no run calls it today (a pack
/// with no body runs no Rust); the Dreamer reads the same sentence in its definition (`agents/dreamer/AGENT.md`,
/// "A value that names no position reads as the first"), and a test ties the two.
pub fn row_in_force(value: &Value) -> &'static ModelRow {
    match value {
        Value::Name(position) => row(position).unwrap_or(&TABLE[0]),
        _ => &TABLE[0],
    }
}

/// The table as the text of the pinned file [`FILE`]: one line for each position, fields in the order of
/// [`ModelRow`], fractions in thousandths.
pub fn table_text() -> String {
    let mut text = String::from(
        "# The Dreamer's model, by the position of the key `dreamer.model`\n\nposition | model | effort | thought budget (tokens) | answer (tokens) | context (tokens) | tries again on a length stop | schema | requests in flight | temperature | top_p | top_k | min_p | presence penalty | frequency penalty | repetition penalty (fractions in thousandths) | extraction prompt\n",
    );
    for position in &POSITIONS {
        let Some(r) = row(position) else { continue };
        let s = r.sampler;
        let schema = if r.schema_held { format!("schema held ({})", r.schema_held_through) } else { "no schema".to_string() };
        let in_flight = r.requests_in_flight.map_or("no limit measured".to_string(), |n| n.to_string());
        text.push_str(&format!(
            "{} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {}\n",
            r.position, r.model, r.effort, r.thought_budget_tokens, r.answer_tokens, r.context_tokens, r.tries_again_on_a_length_stop, schema, in_flight, s.temperature, s.top_p, s.top_k, s.min_p, s.presence_penalty, s.frequency_penalty, s.repetition_penalty, r.extraction_prompt,
        ));
    }
    text
}
