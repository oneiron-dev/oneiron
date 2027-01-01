//! Request validation and output semantics are the same for a fixed model and
//! a device slot. The caller owns the model lease and any exact-memory round.
use super::{
    chat, flag, input,
    peer::{invalid_request, Call},
};
use crate::{
    backend::{complete_mixed, Budget, DecodeBackend, TokenMix},
    exact_memory_wire::{MemoryRound, BINDING},
    frame::{Frame, CHAT_JSON, TEXT_JSON},
    ids_sha256,
    index_wire::RoundCancel,
    prompt::Prompt,
    schedule::Work,
    session::Branch,
    Result,
};
use serde_json::{json, Value};
use std::{
    fs::File,
    sync::{Arc, Mutex},
    time::Instant,
};

pub(crate) struct ChatRequest {
    conversation: Value,
    params: Value,
    stream: bool,
    exact: bool,
    max: usize,
}

pub(crate) struct ChatModel<'a, B: DecodeBackend> {
    pub device: &'a B,
    pub prompt: &'a Prompt,
    pub budget: &'a Arc<Budget>,
    pub prefill: &'a Mutex<()>,
    pub worker: &'a Value,
    pub name: &'a str,
}

impl ChatRequest {
    pub(crate) fn read(f: &Frame, fd: Option<File>, limit: usize, names: &[&str]) -> Result<(Self, Work)> {
        if f.body["input"]["encoding"] == TEXT_JSON {
            return Err("unsupported_encoding".into());
        }
        let params = f.body.get("params").cloned().unwrap_or_else(|| json!({}));
        let reserved = ["messages", "tools", "work_class", "priority", "deadline", "admission"];
        if !params.is_object()
            || reserved.iter().any(|k| params.get(*k).is_some())
            || (!params["temperature"].is_null() && params["temperature"].as_f64() != Some(0.))
            || (!params["model"].is_null() && !names.iter().any(|name| params["model"] == *name))
        {
            return Err("invalid_request".into());
        }
        let max = match params.get("max_tokens") {
            None => 1,
            Some(n) => n
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .filter(|n| *n > 0)
                .ok_or("invalid_request")?,
        };
        let stream = flag(f.body.get("stream"))?;
        let exact = flag(params.get("return_token_ids"))?;
        let work = Work::read(&f.body)?;
        let conversation = chat(&input(&f.body, fd, CHAT_JSON, limit)?)?;
        Ok((Self { conversation, params, stream, exact, max }, work))
    }

    pub(crate) fn run<B: DecodeBackend>(
        self,
        call: &mut Call,
        model: ChatModel<'_, B>,
        branch: Option<&Branch<B::Cache>>,
        memory: Option<&mut MemoryRound>,
        unloading: impl Fn() -> bool,
        stats: impl FnOnce() -> Value,
    ) -> Result<Value> {
        let ChatModel { device, prompt, budget, prefill, worker, name } = model;
        let admission = call.admit(Instant::now());
        let cancelled = || call.cancelled() || unloading() || branch.is_some_and(Branch::cancelled);
        if cancelled() {
            return Err("cancelled".into());
        }
        let (_, prompt_ids) = prompt.prepare(&self.conversation, &self.params, true)?;
        if prompt_ids.is_empty() {
            return Err("empty prompt".into());
        }
        let _pages = budget
            .reserve(prompt_ids.len().checked_add(self.max).ok_or("context overflow")?)
            .map_err(|_| "cache page budget exceeded")?;
        let (mut cache, prefix) = match branch {
            Some(b) => b.attach(&prompt_ids),
            None => (B::Cache::default(), 0),
        };
        call.admitted(admission, stats())?;
        let enqueued = Instant::now();
        let prefill = prefill.lock().unwrap();
        let engine_wait = enqueued.elapsed();
        device.ingest(&mut cache, &prompt_ids[prefix..])?;
        drop(prefill);

        // Every round sees the whole prompt, including a reused cache prefix.
        let round_cancel = memory.as_deref().map(MemoryRound::cancel_signal);
        let mut mixer = memory.map(|round| round.mixer(prompt));
        if let Some(mix) = &mut mixer {
            prompt_ids.iter().try_for_each(|&id| mix.commit(id))?;
        }
        let mix = mixer.as_mut().map(|m| m as &mut dyn TokenMix);

        // The reference fixture's IDs are alphabet indexes; loaded models
        // must always render with their tokenizer.
        let mut decoder = (!prompt.fixture_bytes()).then(|| prompt.stream_decoder(true));
        let mut content = String::new();
        let mut reasoning = String::new();
        let mut first = None;
        let run = complete_mixed(device, cache, self.max, mix, |token| {
            if cancelled() || round_cancel.as_ref().is_some_and(RoundCancel::is_set) {
                return Err("cancelled".into());
            }
            let (phase, text) = match &mut decoder {
                Some(d) => ("content", d.push(token)?),
                None => {
                    let (phase, text) = device.piece(token);
                    if phase == "reasoning" {
                        reasoning.push_str(&text);
                    } else {
                        content.push_str(&text);
                    }
                    (phase, text)
                }
            };
            // TTFT names the first sampled ID, even if no text is ready.
            if first.is_none() {
                let us = call.started.elapsed().as_micros();
                first = Some(us);
                call.event("first_token", json!({"phase":phase,"ttft_us":us}))?;
            }
            if self.stream {
                call.token(phase, &text)?;
            }
            Ok(())
        })?;
        let ids = if decoder.is_some() || self.exact { run.ids() } else { Vec::new() };
        if let Some(mut decoder) = decoder {
            let tail = decoder.finish()?;
            if self.stream {
                call.token("content", &tail)?;
            }
            content = prompt.decode(&ids, true)?;
        }
        let n = run.trace.picks.len();
        let p = prompt_ids.len();
        let mut timings = json!({
            "prompt_n":p, "predicted_n":n,
            "admission_wait_ms":admission.as_secs_f64()*1000.0,
            "enqueue_wait_ms":engine_wait.as_secs_f64()*1000.0,
        });
        let stopped = run.trace.picks.last().is_some_and(|pick| device.is_stop(pick.id));
        let reason = if stopped { "stop" } else { "length" };
        let mut receipt = json!({"worker":worker,"output_tokens":n,"end_reason":reason});
        if let Some(us) = first.filter(|us| *us > 0) {
            receipt["ttft_us"] = json!(us);
        }
        if run.proposed > 0 {
            timings["draft_n"] = json!(run.proposed);
            receipt["drafts_proposed"] = json!(run.proposed);
        }
        if run.accepted > 0 {
            timings["draft_n_accepted"] = json!(run.accepted);
            receipt["drafts_accepted"] = json!(run.accepted);
        }
        let mut body = json!({
            "outcome":"done", "model":name,
            "message":{"role":"assistant","content":content},
            "finish_reason":reason,
            "usage":{"prompt_tokens":p,"completion_tokens":n,"total_tokens":p+n,"inference_calls":[receipt]},
            "timings":timings,
        });
        if !reasoning.is_empty() {
            body["message"]["reasoning_content"] = json!(reasoning);
        }
        if self.exact {
            body["token_ids"] = json!(ids);
            #[cfg(feature = "qwen35")]
            if device.library_version() == crate::identity::QWEN35_VERSION {
                body["top_two_gaps"] = json!(run.trace.picks.iter().map(|p| p.margin).collect::<Vec<_>>());
            }
            body["prompt_ids_sha256"] = json!(ids_sha256(&prompt_ids));
        }
        Ok(body)
    }
}

impl Call {
    fn token(&self, phase: &str, text: &str) -> Result<()> {
        if !text.is_empty() {
            self.event("token", json!({"phase":phase,"text":text}))?;
        }
        Ok(())
    }

    pub(crate) fn finish_chat(
        self,
        result: Result<Value>,
        memory: Option<&MemoryRound>,
        release: impl FnOnce(&Self) -> Value,
    ) {
        let mut body = match result {
            Ok(mut body) => {
                if let Some(round) = memory {
                    body[BINDING] = round.turn_record();
                }
                body
            }
            Err(e) => memory
                .and_then(|round| round.stopped().map(|r| round.failed_body(&r)))
                .unwrap_or_else(|| invalid_request(e)),
        };
        self.receipt(&mut body, release(&self));
        self.finish(body);
    }
}

#[cfg(feature = "keepsake")]
mod text {
    use super::*;
    use crate::{
        device::Refusal,
        keepsake::{Completion, Keepsake, Request},
    };
    use std::time::Duration;

    pub(crate) struct TextRequest {
        request: Request,
        stream: bool,
    }

    pub(crate) struct TextOutput {
        result: Result<Completion>,
        wait: Duration,
        stream: bool,
    }

    impl TextRequest {
        pub(crate) fn read(
            f: &Frame,
            fd: Option<File>,
            model: &Keepsake,
            budget: &Arc<Budget>,
            limit: usize,
            handle: Option<&str>,
        ) -> Result<(Self, Work)> {
            let bytes = input(&f.body, fd, TEXT_JSON, limit)?;
            let stream = flag(f.body.get("stream"))?;
            if f.body.get("n").is_some() {
                return Err("invalid_request".into());
            }
            let work = Work::read(&f.body)?;
            let request = model.prepare_for(&bytes, f.body.get("params"), budget, handle)?;
            Ok((Self { request, stream }, work))
        }

        pub(crate) fn run(
            self,
            call: &mut Call,
            start: Instant,
            model: &Keepsake,
            memory: Option<&mut MemoryRound>,
            unloading: impl Fn() -> bool,
        ) -> TextOutput {
            let wait = call.admit(start);
            let round_cancel = memory.as_deref().map(MemoryRound::cancel_signal);
            let cancelled =
                || call.cancelled() || unloading() || round_cancel.as_ref().is_some_and(RoundCancel::is_set);
            let mut mixer = memory.map(|round| round.mixer(model.text_encoder()));
            let mix = mixer.as_mut().map(|m| m as &mut dyn TokenMix);
            let result = model.complete_with(self.request, start, cancelled, mix);
            TextOutput { result, wait, stream: self.stream }
        }
    }

    impl TextOutput {
        // Invalid or incomplete output bytes must be refused before accepted.
        pub(crate) fn publish(
            self,
            call: Call,
            worker: &Value,
            model: &Value,
            memory: Option<&MemoryRound>,
            stats: impl Fn() -> Value,
        ) {
            let Ok(run) = self.result else {
                let refusal =
                    memory.and_then(MemoryRound::stopped).unwrap_or_else(|| Refusal::code("invalid_input"));
                return call.terminal(Err(refusal), None);
            };
            let events = || -> Result<()> {
                call.accepted()?;
                call.admitted(self.wait, stats())?;
                call.event("first_token", json!({"phase":"content","ttft_us":run.first_us}))?;
                if self.stream {
                    for piece in &run.pieces {
                        call.token("content", piece)?;
                    }
                }
                Ok(())
            };
            if events().is_err() {
                return call.finish(Value::Null);
            }
            let n = run.ids.len();
            let p = run.prompt.len();
            let mut body = json!({
                "outcome":"done","model":model,
                "message":{"role":"assistant","content":run.pieces.concat()},"finish_reason":run.end,
                "usage":{"prompt_tokens":p,"completion_tokens":n,"total_tokens":p+n,
                    "inference_calls":[{"worker":worker,"output_tokens":n,"end_reason":run.end,
                                        "ttft_us":run.first_us}]},
                "timings":{"prompt_n":p,"predicted_n":n,"admission_wait_ms":self.wait.as_micros() as f64/1000.},
            });
            call.receipt(&mut body, stats());
            if run.exact {
                body["token_ids"] = json!(run.ids);
                body["prompt_ids_sha256"] = json!(ids_sha256(&run.prompt));
            }
            if let Some(round) = memory {
                body[BINDING] = round.turn_record();
            }
            call.finish(body);
        }
    }
}

#[cfg(feature = "keepsake")]
pub(crate) use text::TextRequest;
