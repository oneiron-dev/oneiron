//! Soniox's classes and frame codecs. COPY of `crates/oneiron-speech/src/asr/soniox.rs` (222) without its
//! transport, and the pure frames of `crates/oneiron-server/src/models/soniox.rs` (669: `config`, the keep-alive,
//! `carry`, `asr_event`). The live socket is a session of the broker (need G25): only these frames are built now.
#![allow(unused_variables, dead_code)] // The bodies are `todo!()` until the codec builder fills them; this line goes then.

use crate::forms::{Failure, WireResult};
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

/// What one frame of Soniox's tells (old `SonioxUpdate`).
#[derive(Clone, Debug, PartialEq)]
pub enum SonioxUpdate {
    Tokens(Vec<Token>),
    Finished,
}

/// Old `retriable_error`: a frame that names a code of [`RETRIABLE_ERROR_CODES`] is a failure that hands on.
pub fn retriable_error(frame: &Value) -> Option<Failure> {
    todo!("from crates/oneiron-speech/src/asr/soniox.rs")
}

/// Old server `config`: the first frame of a stream.
pub fn config_frame(api_model: &str, sample_rate: u32, channels: u16) -> String {
    todo!("from crates/oneiron-server/src/models/soniox.rs")
}

/// The reading of one stream's frames (old `SonioxAsrClient` without its transport): a fresh one for each segment.
#[derive(Debug, Default)]
pub struct SonioxFrames {
    finalizing: bool,
    final_tokens: Vec<Token>,
    dropped: usize,
}

impl SonioxFrames {
    pub fn new() -> SonioxFrames {
        SonioxFrames::default()
    }
    /// Old `finalize`: the frame to send, once.
    pub fn finalize(&mut self) -> Option<&'static str> {
        todo!("from crates/oneiron-speech/src/asr/soniox.rs")
    }
    /// Old `finalizing`.
    pub fn finalizing(&self) -> bool {
        todo!("from crates/oneiron-speech/src/asr/soniox.rs")
    }
    /// Old `dropped`.
    pub fn dropped(&mut self) -> (Vec<Token>, usize) {
        todo!("from crates/oneiron-speech/src/asr/soniox.rs")
    }
    /// Old `receive`.
    pub fn receive(&mut self, frame: &Value) -> WireResult<Vec<SonioxUpdate>> {
        todo!("from crates/oneiron-speech/src/asr/soniox.rs")
    }
}
