//! The two entries that fill the hub's `model.slot`, and the one call of the runtime they share.

use super::{AsrBody, adapters_of, hotword_score, hotwords, in_force, person};
use crate::forms::{DecodeAsked, Decoded, RuntimeDescribed};
use crate::slot_forms::{CallKind, Failure, FailureClass, Finish, ModelHere, Part, SlotAnswer, SlotDescribed, SlotRequest, Terminal};
use crate::{keys, ports, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CoreCalls, HeldAct, PortAnswer, PortCall};

/// What a call of the runtime came to.
pub(crate) enum Runtime<T> {
    Answered(T),
    Held(HeldAct),
    /// The runtime did not answer: the word, for the caller's `Failure.detail` or a job's list.
    Not(String),
}

impl AsrBody {
    /// The pack named in `asr.runtime.filled_by`, or none.
    fn runtime(&self, cx: &ActContext) -> Option<Name> {
        Name::parse(&self.text(cx, &keys::RUNTIME_FILLED_BY)).ok()
    }

    /// One call of an operation of `asr.runtime` at its filler.
    pub(crate) fn call_runtime<T: serde::de::DeserializeOwned>(&self, cx: &ActContext, core: &dyn CoreCalls, operation: Name, request: &[u8]) -> Runtime<T> {
        let Some(filler) = self.runtime(cx) else { return Runtime::Not(words::NO_RUNTIME.as_str().to_string()) };
        match core.call_port(&PortCall::new(ports::RUNTIME, operation).filled_by(filler), request, None) {
            PortAnswer::Answered(bytes) => postcard::from_bytes(&bytes).map_or_else(|_| Runtime::Not(words::INPUT_UNREADABLE.as_str().to_string()), Runtime::Answered),
            PortAnswer::Held(held) => Runtime::Held(held),
            PortAnswer::Refused(refusal) => Runtime::Not(refusal.word.as_str().to_string()),
            _ => Runtime::Not(words::NO_RUNTIME.as_str().to_string()),
        }
    }

    /// `model.slot.serve` for `Transcribe`: the person's adapter in force decodes each audio part. With no adapter in
    /// force, no runtime, or another base asked, the answer is ONE `Failed` that hands the call on to the hub's
    /// other offers; nothing of the audio was decoded.
    pub(super) fn slot_serve(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let request: SlotRequest = self.args(&verbs::SLOT_SERVE, cx, input)?;
        let failed = |class: FailureClass, detail: &str| {
            let failure = Failure {
                detail: detail.to_string(),
                ..Failure::of(class)
            };
            Ok(slot_answer(&SlotAnswer::Failed(failure)))
        };
        if request.kind != CallKind::Transcribe {
            return failed(FailureClass::Unsupported, words::NOT_TRANSCRIBE.as_str());
        }
        let audio: Vec<(String, String)> = request
            .messages
            .iter()
            .flat_map(|m| m.parts.iter())
            .filter_map(|p| match p {
                Part::Audio { media_type, data } => Some((media_type.clone(), data.clone())),
                _ => None,
            })
            .collect();
        if audio.is_empty() {
            return failed(FailureClass::InvalidRequest, words::NOT_TRANSCRIBE.as_str());
        }
        let Ok(person) = person(cx) else { return failed(FailureClass::NotSent, words::NOT_A_PERSON.as_str()) };
        let adapters = adapters_of(view, person, cx);
        let Some(adapter) = in_force(&adapters) else { return failed(FailureClass::NotSent, "asr.no_adapter_in_force") };
        if adapter.base != request.model {
            return failed(FailureClass::NotSent, words::NO_BASE.as_str());
        }
        let words_shown: Vec<String> = hotwords(view).into_iter().map(|(text, _)| text).collect();
        let score = hotword_score(&self.setting(cx, &keys::HOTWORDS_SCORE), true);
        let mut text = Vec::new();
        for (media_type, data) in audio {
            let asked = DecodeAsked { base: adapter.base.clone(), media_type, audio: data, adapter: Some(adapter.blob), hotwords: words_shown.clone(), hotword_score: score };
            match self.call_runtime::<Decoded>(cx, core, ports::RUNTIME_DECODE, &postcard::to_allocvec(&asked).expect("plain data")) {
                Runtime::Answered(decoded) => text.push(decoded.text),
                Runtime::Held(held) => return Ok(Answer::waiting_on(held)),
                Runtime::Not(word) => return failed(FailureClass::NotSent, &word),
            }
        }
        let terminal = Terminal { finish: Finish::Stop, usage: None, model_answered: Some(answered_by(&adapter.base, adapter.version)), partial: None };
        Ok(slot_answer(&SlotAnswer::Served { parts: vec![Part::Text { text: text.join(" "), signature: None }], terminal }))
    }

    /// `model.slot.describe`: the base of `asr.base`, ready only when this machine's runtime lists it.
    pub(super) fn slot_describe(&self, cx: &ActContext, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let () = self.args(&verbs::SLOT_DESCRIBE, cx, input)?;
        let base = self.text(cx, &keys::BASE);
        let mut models = Vec::new();
        if !base.is_empty() {
            let ready = match self.call_runtime::<RuntimeDescribed>(cx, core, ports::RUNTIME_DESCRIBE, &[]) {
                Runtime::Answered(described) => described.bases.contains(&base),
                Runtime::Held(_) | Runtime::Not(_) => false,
            };
            models.push(ModelHere { model: base, ready, kinds: vec![CallKind::Transcribe] });
        }
        let described = SlotDescribed { models, serve_keeps_no_answer: true };
        Ok(Answer { output: postcard::to_allocvec(&described).expect("plain data"), ..Answer::default() })
    }
}

/// The name an answer of this pack is served by: the base and the adapter's version.
pub fn answered_by(base: &str, version: u32) -> String {
    format!("{base}+asr.v{version}")
}

fn slot_answer(answer: &SlotAnswer) -> Answer {
    Answer { output: postcard::to_allocvec(answer).expect("plain data"), ..Answer::default() }
}
