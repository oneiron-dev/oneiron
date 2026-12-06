// PORTED FROM crates/oneiron/src/memory/recall/presentation.rs @ fc850abbb26
// lines 1 to 64, with crates/oneiron/src/memory/recall/render_budget.rs (lines 1 to 13),
// crates/oneiron/src/memory/recall/call_mode.rs (lines 1 to 38) and the call effort of
// crates/oneiron-verb-wire/src/memory/recall/call_mode.rs (lines 10 to 45).
//! How a reply reads: the hedge word of a row's confidence, the eight forms a reply is written in, the token
//! budget it is cut to, and what an asked effort and deadline resolve to (call mode is light effort under the
//! call deadline).

use crate::effort_plan::Effort;

/// The token budget of a reply when neither the caller nor its reader names one (the default of the
/// Setting `recall.reader_budget` for a reader whose window is unknown).
pub const READER_TOKEN_BUDGET: usize = 4_000;
/// The call deadline when the caller names none (the default of `recall.deadline_ms.call`).
pub const CALL_DEADLINE_MS: u64 = 100;
/// Light effort's deadline when the caller names none (old FIX 11572; the default of
/// `recall.deadline_ms.default`).
pub const DEFAULT_DEADLINE_MS: u64 = 5_000;

/// The band a claim's producer gave it, or the house table put it in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimBand {
    Low,
    Medium,
    High,
    Certain,
}

/// The hedge word a claim's stored band reads as (old FIX 7761): the band, never a cutoff applied to its
/// number here.
pub fn hedge_word_for_band(band: ClaimBand) -> &'static str {
    match band {
        ClaimBand::Certain => "confident",
        ClaimBand::High => "likely",
        ClaimBand::Medium => "tentative",
        ClaimBand::Low => "uncertain",
    }
}

/// The hedge word of a row that is not a claim and so has no band: over its calibrated confidence, never
/// over its rank.
pub fn hedge_word_for_confidence(confidence: f32) -> &'static str {
    if confidence >= 0.9 {
        "confident"
    } else if confidence >= 0.7 {
        "likely"
    } else if confidence >= 0.4 {
        "tentative"
    } else {
        "uncertain"
    }
}

/// The forms a reply is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplyForm {
    Toon,
    Markdown,
    Json,
    Yaml,
    Plaintext,
    OpenaiCompat,
    AnthropicMessages,
    Gemini,
}

/// The names of the forms, in the order a refusal lists them.
pub const REPLY_FORM_NAMES: [&str; 8] = [
    "toon",
    "md",
    "json",
    "yaml",
    "txt",
    "openai-compat",
    "anthropic-messages",
    "gemini",
];

/// The form a name stands for; `None` for any other word (the error word `recall.unknown_form`, whose hint
/// lists `REPLY_FORM_NAMES`).
pub fn reply_form_from_name(name: &str) -> Option<ReplyForm> {
    Some(match name {
        "openai-compat" => ReplyForm::OpenaiCompat,
        "anthropic-messages" => ReplyForm::AnthropicMessages,
        "gemini" => ReplyForm::Gemini,
        "json" => ReplyForm::Json,
        "yaml" => ReplyForm::Yaml,
        "toon" => ReplyForm::Toon,
        "md" => ReplyForm::Markdown,
        "txt" => ReplyForm::Plaintext,
        _ => return None,
    })
}

/// `text` cut to `max_chars` characters, with an ellipsis when cut.
pub fn truncate_text(text: &str, max_chars: usize) -> String {
    match text.char_indices().nth(max_chars) {
        None => text.to_owned(),
        Some((end, _)) => {
            let mut out = text[..end].to_owned();
            out.push('…');
            out
        }
    }
}

/// The token budget a reply is cut to, in the one order every door takes (old FIX 9962): the caller's own;
/// else the window budget of the reader the caller named; else `READER_TOKEN_BUDGET`. Zero is no cut.
pub fn render_token_budget(caller: Option<u64>, reader: Option<u64>) -> usize {
    caller
        .or(reader)
        .map_or(READER_TOKEN_BUDGET, |budget| usize::try_from(budget).unwrap_or(usize::MAX))
}

/// The effort a caller may ask for: an effort, or call mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskedEffort {
    Level(Effort),
    /// Light effort under a hard deadline, for a live call.
    Call,
}

impl AskedEffort {
    /// The asked effort a word stands for: `call` or an effort's name.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "call" => Some(Self::Call),
            level => Effort::from_name(level).map(Self::Level),
        }
    }
}

/// A deadline of zero milliseconds: no read could answer by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZeroDeadline;

/// What an asked effort and deadline resolve to: the effort it runs at, and the deadline it answers by, if
/// any. Omitted, the effort is `default_effort`; call mode with no deadline of its own takes
/// `call_deadline_ms`; light with none takes `light_deadline_ms`. A caller's own deadline wins; zero is
/// refused, and no upper bound refuses one (`// CHOICE[RANK-2]`: the old 60,000 ms bound is not carried).
pub fn resolve_effort_and_deadline(
    asked: Option<AskedEffort>,
    deadline_ms: Option<u64>,
    default_effort: Effort,
    call_deadline_ms: u64,
    light_deadline_ms: u64,
) -> Result<(Effort, Option<u64>), ZeroDeadline> {
    if deadline_ms == Some(0) {
        return Err(ZeroDeadline);
    }
    let asked = asked.unwrap_or(AskedEffort::Level(default_effort));
    let deadline = deadline_ms
        .or((asked == AskedEffort::Call).then_some(call_deadline_ms))
        .or((asked == AskedEffort::Level(Effort::Light)).then_some(light_deadline_ms));
    let effort = match asked {
        AskedEffort::Call => Effort::Light,
        AskedEffort::Level(effort) => effort,
    };
    Ok((effort, deadline))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_claim_reads_by_its_band_and_another_row_by_its_number() {
        assert_eq!(hedge_word_for_band(ClaimBand::Certain), "confident");
        assert_eq!(hedge_word_for_band(ClaimBand::Low), "uncertain");
        assert_eq!(hedge_word_for_confidence(0.9), "confident");
        assert_eq!(hedge_word_for_confidence(0.89), "likely");
        assert_eq!(hedge_word_for_confidence(0.4), "tentative");
        assert_eq!(hedge_word_for_confidence(0.39), "uncertain");
        assert_eq!(hedge_word_for_confidence(f32::NAN), "uncertain");
    }

    #[test]
    fn every_form_name_reads_and_another_word_is_refused() {
        for name in REPLY_FORM_NAMES {
            assert!(reply_form_from_name(name).is_some(), "{name}");
        }
        assert_eq!(reply_form_from_name("markdown"), None);
        assert_eq!(reply_form_from_name("md"), Some(ReplyForm::Markdown));
    }

    #[test]
    fn text_is_cut_by_characters_not_bytes() {
        assert_eq!(truncate_text("héllo", 5), "héllo");
        assert_eq!(truncate_text("héllo", 2), "hé…");
        assert_eq!(truncate_text("", 0), "");
        assert_eq!(truncate_text("a", 0), "…");
    }

    #[test]
    fn the_callers_budget_wins_then_the_readers_then_the_default() {
        assert_eq!(render_token_budget(Some(0), Some(9)), 0);
        assert_eq!(render_token_budget(None, Some(9)), 9);
        assert_eq!(render_token_budget(None, None), READER_TOKEN_BUDGET);
    }

    #[test]
    fn call_mode_is_light_effort_under_the_call_deadline() {
        let resolve = |asked, deadline| resolve_effort_and_deadline(asked, deadline, Effort::Medium, CALL_DEADLINE_MS, DEFAULT_DEADLINE_MS);
        assert_eq!(resolve(Some(AskedEffort::Call), None), Ok((Effort::Light, Some(100))));
        assert_eq!(resolve(Some(AskedEffort::Call), Some(7)), Ok((Effort::Light, Some(7))));
        assert_eq!(resolve(Some(AskedEffort::Level(Effort::Light)), None), Ok((Effort::Light, Some(5_000))));
        assert_eq!(resolve(None, None), Ok((Effort::Medium, None)));
        assert_eq!(resolve(None, Some(0)), Err(ZeroDeadline));
        assert_eq!(resolve(Some(AskedEffort::Level(Effort::Max)), Some(3_600_000)), Ok((Effort::Max, Some(3_600_000))));
        assert_eq!(AskedEffort::from_name("call"), Some(AskedEffort::Call));
        assert_eq!(AskedEffort::from_name("xhigh"), Some(AskedEffort::Level(Effort::Xhigh)));
    }
}
