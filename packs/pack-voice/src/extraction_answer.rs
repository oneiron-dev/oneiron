// PORTED FROM crates/oneiron-server/src/voice_host/extraction.rs @ fc850abbb26
//! The small reading that names the things in unfinished words (lines 19 to
//! 26, 57 to 70, 175 to 223): the list shape the request asks the model for,
//! and the check of its answer. The call itself is the spine's nested
//! `model.generate` under `voice.early_recall.extract`; the old backend,
//! budget lease and timer are not carried.

use serde::Deserialize;

use crate::early_recall::{EarlyRecallRefusal, PartialTerms};

/// The longest answer read, in bytes. A ceiling set high (the answer is
/// asked for in at most `voice.early_recall.extract`'s output tokens):
/// past it the answer is refused (`ExtractionRefusal::AnswerTooLong`). The
/// lists inside are taken as they are, never refused by size (Rule 5).
pub const MAX_EXTRACTION_ANSWER_BYTES: usize = 1 << 20;

/// Why an extraction answer was refused. Each is a broken answer: early
/// recall skips this partial.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtractionRefusal {
    /// The model did not stop on its own, or the answer was not the model's.
    NotFinished,
    /// A part that is neither text nor reasoning, or no text at all.
    NotText,
    /// Not the JSON object asked for, or a key not asked for.
    NotTheForm,
    /// An item empty or holding a control character.
    BadItem,
    /// Longer than [`MAX_EXTRACTION_ANSWER_BYTES`].
    AnswerTooLong,
    /// More names and words than early recall takes.
    TooManyTerms,
}

/// One part of the model's answer, in wire order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerPart<'a> {
    Text(&'a str),
    /// A thinking model's reasoning: never parsed or spoken.
    Reasoning,
    /// Anything else (a tool call, an image).
    Other,
}

/// The JSON schema of the answer: an object with exactly the two lists,
/// each at most `max_items` items of 1 to `max_item_bytes` (16 and 128 by
/// default). The request asks for it; the answer is not refused for
/// breaking the counts.
#[must_use]
pub fn extraction_schema(max_items: u32, max_item_bytes: u32) -> String {
    let list = format!(
        r#"{{"type":"array","maxItems":{max_items},"items":{{"type":"string","minLength":1,"maxLength":{max_item_bytes}}}}}"#
    );
    format!(
        r#"{{"type":"object","additionalProperties":false,"required":["entity_labels","salient_terms"],"properties":{{"entity_labels":{list},"salient_terms":{list}}}}}"#
    )
}

/// The user message of the request: the heard text as a JSON object.
#[must_use]
pub fn extraction_input(text: &str) -> String {
    serde_json::json!({ "text": text }).to_string()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Extraction {
    entity_labels: Vec<String>,
    salient_terms: Vec<String>,
}

/// The names and words of an answer. `finished` says the model stopped on
/// its own and the answer is the assistant's. The text parts are joined in
/// wire order (FIX 11038, FIX 12516); reasoning beside them is skipped.
/// Empty lists are a good answer, not a fallback.
///
/// # Errors
/// Every [`ExtractionRefusal`].
pub fn read_extraction_answer(finished: bool, parts: &[AnswerPart<'_>]) -> Result<PartialTerms, ExtractionRefusal> {
    if !finished {
        return Err(ExtractionRefusal::NotFinished);
    }
    let mut answer = String::new();
    let mut blocks = 0_u32;
    for part in parts {
        match part {
            AnswerPart::Text(text) => {
                if answer.len().saturating_add(text.len()) > MAX_EXTRACTION_ANSWER_BYTES {
                    return Err(ExtractionRefusal::AnswerTooLong);
                }
                answer.push_str(text);
                blocks += 1;
            }
            AnswerPart::Reasoning => {}
            AnswerPart::Other => return Err(ExtractionRefusal::NotText),
        }
    }
    if blocks == 0 {
        return Err(ExtractionRefusal::NotText);
    }
    let extraction: Extraction = serde_json::from_str(&answer).map_err(|_| ExtractionRefusal::NotTheForm)?;
    for items in [&extraction.entity_labels, &extraction.salient_terms] {
        if items.iter().any(|item| item.trim().is_empty() || item.chars().any(char::is_control)) {
            return Err(ExtractionRefusal::BadItem);
        }
    }
    PartialTerms::cleaned(extraction.entity_labels, extraction.salient_terms).map_err(|refusal| match refusal {
        EarlyRecallRefusal::TooManyTerms => ExtractionRefusal::TooManyTerms,
        EarlyRecallRefusal::ZeroRows | EarlyRecallRefusal::RevisionMustAdvance => ExtractionRefusal::NotTheForm,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fix_11038_and_12516_text_blocks_join_in_order_and_reasoning_is_skipped() {
        let parts = [
            AnswerPart::Reasoning,
            AnswerPart::Text(r#"{"entity_labels":["Tokyo"],"#),
            AnswerPart::Text(r#""salient_terms":["launch"," launch "]}"#),
        ];
        let terms = read_extraction_answer(true, &parts).expect("read");
        assert_eq!(terms.entity_labels, vec!["Tokyo".to_owned()]);
        assert_eq!(terms.salient_terms, vec!["launch".to_owned()]);
    }

    #[test]
    fn a_broken_answer_is_refused_and_empty_lists_are_an_answer() {
        let empty = [AnswerPart::Text(r#"{"entity_labels":[],"salient_terms":[]}"#)];
        assert_eq!(read_extraction_answer(true, &empty), Ok(PartialTerms::default()));
        assert_eq!(read_extraction_answer(false, &empty), Err(ExtractionRefusal::NotFinished));
        assert_eq!(read_extraction_answer(true, &[AnswerPart::Reasoning]), Err(ExtractionRefusal::NotText));
        assert_eq!(read_extraction_answer(true, &[AnswerPart::Other]), Err(ExtractionRefusal::NotText));
        let extra = [AnswerPart::Text(r#"{"entity_labels":[],"salient_terms":[],"more":1}"#)];
        assert_eq!(read_extraction_answer(true, &extra), Err(ExtractionRefusal::NotTheForm));
        let blank = [AnswerPart::Text(r#"{"entity_labels":[" "],"salient_terms":[]}"#)];
        assert_eq!(read_extraction_answer(true, &blank), Err(ExtractionRefusal::BadItem));
        let control = [AnswerPart::Text("{\"entity_labels\":[\"a\\u0007\"],\"salient_terms\":[]}")];
        assert_eq!(read_extraction_answer(true, &control), Err(ExtractionRefusal::BadItem));
        let long = "x".repeat(MAX_EXTRACTION_ANSWER_BYTES + 1);
        assert_eq!(read_extraction_answer(true, &[AnswerPart::Text(&long)]), Err(ExtractionRefusal::AnswerTooLong));
    }

    #[test]
    fn the_schema_carries_the_settings_counts() {
        let schema: serde_json::Value = serde_json::from_str(&extraction_schema(16, 128)).expect("json");
        assert_eq!(schema["properties"]["entity_labels"]["maxItems"], 16);
        assert_eq!(schema["properties"]["salient_terms"]["items"]["maxLength"], 128);
        assert_eq!(extraction_input("a \"b\""), r#"{"text":"a \"b\""}"#);
    }
}
