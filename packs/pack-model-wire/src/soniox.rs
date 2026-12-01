// PORTED FROM crates/oneiron-speech/src/asr/soniox.rs @ fc850abbb26
//! Soniox's classes and frame codecs. PORT of `crates/oneiron-speech/src/asr/soniox.rs` (222) without its
//! transport, and the pure frames of `crates/oneiron-server/src/models/soniox.rs` (669: `config`, the keep-alive,
//! `carry`, `asr_event`). The live socket is a session of the broker (need G25): only these frames are built now.

use crate::forms::{Failure, FailureClass, WireResult};
use serde_json::Value;

/// Old `RETRIABLE_ERROR_CODES`: Soniox's codes that hand on.
pub const RETRIABLE_ERROR_CODES: [u64; 5] = [408, 500, 502, 503, 504];
/// Old `FINALIZE`.
pub const FINALIZE: &str = r#"{"type":"finalize"}"#;
/// The keep-alive frame sent after the Setting `wire_speech_soniox.keep_alive_secs` of silence.
pub const KEEP_ALIVE: &str = r#"{"type":"keepalive"}"#;

/// One token heard (old `AsrToken`).
#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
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

/// Old server `config`: the first frame of a stream.
/// The old frame named the provider's `language_hints` too; this signature carries none, so none go.
pub fn config_frame(api_model: &str, sample_rate: u32, channels: u16) -> String {
    serde_json::json!({
        "model": api_model,
        "audio_format": "pcm_s16le",
        "sample_rate": sample_rate,
        "num_channels": channels,
        "enable_endpoint_detection": true,
        "language_hints": [],
    })
    .to_string()
}

/// Old `optional_number` with the time checks of old `AsrEvent::validate`: absent is 0, else finite and not negative.
fn time_ms(token: &Value, key: &str) -> WireResult<u64> {
    match token.get(key) {
        None | Some(Value::Null) => Ok(0),
        Some(value) => match value.as_f64() {
            Some(ms) if ms.is_finite() && ms >= 0.0 => Ok(ms as u64),
            _ => Err(invalid("soniox token time")),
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
    /// is the stream's failure (a code of [`RETRIABLE_ERROR_CODES`] hands on).
    pub fn receive(&mut self, frame: &Value) -> WireResult<Vec<SonioxUpdate>> {
        if frame.get("error_code").is_some() || frame.get("error_message").is_some() {
            return Err(retriable_error(frame).unwrap_or_else(|| match frame.get("error_code").and_then(Value::as_u64) {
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
                let (start_ms, end_ms) = (time_ms(token, "start_ms")?, time_ms(token, "end_ms")?);
                if token.get("start_ms").is_some_and(|v| !v.is_null()) && token.get("end_ms").is_some_and(|v| !v.is_null()) && end_ms < start_ms {
                    return Err(invalid("soniox token end precedes its start"));
                }
                if let Some(confidence) = token.get("confidence").filter(|v| !v.is_null())
                    && !confidence.as_f64().is_some_and(|c| c.is_finite() && (0.0..=1.0).contains(&c))
                {
                    return Err(invalid("soniox token confidence"));
                }
                let normalized = Token { text: text.into(), start_ms, end_ms, is_final };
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
        let config: Value = serde_json::from_str(&config_frame("stt-rt", 16_000, 1)).unwrap();
        assert_eq!((config["sample_rate"].as_u64(), config["enable_endpoint_detection"].as_bool()), (Some(16_000), Some(true)));
    }
}
