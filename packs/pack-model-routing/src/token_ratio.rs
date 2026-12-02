// PORTED FROM crates/oneiron-server/src/models/token_ratio.rs @ fc850abbb26
//! How many tokens a request is at most, from its bytes and a model's measured ratio: values in, values out.
//!
//! PORT of old `crates/oneiron-server/src/models/token_ratio.rs`. Kept: a model's ratio is measured on a fixed
//! passage and a model with no measurement takes the cautious default; the estimate never undercounts a request
//! the provider would count higher. Replaced: the counting calls to a provider (a filler's) and the registry write.

use crate::forms::{ImageContent, Message, Part, ToolSpec};

/// Tokens for a thousand bytes of text, for a prompt and for an answer (old `PassageCounts`, as a ratio).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TokenRatio {
    pub prompt_milli: u64,
    pub answer_milli: u64,
}

impl TokenRatio {
    /// The ratio of a model nobody measured: one token a byte, which no tokenizer exceeds.
    pub const CAUTIOUS: TokenRatio = TokenRatio { prompt_milli: 1000, answer_milli: 1000 };
}

/// The ratio a count of the calibration passage gives (old `count_less_probe`, `o200k_counts`).
pub fn ratio_of(passage_bytes: u64, counted_tokens: u64) -> u64 {
    // A count that left nothing, or a passage of no bytes, is no measurement: the cautious default (old
    // `measure_missing` kept a ratio only when it was finite and above zero).
    if passage_bytes == 0 || counted_tokens == 0 {
        return TokenRatio::CAUTIOUS.prompt_milli;
    }
    let milli = (u128::from(counted_tokens) * 1000).div_ceil(u128::from(passage_bytes));
    u64::try_from(milli).unwrap_or(u64::MAX)
}

/// A count of a passage less the count of the probe word taken alone, which drops what a count endpoint adds
/// around the text (old `count_less_probe`); `None` when nothing is left.
pub fn counted_less_probe(counted: u64, probe: u64) -> Option<u64> {
    counted.checked_sub(probe).filter(|count| *count > 0)
}

/// The most input tokens these messages and tools are, by the ratio, rounded up.
pub fn input_tokens_at_most(messages: &[Message], tools: &[ToolSpec], ratio: &TokenRatio) -> u64 {
    // One pass over the request; its length is held by the walk's bounds (`bounds::PARTS`).
    let mut bytes: u128 = 0;
    for message in messages {
        bytes += ROLE_BYTES;
        for part in &message.parts {
            bytes += part_bytes(part);
        }
    }
    for tool in tools {
        bytes += (tool.name.len() + tool.description.len() + tool.input_schema.len()) as u128;
    }
    // A ratio of zero is no measurement: the cautious default.
    let milli = if ratio.prompt_milli == 0 { TokenRatio::CAUTIOUS.prompt_milli } else { ratio.prompt_milli };
    let tokens = (bytes * u128::from(milli)).div_ceil(1000);
    u64::try_from(tokens).unwrap_or(u64::MAX)
}

/// What a message's role and framing are counted as: the longest role word, so the estimate never undercounts.
const ROLE_BYTES: u128 = "assistant".len() as u128;

/// Every byte a part carries to the provider, text and its signatures, data and its media type.
fn part_bytes(part: &Part) -> u128 {
    let len = |text: &Option<String>| text.as_ref().map_or(0, String::len);
    let bytes = match part {
        Part::Text { text, signature } => text.len() + len(signature),
        Part::Reasoning { text, signature, data, .. } => text.len() + len(signature) + len(data),
        Part::ToolCall { call_id, name, input, signature } => call_id.len() + name.len() + input.len() + len(signature),
        Part::ToolResult { call_id, output, .. } => call_id.len() + output.len(),
        Part::Image { media_type, image: ImageContent::Base64 { data } } | Part::ImageMask { media_type, image: ImageContent::Base64 { data } } => media_type.len() + data.len(),
        Part::Image { media_type, image: ImageContent::Url { url } } | Part::ImageMask { media_type, image: ImageContent::Url { url } } => media_type.len() + url.len(),
        Part::Audio { media_type, data } => media_type.len() + data.len(),
        Part::Vector { values } => values.len() * 4,
        Part::Score { .. } => 8,
    };
    bytes as u128
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::Role;

    fn text(text: &str) -> Message {
        Message { role: Role::User, parts: vec![Part::Text { text: text.to_string(), signature: None }] }
    }

    #[test]
    fn a_ratio_is_tokens_a_thousand_bytes_rounded_up() {
        assert_eq!(ratio_of(4000, 1000), 250);
        assert_eq!(ratio_of(3, 1), 334, "never under the measurement");
    }

    #[test]
    fn a_model_with_no_measurement_takes_the_cautious_default() {
        assert_eq!(ratio_of(0, 10), TokenRatio::CAUTIOUS.prompt_milli);
        assert_eq!(ratio_of(10, 0), TokenRatio::CAUTIOUS.prompt_milli);
        assert_eq!(counted_less_probe(5, 5), None, "a count the probe takes whole left nothing");
        assert_eq!(counted_less_probe(4, 5), None);
        assert_eq!(counted_less_probe(9, 2), Some(7));
    }

    #[test]
    fn the_cautious_estimate_never_undercounts_a_byte() {
        let messages = [text("hello world")];
        let tools = [ToolSpec { name: "find".into(), description: "finds".into(), input_schema: "{}".into() }];
        let bytes = (ROLE_BYTES as u64) + 11 + 4 + 5 + 2;
        assert_eq!(input_tokens_at_most(&messages, &tools, &TokenRatio::CAUTIOUS), bytes);
        let measured = TokenRatio { prompt_milli: 250, answer_milli: 300 };
        assert_eq!(input_tokens_at_most(&messages, &tools, &measured), bytes.div_ceil(4));
        let unmeasured = TokenRatio { prompt_milli: 0, answer_milli: 0 };
        assert_eq!(input_tokens_at_most(&messages, &tools, &unmeasured), bytes, "a ratio of zero is no measurement");
    }
}
