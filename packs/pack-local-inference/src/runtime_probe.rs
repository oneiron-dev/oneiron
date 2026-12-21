// PORTED FROM crates/oneiron-server/src/models/worker_host/probe.rs (lines 1-32 the rules, 61-87 the two
// qualification inputs, 521-638 the judgement of the pins) and media_worker.rs (lines 13-21, 48-67, 318-325,
// 343-361 the render's check, 425-442 the tone) @ fc850abbb26
//! THE PROBE. A runtime is ready only after one actual answer, one token long, whose identity is judged against the
//! pins (INFERENCE R2 of the old code). A pinned value the answer contradicts is `Failed` (model or tokenizer:
//! `ModelMismatch`; runtime: `BuildMismatch`; template: `TemplateMismatch`; a draft that another draft answers:
//! `ModelMismatch`, FIX 14976); with no contradiction, `Ready` needs every required field pinned AND observed (the
//! tokenizer too when it is pinned, the draft when one is pinned), an epoch, and artifacts that were verified;
//! anything less is `Unverified`. A chat runtime requires model, runtime and template; a reranker (L9-15) needs no
//! chat template unless one is pinned, and a pinned one still binds it.
//! A speech runtime (a render or a transcription) is qualified by one actual inference over a synthetic TONE, never
//! a person's voice and never silence (FIX 11374: a silent clip cannot tell a rendered answer from a dropped one),
//! and judged with model and runtime required, no template; a render must be mono PCM16, not empty.
//! Not kept: the HTTP and socket exchanges, the manifest fetched from the runtime's origin and its hash (the organ
//! host's channel and the core's fingerprint), the WAV wrapping of the tone (the old `pcm16_wav`, the organ's), the
//! media worker's activity read.
//! Digests and epochs are plain text here: the spine checks their form where it reads them.

use crate::exl3_frame::{self, CHAT_JSON, IncomingFrame, OutgoingFrame, SCHEMA_VERSION, TEXT_JSON};
use crate::launch_identity::neon;
use serde_json::{Value as JsonValue, json};

/// The fixed prompt of the qualification.
pub const QUALIFICATION_PROMPT: &str = "Reply with one word.";

/// The one qualification input of a chat runtime: a one-token answer to a fixed prompt, with thinking off.
pub fn qualification_request(wire_model: &str) -> JsonValue {
    json!({
        "model": wire_model,
        "messages": [{"role": "user", "content": QUALIFICATION_PROMPT}],
        "max_tokens": 1,
        "temperature": 0,
        "stream": false,
        "chat_template_kwargs": {"enable_thinking": false},
    })
}

/// Select by encoding, not by worker kind. A required launch encoding cannot fall back to another.
pub fn qualification_frame<'a>(
    hello: &'a JsonValue,
    required_encoding: Option<&str>,
    request_id: u64,
    buffer_id: u64,
) -> Option<(OutgoingFrame<'a>, Vec<u8>)> {
    let epoch = hello["epoch"].as_str()?;
    let model = hello["model"].as_str()?;
    let capabilities = &hello["capabilities"];
    let encodings = capabilities["input_encodings"].as_array()?;
    if hello["v"] != SCHEMA_VERSION || epoch.is_empty() || !encodings.iter().all(JsonValue::is_string) {
        return None;
    }
    let (region, body) = if neon::text_only(capabilities) && matches!(required_encoding, None | Some(TEXT_JSON)) {
        let probe = br#"{"text":"","temperature":0,"max_tokens":1}"#;
        exl3_frame::text_generate(probe, model, buffer_id, None)?
    } else if encodings.iter().any(|value| value == CHAT_JSON) && matches!(required_encoding, None | Some(CHAT_JSON)) {
        let (conversation, params) = exl3_frame::split_chat_request(&qualification_request(model));
        let region = serde_json::to_vec(&conversation).ok()?;
        let body = exl3_frame::generate_body(buffer_id, region.len() as u64, params, false, None);
        (region, body)
    } else {
        return None;
    };
    let frame = OutgoingFrame { v: SCHEMA_VERSION, op: "generate", request_id, epoch: Some(epoch), body };
    Some((frame, region))
}

/// The reranker's qualification input: one query over one document, naming no model, so the reply names the
/// launch's own alias.
pub fn rerank_qualification_request() -> JsonValue {
    json!({
        "query": QUALIFICATION_PROMPT,
        "documents": ["one word"],
        "top_n": 1,
        "return_documents": false,
    })
}

/// The text a speech runtime's qualification renders, and what its reference clip is said to hold.
pub const MEDIA_PROBE_TEXT: &str = "Ready.";
/// The qualification clip's length, in milliseconds of synthetic tone. CHOICE[recipe-constants].
pub const MEDIA_PROBE_WAV_MS: u32 = 1_000;
/// The tone's pitch: a plain sine, no person's voice.
pub const MEDIA_PROBE_TONE_HZ: f64 = 440.0;
/// The tone's peak, below full scale so no sample clips.
pub const MEDIA_PROBE_TONE_PEAK: f64 = 0.5;
/// The clip's rate: Whisper's own, and one the speech runtime takes.
pub const MEDIA_PROBE_SAMPLE_RATE: u32 = 16_000;
/// The synthetic identity a qualification render names: no banked voice's.
pub const PROBE_VOICE: &str = "oneiron-qualification";

/// The qualification clip's samples: mono PCM16, little-endian, of the synthetic tone.
pub fn qualification_tone_pcm16() -> Vec<u8> {
    let rate = f64::from(MEDIA_PROBE_SAMPLE_RATE);
    let samples = u64::from(MEDIA_PROBE_SAMPLE_RATE) * u64::from(MEDIA_PROBE_WAV_MS) / 1_000;
    (0..samples)
        .flat_map(|index| {
            let wave = (2.0 * std::f64::consts::PI * MEDIA_PROBE_TONE_HZ * index as f64 / rate).sin() * MEDIA_PROBE_TONE_PEAK;
            ((wave.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()
        })
        .collect()
}

/// Whether a qualification render is mono PCM16 audio at all: not empty, a whole number of samples.
pub fn render_is_pcm16(pcm: &[u8]) -> bool {
    !pcm.is_empty() && pcm.len().is_multiple_of(2)
}

/// A runtime's identity, as pinned or as an answer names it (old `CacheIdentity`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RuntimeIdentity {
    pub model: Option<String>,
    pub tokenizer: Option<String>,
    pub runtime: Option<String>,
    pub template: Option<String>,
    pub draft_weights_digest: Option<String>,
    pub backend_epoch: Option<String>,
}

/// One pinned field of an identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdentityField {
    Model,
    Tokenizer,
    Runtime,
    Template,
}

impl IdentityField {
    fn of(self, identity: &RuntimeIdentity) -> &Option<String> {
        match self {
            IdentityField::Model => &identity.model,
            IdentityField::Tokenizer => &identity.tokenizer,
            IdentityField::Runtime => &identity.runtime,
            IdentityField::Template => &identity.template,
        }
    }
}

/// What an answer showed: its identity and whether its build's artifacts were verified.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observed {
    pub identity: RuntimeIdentity,
    pub artifacts_verified: bool,
}

/// Why a probe failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbeFailure {
    ModelMismatch,
    BuildMismatch,
    TemplateMismatch,
}

/// The judgement of a probe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Readiness {
    Ready,
    Unverified,
    Failed(ProbeFailure),
}

/// A chat runtime's judgement: model, runtime and template required.
pub fn judge_chat(observed: &Observed, config: &RuntimeIdentity, launch: Option<&RuntimeIdentity>) -> Readiness {
    judge_pins(observed, config, launch, &[IdentityField::Model, IdentityField::Runtime, IdentityField::Template])
}

/// EOS has no displayed content. Its receipt, like any other, must account for one output token.
fn text_worker(body: &JsonValue) -> Option<&JsonValue> {
    let [call] = body["usage"]["inference_calls"].as_array()?.as_slice() else { return None };
    let success = body["error"].is_null()
        && body["message"]["role"] == "assistant"
        && body["message"]["content"].is_string()
        && matches!(body["finish_reason"].as_str(), Some("stop" | "length"))
        && call["end_reason"] == body["finish_reason"]
        && call["prompt_tokens"].is_u64()
        && call["output_tokens"] == 1;
    success.then_some(&call["worker"])
}

fn text_identity(identity: &JsonValue) -> RuntimeIdentity {
    let field = |key: &str| identity[key].as_str().map(str::to_owned);
    RuntimeIdentity {
        model: field("model"),
        tokenizer: field("tokenizer"),
        runtime: field("runtime"),
        template: field("template"),
        backend_epoch: field("backend_epoch"),
        ..Default::default()
    }
}

/// Judge the common pins, then bind the full release identity and process to this one answer.
pub fn judge_text(
    hello: &JsonValue,
    pins: &JsonValue,
    artifacts_verified: bool,
    request_id: u64,
    reply: &IncomingFrame,
) -> Readiness {
    let Some(epoch) = reply.epoch.as_deref() else { return Readiness::Unverified };
    if reply.v != SCHEMA_VERSION || reply.op != "final" || reply.request_id != request_id {
        return Readiness::Unverified;
    }
    let Some(worker) = text_worker(&reply.body) else { return Readiness::Unverified };
    let observed = Observed { identity: text_identity(&worker["identity"]), artifacts_verified };
    let required = [IdentityField::Model, IdentityField::Tokenizer, IdentityField::Runtime, IdentityField::Template];
    let readiness = judge_pins(&observed, &text_identity(pins), None, &required);
    if readiness != Readiness::Ready {
        return readiness;
    }
    if worker != &hello["worker"] || !neon::hello_agrees(hello, Some(epoch), pins, artifacts_verified) {
        return Readiness::Unverified;
    }
    Readiness::Ready
}

/// A speech runtime's judgement: model and runtime required, no template.
pub fn judge_media(observed: &Observed, config: &RuntimeIdentity, launch: Option<&RuntimeIdentity>) -> Readiness {
    judge_pins(observed, config, launch, &[IdentityField::Model, IdentityField::Runtime])
}

/// A reranker's judgement: model and runtime required, the template only where the config or the launch pins one.
pub fn judge_reranker(observed: &Observed, config: &RuntimeIdentity, launch: Option<&RuntimeIdentity>) -> Readiness {
    if config.template.is_some() || launch.is_some_and(|launch| launch.template.is_some()) {
        return judge_chat(observed, config, launch);
    }
    judge_pins(observed, config, launch, &[IdentityField::Model, IdentityField::Runtime])
}

/// Whether `observed` serves as pinned by the config and this launch's pins (old `judge_pins`, in its order).
pub fn judge_pins(observed: &Observed, config: &RuntimeIdentity, launch: Option<&RuntimeIdentity>, required: &[IdentityField]) -> Readiness {
    let pins: Vec<&RuntimeIdentity> = std::iter::once(config).chain(launch).collect();
    let seen = &observed.identity;
    let checks = [
        (IdentityField::Model, ProbeFailure::ModelMismatch),
        (IdentityField::Tokenizer, ProbeFailure::ModelMismatch),
        (IdentityField::Runtime, ProbeFailure::BuildMismatch),
        (IdentityField::Template, ProbeFailure::TemplateMismatch),
    ];
    for (field, failure) in checks {
        let contradicted = pins.iter().filter_map(|pin| field.of(pin).as_ref()).any(|want| field.of(seen).as_ref().is_some_and(|got| got != want));
        if contradicted {
            return Readiness::Failed(failure);
        }
    }
    let draft_pins: Vec<&String> = pins.iter().filter_map(|pin| pin.draft_weights_digest.as_ref()).collect();
    if draft_pins.iter().any(|want| seen.draft_weights_digest.as_ref().is_some_and(|got| got != *want)) {
        return Readiness::Failed(ProbeFailure::ModelMismatch);
    }
    let pinned = |field: IdentityField| pins.iter().any(|pin| field.of(pin).is_some());
    let complete = required.iter().all(|&field| pinned(field) && field.of(seen).is_some())
        && (draft_pins.is_empty() || seen.draft_weights_digest.is_some())
        && (!pinned(IdentityField::Tokenizer) || seen.tokenizer.is_some())
        && seen.backend_epoch.is_some()
        && observed.artifacts_verified;
    if complete { Readiness::Ready } else { Readiness::Unverified }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn digest(nibble: char) -> Option<String> {
        Some(nibble.to_string().repeat(64))
    }

    /// An answer naming model `a`, runtime `b` and `template`, with an epoch and verified artifacts.
    fn answered(template: Option<String>) -> Observed {
        Observed { identity: RuntimeIdentity { model: digest('a'), runtime: digest('b'), template, backend_epoch: Some("e".repeat(32)), ..Default::default() }, artifacts_verified: true }
    }

    fn pinned(template: Option<String>) -> RuntimeIdentity {
        RuntimeIdentity { model: digest('a'), runtime: digest('b'), template, ..Default::default() }
    }

    #[test]
    fn the_qualification_asks_one_token_with_thinking_off() {
        let request = qualification_request("example-model");
        assert_eq!(request["max_tokens"], 1);
        assert_eq!(request["temperature"], 0);
        assert_eq!(request["chat_template_kwargs"]["enable_thinking"], false);
        assert_eq!(request["model"], "example-model");
        assert!(rerank_qualification_request().get("model").is_none(), "the reranker's input names no model");
    }

    #[test]
    fn a_socket_reranker_without_a_chat_template_qualifies_on_its_model_and_runtime() {
        assert_eq!(judge_reranker(&answered(None), &pinned(None), None), Readiness::Ready);
        assert_eq!(judge_chat(&answered(None), &pinned(None), None), Readiness::Unverified, "a chat runtime needs its template");
    }

    #[test]
    fn a_pinned_template_still_binds_a_socket_reranker() {
        assert_eq!(judge_reranker(&answered(digest('c')), &pinned(digest('c')), None), Readiness::Ready);
        assert_eq!(judge_reranker(&answered(digest('d')), &pinned(digest('c')), None), Readiness::Failed(ProbeFailure::TemplateMismatch));
        assert_eq!(judge_reranker(&answered(None), &pinned(None), Some(&pinned(digest('c')))), Readiness::Unverified);
    }

    #[test]
    fn a_socket_reranker_answering_another_model_fails() {
        let mut other = answered(None);
        other.identity.model = digest('f');
        assert_eq!(judge_reranker(&other, &pinned(None), None), Readiness::Failed(ProbeFailure::ModelMismatch));
    }

    #[test]
    fn a_launch_naming_its_draft_is_ready_only_when_the_answer_names_it() {
        let launch = RuntimeIdentity { draft_weights_digest: digest('9'), ..Default::default() };
        let mut answer = answered(digest('c'));
        assert_eq!(judge_chat(&answer, &pinned(digest('c')), Some(&launch)), Readiness::Unverified);
        answer.identity.draft_weights_digest = digest('8');
        assert_eq!(judge_chat(&answer, &pinned(digest('c')), Some(&launch)), Readiness::Failed(ProbeFailure::ModelMismatch));
        answer.identity.draft_weights_digest = digest('9');
        assert_eq!(judge_chat(&answer, &pinned(digest('c')), Some(&launch)), Readiness::Ready);
    }

    #[test]
    fn a_speech_runtime_is_probed_with_a_tone_and_judged_without_a_template() {
        let tone = qualification_tone_pcm16();
        assert_eq!(tone.len(), 32_000, "one second of mono PCM16 at 16 kHz");
        assert!(tone.chunks(2).any(|s| i16::from_le_bytes([s[0], s[1]]) != 0), "a tone, not silence (FIX 11374)");
        let peak = tone.chunks(2).map(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs()).max().unwrap();
        assert!(peak <= 16_384, "below full scale");
        assert!(render_is_pcm16(&[0, 1]) && !render_is_pcm16(&[]) && !render_is_pcm16(&[0, 1, 2]));
        assert_eq!(judge_media(&answered(None), &pinned(None), None), Readiness::Ready);
    }

    proptest! {
        /// A contradiction of any pinned field fails, whatever else holds; no epoch or unverified artifacts never
        /// read as ready.
        #[test]
        fn a_contradiction_fails_and_ready_needs_epoch_and_verified_artifacts(field in 0usize..4, epoch: bool, verified: bool) {
            let mut answer = answered(digest('c'));
            answer.identity.tokenizer = digest('t');
            let mut pins = pinned(digest('c'));
            pins.tokenizer = digest('t');
            let fields = [IdentityField::Model, IdentityField::Tokenizer, IdentityField::Runtime, IdentityField::Template];
            let mut contradicted = answer.clone();
            match fields[field] {
                IdentityField::Model => contradicted.identity.model = digest('0'),
                IdentityField::Tokenizer => contradicted.identity.tokenizer = digest('0'),
                IdentityField::Runtime => contradicted.identity.runtime = digest('0'),
                IdentityField::Template => contradicted.identity.template = digest('0'),
            }
            prop_assert!(matches!(judge_chat(&contradicted, &pins, None), Readiness::Failed(_)));
            if !epoch { answer.identity.backend_epoch = None; }
            answer.artifacts_verified = verified;
            prop_assert_eq!(judge_chat(&answer, &pins, None) == Readiness::Ready, epoch && verified);
        }
    }
}
