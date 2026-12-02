// PORTED FROM crates/oneiron-speech/src/asr/soniox.rs @ fc850abbb26
//! Soniox's classes and frame codecs. PORT of `crates/oneiron-speech/src/asr/soniox.rs` (222) without its
//! transport, and the pure frames of `crates/oneiron-server/src/models/soniox.rs` (669: `config`, the keep-alive,
//! `carry`, `asr_event`: [`SonioxCarry`]). The live socket is a session of the broker (need G25): only these frames are built now.

use crate::forms::{Failure, FailureClass, WireResult};
use serde_json::Value;

/// Old `RETRIABLE_ERROR_CODES`: Soniox's codes that hand on.
pub const RETRIABLE_ERROR_CODES: [u64; 5] = [408, 500, 502, 503, 504];
/// Old `FINALIZE`.
pub const FINALIZE: &str = r#"{"type":"finalize"}"#;
/// The keep-alive frame sent after the Setting `wire_speech_soniox.keep_alive_secs` of silence.
pub const KEEP_ALIVE: &str = r#"{"type":"keepalive"}"#;

/// One token heard (old `AsrToken`): its times and its confidence as Soniox said them, each absent when Soniox
/// named none (an absent time is not the time 0), a fraction of a millisecond kept.
#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub text: String,
    pub start_ms: Option<f64>,
    pub end_ms: Option<f64>,
    pub confidence: Option<f64>,
    pub is_final: bool,
}

/// What one frame of Soniox's tells (old `SonioxUpdate` with the kinds of old `AsrEvent`), in the order Soniox said it.
/// `Final`, `Endpoint` and `Finalized` are added beside the spine's two: the old reader told them apart.
#[derive(Clone, Debug, PartialEq)]
pub enum SonioxUpdate {
    /// The hypothesis: the words made final so far, then the replaceable ones (old `Partial`).
    Tokens(Vec<Token>),
    /// The stream ended (old `finished`, `Closed`).
    Finished,
    /// The words made final, handed back once (old `Final`).
    Final(Vec<Token>),
    /// Soniox's own endpoint, advisory: its words stay pending until the owner cuts (old `<end>`).
    Endpoint,
    /// A finalize the host asked for is done; its words came in the `Final` just before (old `<fin>`).
    Finalized,
}

fn invalid(detail: &str) -> Failure {
    Failure { detail: detail.into(), ..Failure::of(FailureClass::InvalidRequest) }
}

/// Old `retriable_error`: a frame that names a code of [`RETRIABLE_ERROR_CODES`] is a failure that hands on.
pub fn retriable_error(frame: &Value) -> Option<Failure> {
    let code = frame.get("error_code")?.as_u64()?;
    RETRIABLE_ERROR_CODES.contains(&code).then(|| Failure { detail: format!("soniox: provider error: {code}"), ..Failure::of(FailureClass::ServerError) })
}

/// Old `classify_soniox_limit` (`crates/oneiron-server/src/models/soniox/quota.rs`, FIX 9515): an error frame of
/// code 429 or 402 is a limit (a rate limit or a spent quota, and spent credit), its words read as any provider's
/// error body's; none for any other frame. The detail holds the code and none of the provider's words.
pub fn limit_error(frame: &Value) -> Option<Failure> {
    let status = frame.get("error_code")?.as_u64().and_then(|code| u16::try_from(code).ok()).filter(|code| [429, 402].contains(code))?;
    let message = frame.get("error_message").and_then(Value::as_str).unwrap_or_default();
    let limit = crate::wire_common::limit_failure(status, &[], &serde_json::json!({ "error": { "message": message } }));
    Some(Failure { detail: format!("soniox: provider error: {status}"), ..limit })
}

/// Old server `config`: the first frame of a stream: what it hears, and how, with the caller's language hints.
pub fn config_frame(api_model: &str, sample_rate: u32, channels: u16, language_hints: &[String]) -> String {
    serde_json::json!({
        "model": api_model,
        "audio_format": "pcm_s16le",
        "sample_rate": sample_rate,
        "num_channels": channels,
        "enable_endpoint_detection": true,
        "language_hints": language_hints,
    })
    .to_string()
}

/// Old `optional_number` with the checks of old `AsrEvent::validate`: absent stays absent, else a finite number
/// that is not negative and not above `most`.
fn optional_number(token: &Value, key: &str, most: f64, detail: &str) -> WireResult<Option<f64>> {
    match token.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => match value.as_f64() {
            Some(number) if number.is_finite() && (0.0..=most).contains(&number) => Ok(Some(number)),
            _ => Err(invalid(detail)),
        },
    }
}

/// The reading of one stream's frames (old `SonioxAsrClient` without its transport): a fresh one for each segment.
#[derive(Debug, Default)]
pub struct SonioxFrames {
    /// Finalizes sent whose `<fin>` has not come back.
    finalizing: usize,
    final_tokens: Vec<Token>,
    ended: bool,
}

impl SonioxFrames {
    pub fn new() -> SonioxFrames {
        SonioxFrames::default()
    }
    /// Old `finalize`: the owner's cut, the frame to send; none once the stream ended.
    pub fn finalize(&mut self) -> Option<&'static str> {
        if self.ended {
            return None;
        }
        self.finalizing = self.finalizing.saturating_add(1);
        Some(FINALIZE)
    }
    /// Old `finalizing`: a finalize waits for its `<fin>`.
    pub fn finalizing(&self) -> bool {
        self.finalizing > 0
    }
    /// Old `dropped`: after the socket dropped, the words made final that nothing handed back, and how many
    /// finalizes never got their `<fin>`. The stream hears nothing more.
    pub fn dropped(&mut self) -> (Vec<Token>, usize) {
        self.ended = true;
        (std::mem::take(&mut self.final_tokens), std::mem::take(&mut self.finalizing))
    }
    /// Old `receive`: final tokens gather until `<fin>` or `finished`; other tokens are replaceable. An error frame
    /// is the stream's failure (a limit by [`limit_error`]; a code of [`RETRIABLE_ERROR_CODES`] hands on).
    pub fn receive(&mut self, frame: &Value) -> WireResult<Vec<SonioxUpdate>> {
        if frame.get("error_code").is_some() || frame.get("error_message").is_some() {
            return Err(limit_error(frame).or_else(|| retriable_error(frame)).unwrap_or_else(|| match frame.get("error_code").and_then(Value::as_u64) {
                Some(code) => invalid(&format!("soniox: provider error: {code}")),
                None => invalid("soniox: provider error"),
            }));
        }
        let mut updates = Vec::new();
        let mut partial = Vec::new();
        if let Some(tokens) = frame.get("tokens") {
            for token in tokens.as_array().ok_or(invalid("soniox tokens must be an array"))? {
                let text = token["text"].as_str().ok_or(invalid("soniox token text missing"))?;
                match text {
                    "<end>" => {
                        updates.push(SonioxUpdate::Endpoint);
                        continue;
                    }
                    "<fin>" => {
                        self.finalizing = self.finalizing.checked_sub(1).ok_or(invalid("soniox finalized unasked"))?;
                        self.flush(&mut updates)?;
                        updates.push(SonioxUpdate::Finalized);
                        continue;
                    }
                    _ => {}
                }
                let is_final = token["is_final"].as_bool().ok_or(invalid("soniox final flag missing"))?;
                let (start_ms, end_ms) = (optional_number(token, "start_ms", f64::MAX, "soniox token time")?, optional_number(token, "end_ms", f64::MAX, "soniox token time")?);
                if let (Some(start), Some(end)) = (start_ms, end_ms)
                    && end < start
                {
                    return Err(invalid("soniox token end precedes its start"));
                }
                let confidence = optional_number(token, "confidence", 1.0, "soniox token confidence")?;
                let normalized = Token { text: text.into(), start_ms, end_ms, confidence, is_final };
                if is_final { self.final_tokens.push(normalized) } else { partial.push(normalized) }
            }
        }
        if frame.get("finished").and_then(Value::as_bool) == Some(true) {
            self.flush(&mut updates)?;
            updates.push(SonioxUpdate::Finished);
            self.ended = true;
        } else if !self.final_tokens.is_empty() || !partial.is_empty() {
            let mut hypothesis = self.final_tokens.clone();
            hypothesis.extend(partial);
            updates.push(SonioxUpdate::Tokens(hypothesis));
        }
        Ok(updates)
    }
    /// The words made final so far, as one `Final`; a final whose text is blank is refused (old `validate`).
    fn flush(&mut self, updates: &mut Vec<SonioxUpdate>) -> WireResult<()> {
        if !self.final_tokens.is_empty() {
            if self.final_tokens.iter().all(|token| token.text.trim().is_empty()) {
                return Err(invalid("soniox final transcript empty"));
            }
            updates.push(SonioxUpdate::Final(std::mem::take(&mut self.final_tokens)));
        }
        Ok(())
    }
}

/// Old server `carry` and `set_aside` (`crates/oneiron-server/src/models/soniox.rs`): one hearing is several
/// segments, each a stream of its own (a fresh [`SonioxFrames`]). The words a segment made final that no cut of the
/// owner's finalized carry over to the utterance still open: they lead the next hypothesis and the next `Final`,
/// and are never an owner's `Final` by themselves. Only the owner's cut, answered by `<fin>`, finalizes one.
#[derive(Debug, Default)]
pub struct SonioxCarry {
    carried: Vec<Token>,
}

impl SonioxCarry {
    pub fn new() -> SonioxCarry {
        SonioxCarry::default()
    }
    /// Old `carry`: one frame's updates as the hearing hands them on. `segment_ending`: the host asked this segment
    /// to end; `hearing_ending`: the owner's audio ended. A segment's `Finished` is not handed on (the hearing's own
    /// end follows it); one that came unasked is refused.
    pub fn carry(&mut self, updates: Vec<SonioxUpdate>, segment_ending: bool, hearing_ending: bool) -> WireResult<Vec<SonioxUpdate>> {
        let mut out = Vec::with_capacity(updates.len());
        let mut updates = updates.into_iter().peekable();
        while let Some(update) = updates.next() {
            match update {
                SonioxUpdate::Finalized => {
                    if !self.carried.is_empty() {
                        out.push(SonioxUpdate::Final(std::mem::take(&mut self.carried)));
                    }
                    out.push(SonioxUpdate::Finalized);
                }
                // The owner's cut: `<fin>` follows its words.
                SonioxUpdate::Final(tokens) if matches!(updates.peek(), Some(SonioxUpdate::Finalized)) => {
                    let mut all = std::mem::take(&mut self.carried);
                    all.extend(tokens);
                    out.push(SonioxUpdate::Final(all));
                }
                // A segment's `finished`: words no cut finalized.
                SonioxUpdate::Final(tokens) => {
                    if !hearing_ending {
                        self.carried.extend(tokens);
                        out.push(SonioxUpdate::Tokens(self.carried.clone()));
                    }
                }
                SonioxUpdate::Tokens(tokens) if !self.carried.is_empty() => {
                    let mut all = self.carried.clone();
                    all.extend(tokens);
                    out.push(SonioxUpdate::Tokens(all));
                }
                SonioxUpdate::Finished => {
                    if !segment_ending {
                        return Err(invalid("soniox: the stream finished unasked"));
                    }
                    if hearing_ending {
                        self.carried.clear();
                    }
                }
                other => out.push(other),
            }
        }
        Ok(out)
    }
    /// Old `set_aside`: a segment that dropped hands over the final words nothing handed back
    /// ([`SonioxFrames::dropped`]); they are carried, and lead a hypothesis at once when there are any.
    pub fn dropped(&mut self, words: Vec<Token>) -> Option<SonioxUpdate> {
        self.carried.extend(words);
        (!self.carried.is_empty()).then(|| SonioxUpdate::Tokens(self.carried.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn words_a_rolled_over_segment_made_final_lead_the_next_final_and_are_never_an_owners_final_alone() {
        let token = |text: &str| Token { text: text.into(), start_ms: Some(0.0), end_ms: Some(1.0), confidence: None, is_final: true };
        let mut carry = SonioxCarry::new();
        // The first segment ends at its bound: its final words are carried and shown as a hypothesis, not a Final.
        let out = carry.carry(vec![SonioxUpdate::Final(vec![token("one")]), SonioxUpdate::Finished], true, false).unwrap();
        assert_eq!(out, vec![SonioxUpdate::Tokens(vec![token("one")])]);
        // The next segment's hypothesis and the owner's cut are led by them, once.
        let out = carry.carry(vec![SonioxUpdate::Tokens(vec![token(" two")])], false, false).unwrap();
        assert_eq!(out, vec![SonioxUpdate::Tokens(vec![token("one"), token(" two")])]);
        let out = carry.carry(vec![SonioxUpdate::Final(vec![token(" two")]), SonioxUpdate::Finalized], false, false).unwrap();
        assert_eq!(out, vec![SonioxUpdate::Final(vec![token("one"), token(" two")]), SonioxUpdate::Finalized]);
        let out = carry.carry(vec![SonioxUpdate::Tokens(vec![token("three")])], false, false).unwrap();
        assert_eq!(out, vec![SonioxUpdate::Tokens(vec![token("three")])], "carried words are handed back once");
        // A dropped segment's final words are carried; a cut with no words of its own finalizes them.
        assert_eq!(carry.dropped(vec![token("four")]), Some(SonioxUpdate::Tokens(vec![token("four")])));
        assert_eq!(carry.carry(vec![SonioxUpdate::Finalized], false, false).unwrap(), vec![SonioxUpdate::Final(vec![token("four")]), SonioxUpdate::Finalized]);
        // A stream that finished unasked is refused; once the owner's audio ended, nothing is carried on.
        assert!(carry.carry(vec![SonioxUpdate::Finished], false, false).is_err());
        assert!(carry.carry(vec![SonioxUpdate::Final(vec![token("five")]), SonioxUpdate::Finished], true, true).unwrap().is_empty());
        assert_eq!(carry.dropped(Vec::new()), None);
    }

    #[test]
    fn the_first_frame_names_the_callers_language_hints() {
        let frame: Value = serde_json::from_str(&config_frame("stand-in-model", 16_000, 1, &["en".to_string(), "ja".to_string()])).unwrap();
        assert_eq!(frame, json!({ "model": "stand-in-model", "audio_format": "pcm_s16le", "sample_rate": 16000, "num_channels": 1, "enable_endpoint_detection": true, "language_hints": ["en", "ja"] }));
    }

    fn word(text: &str, is_final: bool) -> Value {
        json!({ "text": text, "is_final": is_final, "start_ms": 10, "end_ms": 20 })
    }

    #[test]
    fn the_owners_cut_hands_back_its_final_words_once_and_an_unasked_fin_is_refused() {
        let mut frames = SonioxFrames::new();
        let updates = frames.receive(&json!({ "tokens": [word("hi", true), word(" there", false)] })).unwrap();
        assert!(matches!(&updates[..], [SonioxUpdate::Tokens(tokens)] if tokens.len() == 2));
        assert_eq!(frames.finalize(), Some(FINALIZE));
        assert!(frames.finalizing());
        let updates = frames.receive(&json!({ "tokens": [word("<fin>", true)] })).unwrap();
        assert!(matches!(&updates[..], [SonioxUpdate::Final(tokens), SonioxUpdate::Finalized] if tokens[0].text == "hi"));
        assert!(!frames.finalizing());
        assert!(frames.receive(&json!({ "tokens": [word("<fin>", true)] })).is_err());
    }

    #[test]
    fn an_endpoint_is_advisory_and_finished_flushes_and_ends() {
        let mut frames = SonioxFrames::new();
        let updates = frames.receive(&json!({ "tokens": [word("a", true), word("<end>", true)] })).unwrap();
        assert!(matches!(&updates[..], [SonioxUpdate::Endpoint, SonioxUpdate::Tokens(_)]));
        let updates = frames.receive(&json!({ "finished": true })).unwrap();
        assert!(matches!(&updates[..], [SonioxUpdate::Final(_), SonioxUpdate::Finished]));
        assert_eq!(frames.finalize(), None);
    }

    #[test]
    fn a_dropped_socket_returns_the_words_and_the_unanswered_finalizes() {
        let mut frames = SonioxFrames::new();
        frames.receive(&json!({ "tokens": [word("a", true)] })).unwrap();
        frames.finalize();
        frames.finalize();
        let (words, waiting) = frames.dropped();
        assert_eq!((words.len(), waiting), (1, 2));
        assert_eq!(frames.finalize(), None);
    }

    #[test]
    fn bad_frames_are_refused_and_a_retriable_code_hands_on() {
        let mut frames = SonioxFrames::new();
        assert_eq!(frames.receive(&json!({ "error_code": 503, "error_message": "busy" })).unwrap_err().class, FailureClass::ServerError);
        assert_eq!(frames.receive(&json!({ "error_code": 401 })).unwrap_err().class, FailureClass::InvalidRequest);
        assert!(frames.receive(&json!({ "tokens": {} })).is_err());
        assert!(frames.receive(&json!({ "tokens": [{ "text": "a" }] })).is_err());
        assert!(frames.receive(&json!({ "tokens": [{ "text": "a", "is_final": false, "start_ms": -1 }] })).is_err());
        assert!(frames.receive(&json!({ "tokens": [{ "text": "a", "is_final": false, "start_ms": 9, "end_ms": 3 }] })).is_err());
        assert!(frames.receive(&json!({ "tokens": [{ "text": "a", "is_final": false, "confidence": 1.5 }] })).is_err());
        assert!(frames.receive(&json!({ "tokens": [word(" ", true)], "finished": true })).is_err());
        assert!(retriable_error(&json!({ "error_code": 400 })).is_none());
        let config: Value = serde_json::from_str(&config_frame("stt-rt", 16_000, 1, &[])).unwrap();
        assert_eq!((config["sample_rate"].as_u64(), config["enable_endpoint_detection"].as_bool()), (Some(16_000), Some(true)));
    }
    /// Old `AsrToken`: a token's times and confidence are optional numbers. One Soniox did not name stays absent,
    /// apart from a zero it did name; a fraction of a millisecond is kept; the confidence is carried, not dropped.
    #[test]
    fn a_tokens_times_and_confidence_are_carried_as_soniox_said_them_absent_apart_from_zero() {
        let mut frames = SonioxFrames::new();
        let frame = json!({ "tokens": [{ "text": "a", "is_final": false }, { "text": "b", "is_final": false, "start_ms": 0, "end_ms": 12.5, "confidence": 0.75 }] });
        let updates = frames.receive(&frame).expect("reads");
        let [SonioxUpdate::Tokens(tokens)] = updates.as_slice() else { panic!("one hypothesis: {updates:?}") };
        assert_eq!((tokens[0].start_ms, tokens[0].end_ms, tokens[0].confidence), (None, None, None));
        assert_eq!((tokens[1].start_ms, tokens[1].end_ms, tokens[1].confidence), (Some(0.0), Some(12.5), Some(0.75)));
    }

    /// Old `classify_soniox_limit` (`crates/oneiron-server/src/models/soniox/quota.rs`, FIX 9515): an error frame
    /// of code 429 or 402 is a limit in the providers' one vocabulary, its words read as any error body's; the
    /// offer rests and the next is tried. It is never an invalid request, which would end the call.
    #[test]
    fn an_error_frame_of_code_429_or_402_is_a_limit_and_any_other_unlisted_code_an_invalid_request() {
        let failed = |code: u64, message: &str| SonioxFrames::new().receive(&json!({ "error_code": code, "error_message": message })).unwrap_err();
        let rate = failed(429, "Too many requests");
        assert_eq!((rate.class, rate.spent), (FailureClass::RateLimited, None));
        let window = failed(429, "Monthly usage limit reached");
        assert_eq!((window.class, window.spent), (FailureClass::QuotaSpent, Some(crate::forms::SpentKind::Window)));
        let credit = failed(402, "Payment required");
        assert_eq!((credit.class, credit.spent), (FailureClass::QuotaSpent, Some(crate::forms::SpentKind::Credit)));
        assert!(rate.detail.len() <= 32 && !rate.detail.contains("Too many"), "no words of the provider's in the detail");
        assert_eq!(failed(400, "bad audio").class, FailureClass::InvalidRequest);
    }
}
