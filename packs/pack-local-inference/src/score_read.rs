// PORTED FROM crates/oneiron-server/src/models/decision_read.rs @ fc850abbb26
//! The score of a typed question on local weights: the read the old decision door made over the llama runtime.
//!
//! One read is one completion forced to end at the position after each prompt (the end token is biased so far that
//! generation stops at once; the probabilities read are the ones before any sampler, which no bias touches). A
//! question's labels' share of those probabilities, normalized over its labels alone, is its readout. Each answer is
//! checked: no text came back and generation stopped at the forced end; a read that fails a check is refused whole,
//! never read as p = 0. A question one of whose labels fell below the top `n_probs` is sent once more alone over the
//! whole vocabulary.
//!
//! Kept: the request's fields, the order of the answers, every check and its failure, the reading of a label by its
//! id (by its spelling only in an answer with no ids), a label's last entry as its value, the normalization, the
//! retry rule, the label ids that must be distinct and apart from the end token. Not kept: the HTTP calls (the kind
//! of call `score` of the port), the identity of the answering process and the usage on the receipt (the spine's).

use std::collections::BTreeMap;

use serde_json::{Value as JsonValue, json};

/// Positions read: the one after the prompt. // CHOICE[recipe-constants]
pub const END_READ_TOKENS: u64 = 1;
/// The bias that forces the end token. // CHOICE[recipe-constants]
pub const END_TOKEN_BIAS: f64 = 1e9;
/// The floor a probability is read at before its logarithm, as measured. // CHOICE[recipe-constants]
pub const PROBABILITY_FLOOR: f64 = 1e-38;
/// Ceiling on the prompts of one read and on the labels of one question (values a caller chooses).
pub const PROMPTS_AT_MOST: usize = 1024;
pub const LABELS_AT_MOST: usize = 1024;

/// The fields each answer carries: as measured, the prompt it answers, and the process that answered it.
pub const RESPONSE_FIELDS: [&str; 10] = [
    "index",
    "model",
    "content",
    "completion_probabilities",
    "timings",
    "tokens_evaluated",
    "tokens_predicted",
    "stop_type",
    "stopped_eos",
    "truncated",
];

/// Why a read is refused whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScoreReadFailure {
    /// The answer is not the shape the runtime answers with (or a count is over its ceiling).
    Malformed,
    /// Text came back: generation did not end at the forced position.
    EmittedText,
    /// Generation stopped at the token cap, not at the end token.
    TokenCap,
    /// Generation stopped for another reason (a context or time limit).
    NotEndStop,
    /// A label is not among the probabilities listed.
    MissingLabels,
    /// Two labels are one token, or a label is the end token: they cannot be read apart.
    LabelsNotApart,
    /// A verbalizer is not exactly one token.
    NotOneToken,
}

/// The completion's body: `prompt` (one, or an array), forced to end at once, listing the top `n_probs` tokens.
pub fn score_request_body(prompt: JsonValue, end_token: u64, n_probs: u64) -> JsonValue {
    json!({
        "prompt": prompt,
        "n_predict": END_READ_TOKENS,
        "temperature": 0.0,
        "cache_prompt": true,
        "id_slot": -1,
        "stop": [],
        "response_fields": RESPONSE_FIELDS,
        "n_probs": n_probs,
        "post_sampling_probs": false,
        "logit_bias": [[end_token, END_TOKEN_BIAS]],
    })
}

/// The tokenize request for one verbalizer (`special` for the end token).
pub fn tokenize_request_body(text: &str, special: bool) -> JsonValue {
    json!({"content": text, "add_special": false, "parse_special": special})
}

/// The one token a tokenize answer names; a verbalizer of more tokens cannot be read at one position.
pub fn read_one_token(answer: &JsonValue) -> Result<u64, ScoreReadFailure> {
    match answer.get("tokens").and_then(JsonValue::as_array).map(Vec::as_slice) {
        Some([token]) => token
            .as_u64()
            .or_else(|| token.get("id").and_then(JsonValue::as_u64))
            .ok_or(ScoreReadFailure::Malformed),
        Some(_) => Err(ScoreReadFailure::NotOneToken),
        None => Err(ScoreReadFailure::Malformed),
    }
}

/// The label ids are distinct and none is the end token.
pub fn check_labels_apart(labels: &[u64], end_token: u64) -> Result<(), ScoreReadFailure> {
    let mut seen = std::collections::BTreeSet::new();
    let apart = labels.iter().all(|label| seen.insert(*label)) && !seen.contains(&end_token);
    if apart { Ok(()) } else { Err(ScoreReadFailure::LabelsNotApart) }
}

/// The answers in prompt order. The runtime answers one prompt with an object and several with an array; each
/// answer names the prompt it answers, once.
pub fn answers_in_prompt_order(body: JsonValue, prompts: usize) -> Result<Vec<JsonValue>, ScoreReadFailure> {
    if prompts > PROMPTS_AT_MOST {
        return Err(ScoreReadFailure::Malformed);
    }
    let replies = match body {
        JsonValue::Array(replies) => replies,
        reply @ JsonValue::Object(_) => vec![reply],
        _ => return Err(ScoreReadFailure::Malformed),
    };
    let mut ordered: Vec<Option<JsonValue>> = vec![None; prompts];
    for reply in replies {
        let slot = reply
            .get("index")
            .and_then(JsonValue::as_u64)
            .and_then(|index| usize::try_from(index).ok())
            .and_then(|index| ordered.get_mut(index))
            .ok_or(ScoreReadFailure::Malformed)?;
        if slot.replace(reply).is_some() {
            return Err(ScoreReadFailure::Malformed);
        }
    }
    ordered.into_iter().collect::<Option<Vec<_>>>().ok_or(ScoreReadFailure::Malformed)
}

/// The labels' log-probabilities, in label order, after the read's checks: no text, a stop at the forced end, one
/// probability row holding every label. `ids[i]` and `spellings[i]` name label `i`.
pub fn label_logprobs(answer: &JsonValue, ids: &[u64], spellings: &[String]) -> Result<Vec<f64>, ScoreReadFailure> {
    use ScoreReadFailure::Malformed;
    if ids.len() > LABELS_AT_MOST {
        return Err(Malformed);
    }
    let text = answer.get("content").and_then(JsonValue::as_str).ok_or(Malformed)?;
    if !text.trim().is_empty() {
        return Err(ScoreReadFailure::EmittedText);
    }
    let stop_type = answer.get("stop_type").and_then(JsonValue::as_str);
    let ended = stop_type == Some("eos") || answer.get("stopped_eos").and_then(JsonValue::as_bool) == Some(true);
    if !ended {
        // A native "limit" alone can also mean a context or time limit.
        let token_cap = stop_type == Some("limit")
            && answer.get("truncated").and_then(JsonValue::as_bool) == Some(false)
            && answer.get("tokens_predicted").and_then(JsonValue::as_u64).is_some_and(|n| n >= END_READ_TOKENS);
        return Err(if token_cap { ScoreReadFailure::TokenCap } else { ScoreReadFailure::NotEndStop });
    }
    let rows = answer.get("completion_probabilities").and_then(JsonValue::as_array).ok_or(Malformed)?;
    let [row] = rows.as_slice() else { return Err(Malformed) };
    // The current schema, then the older one.
    let entries = row.get("top_logprobs").or_else(|| row.get("probs")).and_then(JsonValue::as_array).ok_or(Malformed)?;
    // The first label of an id (or a spelling) is the one it reads as, as the old positional search found it.
    let mut by_id = BTreeMap::new();
    for (index, id) in ids.iter().enumerate() {
        by_id.entry(*id).or_insert(index);
    }
    let mut by_spelling = BTreeMap::new();
    for (index, spelling) in spellings.iter().enumerate().take(ids.len()) {
        by_spelling.entry(spelling.as_str()).or_insert(index);
    }
    let mut found: Vec<Option<f64>> = vec![None; ids.len()];
    for entry in entries {
        // A label is its id: another id spelled as a label is not that label. An older answer without ids, by
        // spelling.
        let index = match entry.get("id") {
            Some(id) => id.as_u64().and_then(|id| by_id.get(&id).copied()),
            None => entry
                .get("token")
                .or_else(|| entry.get("tok_str"))
                .and_then(JsonValue::as_str)
                .and_then(|text| by_spelling.get(text).copied()),
        };
        let Some(index) = index else { continue };
        let logprob = match entry.get("logprob") {
            Some(logprob) => logprob.as_f64(),
            None => entry.get("prob").and_then(JsonValue::as_f64).map(|p| p.max(PROBABILITY_FLOOR).ln()),
        }
        .filter(|logprob| logprob.is_finite())
        .ok_or(Malformed)?;
        // As measured, a label's last entry is its value.
        found[index] = Some(logprob);
    }
    found.into_iter().collect::<Option<Vec<_>>>().ok_or(ScoreReadFailure::MissingLabels)
}

/// The `n_probs` of the retry over the whole vocabulary, when the first read missed a label and the recipe names one.
pub fn whole_vocabulary_retry(first: &Result<Vec<f64>, ScoreReadFailure>, n_probs_full: Option<u64>) -> Option<u64> {
    n_probs_full.filter(|_| first.as_ref().err() == Some(&ScoreReadFailure::MissingLabels))
}

/// One question's labels normalized over its labels alone.
pub fn normalized(logprobs: &[f64]) -> Vec<f64> {
    let top = logprobs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let weights: Vec<f64> = logprobs.iter().map(|lp| (lp - top).exp()).collect();
    let total: f64 = weights.iter().sum();
    weights.iter().map(|weight| weight / total).collect()
}

/// A plain yes/no readout reports yes, then no, whichever the prompt listed first; a joint one lists yes first
/// already, and a choice keeps its order.
pub fn yes_first(mut readout: Vec<f64>, plain_yes_no: bool, recipe_lists_no_first: bool) -> Vec<f64> {
    if plain_yes_no && recipe_lists_no_first {
        readout.reverse();
    }
    readout
}

/// What one read may reserve, in tokens: each prompt's bytes (no tokenizer makes more tokens than bytes) and the one
/// position read, twice when the recipe retries a question over the whole vocabulary.
pub fn reserve_tokens(prompt_bytes: &[usize], recipe_retries: bool) -> u64 {
    let calls = 1 + u64::from(recipe_retries);
    prompt_bytes.iter().fold(0_u64, |total, bytes| {
        let bytes = u64::try_from(*bytes).unwrap_or(u64::MAX);
        total.saturating_add(bytes.saturating_add(1).saturating_mul(calls))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ended(entries: JsonValue) -> JsonValue {
        json!({"content": "", "stop_type": "eos", "completion_probabilities": [{"top_logprobs": entries}]})
    }

    fn spellings() -> Vec<String> {
        vec!["yes".into(), "no".into()]
    }

    #[test]
    fn the_request_biases_the_end_token_and_reads_before_any_sampler() {
        let body = score_request_body(json!(["a", "b"]), 2, 20);
        assert_eq!(body["logit_bias"], json!([[2, END_TOKEN_BIAS]]));
        assert_eq!(body["post_sampling_probs"], json!(false));
        assert_eq!(body["n_predict"], json!(1));
    }

    #[test]
    fn a_label_is_read_by_its_id_and_its_last_entry_wins() {
        let answer = ended(json!([
            {"id": 10, "token": "yes", "logprob": -0.5},
            {"id": 99, "token": "no", "logprob": -0.1},
            {"id": 11, "token": "no", "logprob": -2.0},
            {"id": 10, "token": "yes", "logprob": -0.25}
        ]));
        assert_eq!(label_logprobs(&answer, &[10, 11], &spellings()), Ok(vec![-0.25, -2.0]));
    }

    #[test]
    fn an_older_answer_with_no_ids_is_read_by_spelling_and_a_probability_by_its_floor() {
        let answer = json!({"content": " ", "stopped_eos": true,
            "completion_probabilities": [{"probs": [{"tok_str": "yes", "prob": 0.0}, {"tok_str": "no", "prob": 1.0}]}]});
        let read = label_logprobs(&answer, &[10, 11], &spellings()).unwrap();
        assert_eq!(read, vec![PROBABILITY_FLOOR.ln(), 0.0]);
    }

    #[test]
    fn a_read_that_fails_a_check_is_refused_whole_never_read_as_zero() {
        let ids = [10, 11];
        let text = json!({"content": "yes", "stop_type": "eos", "completion_probabilities": [{"top_logprobs": []}]});
        assert_eq!(label_logprobs(&text, &ids, &spellings()), Err(ScoreReadFailure::EmittedText));
        let cap = json!({"content": "", "stop_type": "limit", "truncated": false, "tokens_predicted": 1});
        assert_eq!(label_logprobs(&cap, &ids, &spellings()), Err(ScoreReadFailure::TokenCap));
        let other = json!({"content": "", "stop_type": "limit", "truncated": true, "tokens_predicted": 1});
        assert_eq!(label_logprobs(&other, &ids, &spellings()), Err(ScoreReadFailure::NotEndStop));
        let missing = ended(json!([{"id": 10, "logprob": -0.1}]));
        let first = label_logprobs(&missing, &ids, &spellings());
        assert_eq!(first, Err(ScoreReadFailure::MissingLabels));
        assert_eq!(whole_vocabulary_retry(&first, Some(150_000)), Some(150_000));
        assert_eq!(whole_vocabulary_retry(&first, None), None);
        let not_finite = ended(json!([{"id": 10, "logprob": null}, {"id": 11, "logprob": -1.0}]));
        assert_eq!(label_logprobs(&not_finite, &ids, &spellings()), Err(ScoreReadFailure::Malformed));
        let two_rows = json!({"content": "", "stop_type": "eos", "completion_probabilities": [{}, {}]});
        assert_eq!(label_logprobs(&two_rows, &ids, &spellings()), Err(ScoreReadFailure::Malformed));
    }

    #[test]
    fn answers_come_back_in_prompt_order_each_once() {
        let body = json!([{"index": 1, "n": "b"}, {"index": 0, "n": "a"}]);
        let ordered = answers_in_prompt_order(body, 2).unwrap();
        assert_eq!((ordered[0]["n"].clone(), ordered[1]["n"].clone()), (json!("a"), json!("b")));
        assert_eq!(answers_in_prompt_order(json!({"index": 0}), 1).map(|a| a.len()), Ok(1));
        let twice = json!([{"index": 0}, {"index": 0}]);
        assert_eq!(answers_in_prompt_order(twice, 2), Err(ScoreReadFailure::Malformed));
        assert_eq!(answers_in_prompt_order(json!([{"index": 0}]), 2), Err(ScoreReadFailure::Malformed));
        assert_eq!(answers_in_prompt_order(json!([{"index": 5}]), 1), Err(ScoreReadFailure::Malformed));
    }

    #[test]
    fn labels_on_one_token_or_on_the_end_token_cannot_be_read_apart() {
        assert_eq!(check_labels_apart(&[1, 2], 3), Ok(()));
        assert_eq!(check_labels_apart(&[1, 1], 3), Err(ScoreReadFailure::LabelsNotApart));
        assert_eq!(check_labels_apart(&[1, 3], 3), Err(ScoreReadFailure::LabelsNotApart));
        assert_eq!(read_one_token(&json!({"tokens": [7]})), Ok(7));
        assert_eq!(read_one_token(&json!({"tokens": [{"id": 7}]})), Ok(7));
        assert_eq!(read_one_token(&json!({"tokens": [7, 8]})), Err(ScoreReadFailure::NotOneToken));
    }

    #[test]
    fn a_readout_is_normalized_over_its_labels_and_reported_yes_first() {
        let readout = normalized(&[0.0, (1.0_f64 / 3.0).ln()]);
        assert!((readout[0] - 0.75).abs() < 1e-12 && (readout[1] - 0.25).abs() < 1e-12);
        assert_eq!(yes_first(vec![0.2, 0.8], true, true), vec![0.8, 0.2]);
        assert_eq!(yes_first(vec![0.2, 0.8], false, true), vec![0.2, 0.8]);
        assert_eq!(reserve_tokens(&[10, 4], true), 32);
    }
}
