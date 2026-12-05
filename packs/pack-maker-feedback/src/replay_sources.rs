// PORTED FROM crates/oneiron/src/failure_signals/code_fix/subject.rs @ fc850abbb26 (lines 140-197) and the replay
// states of crates/oneiron/src/failure_signals/code_fix/exact.rs (lines 36-127) with
// crates/oneiron-records/src/failure_signals/code_fix/exact.rs (lines 7-19)
//! What an invented example is compared with, and which call its replay sends. The verbatim check reads every
//! text the Coach saw (OF-380 L1): the failure's own texts, each report it read as its JSON and each string in it
//! raw, and every message of the kept request whole. The failing call is replayed as it was kept, never rebuilt
//! when its capsule was erased or its route prompt is gone (FIX 1662, 6144, 6255).

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Ceiling on how deep a string holding JSON is read for its own strings.
pub const MAX_NESTED_JSON_DEPTH: usize = 16;

/// One part of a kept request's message: its text, or any other part as the JSON the request keeps.
#[derive(Debug, Clone, Copy)]
pub enum KeptPart<'a> {
    Text(&'a str),
    Other(&'a Value),
}

/// Every text the verbatim check compares an invented example with: `failure_texts` (the failure's own), each
/// report as its JSON and each string in it raw, and each message of the kept request whole, with a part that is
/// not text as its JSON and each string of such a part raw. Nothing is cut or skipped; blank texts are dropped and
/// the rest sorted and made unique.
#[must_use]
pub fn verbatim_sources(failure_texts: &[&str], reports: &[Value], kept_messages: &[Vec<KeptPart<'_>>]) -> Vec<String> {
    let mut sources: Vec<String> = failure_texts.iter().map(|text| (*text).to_owned()).collect();
    for report in reports {
        sources.push(report.to_string());
        string_leaves(report, &mut sources, 0);
    }
    for message in kept_messages {
        let mut whole = Vec::with_capacity(message.len());
        for part in message {
            match part {
                KeptPart::Text(text) => whole.push((*text).to_owned()),
                KeptPart::Other(value) => {
                    whole.push(value.to_string());
                    string_leaves(value, &mut sources, 0);
                }
            }
        }
        // The message whole, so a span across its parts is found too.
        sources.push(whole.join("\n\n"));
    }
    sources.retain(|text| !text.trim().is_empty());
    sources.sort_unstable();
    sources.dedup();
    sources
}

/// Each string in `value`, raw, so no escape in its JSON hides a copied span; a string that is a JSON object or
/// array itself (a tool's result) is read for its own strings too, to [`MAX_NESTED_JSON_DEPTH`].
fn string_leaves(value: &Value, out: &mut Vec<String>, depth: usize) {
    match value {
        Value::String(text) => {
            out.push(text.clone());
            if depth < MAX_NESTED_JSON_DEPTH
                && text.trim_start().starts_with(['{', '['])
                && let Ok(inner @ (Value::Array(_) | Value::Object(_))) = serde_json::from_str::<Value>(text)
            {
                string_leaves(&inner, out, depth + 1);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| string_leaves(item, out, depth)),
        Value::Object(fields) => fields.values().for_each(|item| string_leaves(item, out, depth)),
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

/// How a replay ran the real failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplayFidelity {
    /// The request the failing call sent, as it was sent.
    Exact,
    /// That request with each secret in it, or in its route prompt, masked into its handle.
    ExactMasked,
    /// Rebuilt from the failure's instructions, briefing and task.
    Rebuilt,
}

/// The fidelity of a replay that sends a kept request: exact when the copy is the request as sent.
#[must_use]
pub const fn kept_fidelity(as_sent: bool) -> ReplayFidelity {
    if as_sent { ReplayFidelity::Exact } else { ReplayFidelity::ExactMasked }
}

/// What the vault kept of the request a failing call sent, `R` being the kept request.
#[derive(Debug, Clone, PartialEq)]
pub enum KeptCall<R> {
    /// The request as kept.
    Kept(R),
    /// None was kept, or the copy no longer reads as kept: the replay rebuilds the call.
    NotKept,
    /// The capture withheld the request for `reasons`; a durable step's copy, when one reads, is `fallback`
    /// (FIX 6254, 6348).
    Withheld { reasons: Vec<String>, fallback: Option<R> },
    /// The call's capsule was erased with its actor: no replay of it runs, rebuilt or not (FIX 6144).
    Erased,
    /// The route prompt of the call's rung is withheld, retired or unreadable: as for an erase (FIX 6255).
    PromptUnavailable,
}

impl<R> KeptCall<R> {
    /// The state of a copy that was or was not found.
    pub fn of(copy: Option<R>) -> Self {
        copy.map_or(Self::NotKept, Self::Kept)
    }

    /// No replay of the call runs at all, rebuilt or not.
    #[must_use]
    pub const fn runs_none(&self) -> bool {
        matches!(self, Self::Erased | Self::PromptUnavailable)
    }

    /// The request a replay sends: the copy kept, or a withheld capture's fallback. `None`: rebuild the call, or
    /// once [`Self::runs_none`], run none.
    #[must_use]
    pub fn request(&self) -> Option<&R> {
        match self {
            Self::Kept(request) | Self::Withheld { fallback: Some(request), .. } => Some(request),
            Self::NotKept | Self::Withheld { fallback: None, .. } | Self::Erased | Self::PromptUnavailable => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_text_the_coach_saw_is_a_source_with_escapes_undone() {
        let report = json!({"note": "the \"quoted\" words", "nested": "{\"inner\": \"deep text here\"}"});
        let tool = json!({"type": "tool_result", "content": "[\"tool said this\"]"});
        let message = vec![KeptPart::Text("first part"), KeptPart::Other(&tool)];
        let sources = verbatim_sources(&["instructions", "  "], std::slice::from_ref(&report), &[message]);
        for expected in ["instructions", "the \"quoted\" words", "deep text here", "tool said this"] {
            assert!(sources.iter().any(|s| s == expected), "missing {expected}");
        }
        assert!(sources.contains(&report.to_string()));
        assert!(sources.iter().any(|s| s.starts_with("first part\n\n")), "the message whole");
        assert!(!sources.iter().any(|s| s.trim().is_empty()));
        let mut sorted = sources.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sources, sorted);
    }

    #[test]
    fn nested_json_in_strings_is_read_to_a_ceiling() {
        let mut value = json!("bottom words");
        for _ in 0..(MAX_NESTED_JSON_DEPTH + 4) {
            value = json!([value.to_string()]);
        }
        let mut out = Vec::new();
        string_leaves(&value, &mut out, 0);
        assert_eq!(out.len(), MAX_NESTED_JSON_DEPTH + 1);
    }

    #[test]
    fn an_erased_capsule_or_a_lost_prompt_runs_no_replay_and_a_withheld_one_uses_its_fallback() {
        assert!(KeptCall::<u8>::Erased.runs_none() && KeptCall::<u8>::PromptUnavailable.runs_none());
        assert_eq!(KeptCall::Erased.request(), None::<&u8>);
        assert_eq!(KeptCall::of(Some(1)).request(), Some(&1));
        assert_eq!(KeptCall::<u8>::of(None), KeptCall::NotKept);
        let withheld = KeptCall::Withheld { reasons: vec!["secret".to_owned()], fallback: Some(2) };
        assert_eq!((withheld.request(), withheld.runs_none()), (Some(&2), false));
        assert_eq!(kept_fidelity(true), ReplayFidelity::Exact);
        assert_eq!(kept_fidelity(false), ReplayFidelity::ExactMasked);
    }
}
