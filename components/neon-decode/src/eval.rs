// SPDX-License-Identifier: Apache-2.0
//! Deterministic `eval.run` execution engine (Answer 10, locked in shape).
//!
//! Identical across all three model roles (reference, training export, seat
//! incumbent): the worker never inspects or branches on role. Each probe and
//! task runs from a clean fresh state in array order, returning exact
//! pre-sampling `f32` logits in either:
//! - `"top_k"` (default): arbitrary caller `k` up to `vocab_size` (no fixed
//!   upper cap), descending with lowest-ID tie-break (including `+0.0 == -0.0`),
//!   plus exact `score_ids` logits and `f64` `lse` (`logsumexp`);
//! - `"full"`: exact `[total_positions, vocab_size]` little-endian `f32`
//!   returned via one `SCM_RIGHTS` binary FD with `{offset_rows, rows,
//!   vocab_size, sha256}` per probe in the JSON reply.
//!
//! `teacher_force_ids` is supported in v1 for paired KL/CE over a fixed
//! continuation, and `prompt_ids_sha256` is returned for every probe and task.

use crate::{
    backend::{self, Budget, DecodeBackend},
    frame, ids_sha256,
    prompt::Prompt,
    sha256, Result,
};
use serde_json::{json, Map, Value};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogitsMode {
    TopK(usize),
    Full,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogitsSpec {
    pub mode: LogitsMode,
    pub score_ids: Vec<u32>,
}

impl Default for LogitsSpec {
    fn default() -> Self {
        Self {
            mode: LogitsMode::TopK(32),
            score_ids: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SamplerParams {
    pub temperature: f64,
    pub top_k: u64,
    pub top_p: f64,
    pub seed: u64,
}

impl Default for SamplerParams {
    fn default() -> Self {
        Self {
            temperature: 0.0,
            top_k: 0,
            top_p: 1.0,
            seed: 0,
        }
    }
}

impl SamplerParams {
    fn parse(obj: &Map<String, Value>) -> Result<Self> {
        let temperature = match obj.get("temperature") {
            None | Some(Value::Null) => 0.0,
            Some(v) => v.as_f64().ok_or("invalid_request")?,
        };
        let top_k = match obj.get("top_k") {
            None | Some(Value::Null) => 0,
            Some(v) => v.as_u64().ok_or("invalid_request")?,
        };
        let top_p = match obj.get("top_p") {
            None | Some(Value::Null) => 1.0,
            Some(v) => v.as_f64().ok_or("invalid_request")?,
        };
        let seed = match obj.get("seed") {
            None | Some(Value::Null) => 0,
            Some(v) => v.as_u64().ok_or("invalid_request")?,
        };
        if !temperature.is_finite()
            || temperature < 0.0
            || !top_p.is_finite()
            || !(top_p > 0.0 && top_p <= 1.0)
        {
            return Err("invalid_request".into());
        }
        Ok(Self {
            temperature,
            top_k,
            top_p,
            seed,
        })
    }

    pub fn pick(&self, logits: &[f32], rng: &mut Mt) -> Result<u32> {
        let best = backend::greedy(logits)?;
        if self.temperature == 0.0 {
            return Ok(best.id);
        }
        let mut ids: Vec<usize> = (0..logits.len()).collect();
        // greedy already checked for NaN and +inf. partial_cmp treats +0.0 == -0.0.
        ids.sort_unstable_by(|&a, &b| {
            logits[b]
                .partial_cmp(&logits[a])
                .unwrap()
                .then_with(|| a.cmp(&b))
        });
        if self.top_k != 0 {
            let k = usize::try_from(self.top_k).unwrap_or(usize::MAX);
            ids.truncate(k);
        }
        let max = f64::from(logits[ids[0]]);
        let weight = |i: usize, t: f64| ((f64::from(logits[i]) - max) / t).exp();
        if self.top_p < 1.0 {
            let threshold = self.top_p * ids.iter().map(|&i| weight(i, 1.0)).sum::<f64>();
            let mut cumulative = 0.0;
            if let Some(end) = ids.iter().position(|&i| {
                cumulative += weight(i, 1.0);
                cumulative >= threshold
            }) {
                ids.truncate(end + 1);
            }
        }
        let total = ids.iter().map(|&i| weight(i, self.temperature)).sum::<f64>();
        let mut draw = rng.unit() * total;
        for &i in &ids {
            draw -= weight(i, self.temperature);
            if draw < 0.0 {
                return Ok(i as u32);
            }
        }
        Ok(*ids.last().unwrap() as u32)
    }
}

/// Deterministic MT19937 matching `keepsake::sample::Mt` and libstdc++
/// `generate_canonical<double, 53>`. No process-global state.
pub struct Mt {
    words: [u32; 624],
    index: usize,
}

impl Mt {
    pub fn new(seed: u64) -> Self {
        let mut words = [0u32; 624];
        words[0] = seed as u32;
        for i in 1..624 {
            let x = words[i - 1];
            words[i] = 1812433253u32
                .wrapping_mul(x ^ (x >> 30))
                .wrapping_add(i as u32);
        }
        Self { words, index: 624 }
    }

    fn word(&mut self) -> u32 {
        if self.index == 624 {
            for i in 0..624 {
                let x = (self.words[i] & 0x8000_0000) | (self.words[(i + 1) % 624] & 0x7fff_ffff);
                self.words[i] = self.words[(i + 397) % 624]
                    ^ (x >> 1)
                    ^ if x & 1 == 1 { 0x9908_b0df } else { 0 };
            }
            self.index = 0;
        }
        let mut x = self.words[self.index];
        self.index += 1;
        x ^= x >> 11;
        x ^= (x << 7) & 0x9d2c_5680;
        x ^= (x << 15) & 0xefc6_0000;
        x ^ (x >> 18)
    }

    fn unit(&mut self) -> f64 {
        let low = u64::from(self.word());
        let bits = low | (u64::from(self.word()) << 32);
        (bits as f64 / 18446744073709551616.0).min(1.0 - f64::EPSILON / 2.0)
    }
}

pub enum StepMode<'a> {
    TeacherForce(&'a [u32]),
    Generate {
        max_tokens: usize,
        sampler: SamplerParams,
        stop_ids: &'a [u32],
        capture_logits: bool,
    },
}

pub struct SeqOut {
    pub token_ids: Vec<u32>,
    pub finish_reason: &'static str,
    pub logits_rows: Vec<Vec<f32>>,
}

pub trait EvalModel {
    fn vocab_size(&self) -> usize;
    fn max_prompt_id(&self) -> usize { self.vocab_size() }
    fn context_limit(&self) -> usize;
    fn is_stop(&self, token: u32) -> bool;
    fn encode_prompt(&self, encoding: &str, item: &Value) -> Result<Vec<u32>>;
    fn decode_tokens(&self, ids: &[u32]) -> Result<String>;
    fn eval_sequence(
        &self,
        prompt: &[u32],
        mode: StepMode<'_>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<SeqOut>;
}

fn parse_u32_array(val: &Value, err_code: &str) -> Result<Vec<u32>> {
    let arr = val.as_array().ok_or_else(|| err_code.to_string())?;
    let mut out = Vec::with_capacity(arr.len());
    for elem in arr {
        let n = elem
            .as_u64()
            .and_then(|x| u32::try_from(x).ok())
            .ok_or_else(|| err_code.to_string())?;
        out.push(n);
    }
    Ok(out)
}

fn parse_token_ids_item(item: &Value) -> Result<Vec<u32>> {
    let tokens = item.get("tokens").ok_or("invalid_input")?;
    let ids = parse_u32_array(tokens, "invalid_input")?;
    if ids.is_empty() {
        return Err("invalid_input".into());
    }
    Ok(ids)
}

fn parse_chat_item(item: &Value) -> Result<(Value, Value)> {
    let obj = item.as_object().ok_or("invalid_input")?;
    let messages = obj.get("messages").filter(|v| v.is_array()).ok_or("invalid_input")?;
    let mut chat = Map::new();
    chat.insert("messages".into(), messages.clone());
    if let Some(tools) = obj.get("tools") {
        if !tools.is_null() && !tools.is_array() {
            return Err("invalid_input".into());
        }
        chat.insert("tools".into(), tools.clone());
    }
    let mut params = Map::new();
    if let Some(kwargs) = obj.get("chat_template_kwargs") {
        if !kwargs.is_null() && !kwargs.is_object() {
            return Err("invalid_input".into());
        }
        params.insert("chat_template_kwargs".into(), kwargs.clone());
    }
    Ok((Value::Object(chat), Value::Object(params)))
}

impl<B: DecodeBackend> EvalModel for (&B, &Prompt) {
    fn vocab_size(&self) -> usize {
        self.0.vocab_size()
    }

    fn max_prompt_id(&self) -> usize {
        self.0.max_prompt_id()
    }

    fn context_limit(&self) -> usize {
        self.0.context_limit()
    }

    fn is_stop(&self, token: u32) -> bool {
        self.0.is_stop(token)
    }

    fn encode_prompt(&self, encoding: &str, item: &Value) -> Result<Vec<u32>> {
        match encoding {
            "token_ids" => parse_token_ids_item(item),
            "text_json" => {
                let text = item["text"].as_str().ok_or("invalid_input")?;
                let ids = self.1.encode_text(text).map_err(|_| "invalid_input")?;
                if ids.is_empty() {
                    return Err("invalid_input".into());
                }
                Ok(ids)
            }
            "chat_json" => {
                let (chat, params) = parse_chat_item(item)?;
                let (_, ids) = self.1.prepare(&chat, &params, true).map_err(|_| "invalid_input")?;
                if ids.is_empty() {
                    return Err("invalid_input".into());
                }
                Ok(ids)
            }
            _ => Err("unsupported_encoding".into()),
        }
    }

    fn decode_tokens(&self, ids: &[u32]) -> Result<String> {
        if self.1.fixture_bytes() {
            let mut out = String::with_capacity(ids.len());
            for &id in ids {
                out.push_str(&self.0.piece(id).1);
            }
            Ok(out)
        } else {
            self.1.decode(ids, true)
        }
    }

    fn eval_sequence(
        &self,
        prompt: &[u32],
        mode: StepMode<'_>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<SeqOut> {
        if cancelled() {
            return Err("cancelled".into());
        }
        let mut cache = B::Cache::default();
        self.0.ingest(&mut cache, prompt)?;
        match mode {
            StepMode::TeacherForce(forced) => {
                let mut rows = Vec::with_capacity(forced.len());
                for (pos, &tok) in forced.iter().enumerate() {
                    if cancelled() {
                        return Err("cancelled".into());
                    }
                    let logits = self.0.logits(&cache, 1)?;
                    rows.push(logits);
                    if pos + 1 < forced.len() {
                        self.0.ingest(&mut cache, &[tok])?;
                    }
                }
                Ok(SeqOut {
                    token_ids: forced.to_vec(),
                    finish_reason: "teacher_forced",
                    logits_rows: rows,
                })
            }
            StepMode::Generate {
                max_tokens,
                sampler,
                stop_ids,
                capture_logits,
            } => {
                let mut rng = Mt::new(sampler.seed);
                let mut ids = Vec::with_capacity(max_tokens.min(4096));
                let mut rows = Vec::with_capacity(if capture_logits {
                    max_tokens.min(4096)
                } else {
                    0
                });
                let mut finish_reason = "length";
                for step in 0..max_tokens {
                    if cancelled() {
                        return Err("cancelled".into());
                    }
                    let logits = self.0.logits(&cache, 1)?;
                    let next_id = sampler.pick(&logits, &mut rng)?;
                    if capture_logits {
                        rows.push(logits);
                    }
                    ids.push(next_id);
                    let stopped = self.0.is_stop(next_id) || stop_ids.contains(&next_id);
                    if stopped {
                        finish_reason = "stop";
                        break;
                    }
                    if step + 1 < max_tokens {
                        self.0.ingest(&mut cache, &[next_id])?;
                    }
                }
                Ok(SeqOut {
                    token_ids: ids,
                    finish_reason,
                    logits_rows: rows,
                })
            }
        }
    }
}

#[cfg(feature = "keepsake")]
impl EvalModel for crate::keepsake::Keepsake {
    fn vocab_size(&self) -> usize {
        self.vocab_size()
    }

    fn context_limit(&self) -> usize {
        self.context()
    }

    fn is_stop(&self, token: u32) -> bool {
        token == self.eos()
    }

    fn encode_prompt(&self, encoding: &str, item: &Value) -> Result<Vec<u32>> {
        match encoding {
            "token_ids" => parse_token_ids_item(item),
            "text_json" => {
                let text = item["text"].as_str().ok_or("invalid_input")?;
                self.encode_text(text).map_err(|_| "invalid_input".into())
            }
            "chat_json" => Err("unsupported_encoding".into()),
            _ => Err("unsupported_encoding".into()),
        }
    }

    fn decode_tokens(&self, ids: &[u32]) -> Result<String> {
        Ok(self.decode_ids(ids)?.concat())
    }

    fn eval_sequence(
        &self,
        prompt: &[u32],
        mode: StepMode<'_>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<SeqOut> {
        let (last, prefix) = prompt.split_last().ok_or("invalid_input")?;
        let mut decoder = self.decoder();
        for block in prefix.chunks(crate::keepsake::model::PROMPT_BLOCK) {
            if cancelled() {
                return Err("cancelled".into());
            }
            decoder.feed(block)?;
        }
        if cancelled() {
            return Err("cancelled".into());
        }
        let mut cur_logits = decoder.step(*last)?.to_vec();
        match mode {
            StepMode::TeacherForce(forced) => {
                let mut rows = Vec::with_capacity(forced.len());
                for (pos, &tok) in forced.iter().enumerate() {
                    if cancelled() {
                        return Err("cancelled".into());
                    }
                    rows.push(std::mem::take(&mut cur_logits));
                    if pos + 1 < forced.len() {
                        cur_logits = decoder.step(tok)?.to_vec();
                    }
                }
                Ok(SeqOut {
                    token_ids: forced.to_vec(),
                    finish_reason: "teacher_forced",
                    logits_rows: rows,
                })
            }
            StepMode::Generate {
                max_tokens,
                sampler,
                stop_ids,
                capture_logits,
            } => {
                let mut rng = Mt::new(sampler.seed);
                let mut ids = Vec::with_capacity(max_tokens.min(4096));
                let mut rows = Vec::with_capacity(if capture_logits {
                    max_tokens.min(4096)
                } else {
                    0
                });
                let mut finish_reason = "length";
                for step in 0..max_tokens {
                    if cancelled() {
                        return Err("cancelled".into());
                    }
                    let next_id = sampler.pick(&cur_logits, &mut rng)?;
                    if capture_logits {
                        rows.push(std::mem::take(&mut cur_logits));
                    }
                    ids.push(next_id);
                    let stopped = self.is_stop(next_id) || stop_ids.contains(&next_id);
                    if stopped {
                        finish_reason = "stop";
                        break;
                    }
                    if step + 1 < max_tokens {
                        cur_logits = decoder.step(next_id)?.to_vec();
                    }
                }
                Ok(SeqOut {
                    token_ids: ids,
                    finish_reason,
                    logits_rows: rows,
                })
            }
        }
    }
}

pub fn parse_logits_spec(body: &Value) -> Result<LogitsSpec> {
    let Some(raw) = body.get("logits") else {
        return Ok(LogitsSpec::default());
    };
    if raw.is_null() {
        return Ok(LogitsSpec::default());
    }
    let obj = raw.as_object().ok_or("invalid_request")?;
    for key in obj.keys() {
        if !matches!(
            key.as_str(),
            "mode" | "top_k" | "score_ids" | "dtype" | "stage" | "include_prompt_last"
        ) {
            return Err("invalid_request".into());
        }
    }
    if let Some(dtype) = obj.get("dtype") {
        if !dtype.is_null() && dtype.as_str() != Some("f32") {
            return Err("invalid_request".into());
        }
    }
    if let Some(stage) = obj.get("stage") {
        if !stage.is_null() && stage.as_str() != Some("pre_sample") {
            return Err("invalid_request".into());
        }
    }
    if let Some(flag) = obj.get("include_prompt_last") {
        if !flag.is_null() && !flag.is_boolean() {
            return Err("invalid_request".into());
        }
    }
    let mode_str = match obj.get("mode") {
        None | Some(Value::Null) => "top_k",
        Some(v) => v.as_str().ok_or("invalid_request")?,
    };
    let mode = match mode_str {
        "top_k" => {
            let k = match obj.get("top_k") {
                None | Some(Value::Null) => 32usize,
                Some(v) => {
                    let n = v
                        .as_u64()
                        .and_then(|x| usize::try_from(x).ok())
                        .ok_or("invalid_request")?;
                    if n == 0 {
                        return Err("invalid_request".into());
                    }
                    n
                }
            };
            LogitsMode::TopK(k)
        }
        "full" => {
            if let Some(v) = obj.get("top_k") {
                if !v.is_null() && v.as_u64().is_none_or(|n| n == 0) {
                    return Err("invalid_request".into());
                }
            }
            LogitsMode::Full
        }
        _ => return Err("invalid_request".into()),
    };
    let mut score_ids = Vec::new();
    if let Some(val) = obj.get("score_ids") {
        if !val.is_null() {
            for id in parse_u32_array(val, "invalid_request")? {
                if !score_ids.contains(&id) {
                    score_ids.push(id);
                }
            }
        }
    }
    Ok(LogitsSpec { mode, score_ids })
}

pub struct PreparedProbe {
    pub id: String,
    pub prompt: Vec<u32>,
    pub teacher_force_ids: Option<Vec<u32>>,
    pub score_ids: Vec<u32>,
    pub max_tokens: usize,
    pub stop_ids: Vec<u32>,
    pub sampler: SamplerParams,
}

pub struct PreparedTask {
    pub id: String,
    pub prompt: Vec<u32>,
    pub max_tokens: usize,
    pub stop_ids: Vec<u32>,
    pub sampler: SamplerParams,
}

pub struct PreparedEval {
    pub logits: LogitsSpec,
    pub probes: Vec<PreparedProbe>,
    pub tasks: Vec<PreparedTask>,
}

fn infer_encoding<'a>(obj: &'a Map<String, Value>, default_encoding: &'a str) -> Result<&'a str> {
    if let Some(v) = obj.get("input_encoding") {
        if !v.is_null() {
            return v.as_str().ok_or_else(|| "invalid_input".into());
        }
    }
    if obj.get("tokens").is_some() {
        Ok("token_ids")
    } else if obj.get("messages").is_some() {
        Ok("chat_json")
    } else if obj.get("text").is_some() {
        Ok("text_json")
    } else {
        Ok(default_encoding)
    }
}

pub fn prepare_eval<M: EvalModel>(
    model: &M,
    budget: &Arc<Budget>,
    default_encoding: &str,
    eval_bytes: &[u8],
    logits: LogitsSpec,
) -> Result<PreparedEval> {
    if eval_bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
        return Err("invalid_input".into());
    }
    let payload: Value = serde_json::from_slice(eval_bytes).map_err(|_| "invalid_input")?;
    let root = payload.as_object().ok_or("invalid_input")?;
    for key in root.keys() {
        if !matches!(key.as_str(), "probes" | "tasks") {
            return Err("invalid_input".into());
        }
    }
    let vocab = model.vocab_size();
    let max_prompt = model.max_prompt_id();
    let ctx_cap = model.context_limit().min(budget.capacity());
    for &id in &logits.score_ids {
        if (id as usize) >= vocab {
            return Err("invalid_input".into());
        }
    }

    let mut probes = Vec::new();
    if let Some(raw_probes) = root.get("probes") {
        if !raw_probes.is_null() {
            let arr = raw_probes.as_array().ok_or("invalid_input")?;
            probes.reserve(arr.len());
            for item in arr {
                let obj = item.as_object().ok_or("invalid_input")?;
                let id = obj
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .ok_or("invalid_input")?
                    .to_owned();
                let enc = infer_encoding(obj, default_encoding)?;
                let prompt = model.encode_prompt(enc, item)?;
                if prompt.is_empty() || prompt.iter().any(|&t| (t as usize) >= max_prompt) {
                    return Err("invalid_input".into());
                }
                let teacher_force_ids = match obj.get("teacher_force_ids") {
                    None | Some(Value::Null) => None,
                    Some(v) => {
                        let ids = parse_u32_array(v, "invalid_input")?;
                        if ids.is_empty() || ids.iter().any(|&t| (t as usize) >= vocab) {
                            return Err("invalid_input".into());
                        }
                        Some(ids)
                    }
                };
                let max_tokens = match obj.get("max_tokens") {
                    None | Some(Value::Null) => {
                        teacher_force_ids.as_ref().map_or(1, Vec::len)
                    }
                    Some(v) => {
                        let n = v
                            .as_u64()
                            .and_then(|x| usize::try_from(x).ok())
                            .ok_or("invalid_request")?;
                        if n == 0 && teacher_force_ids.is_none() {
                            return Err("invalid_request".into());
                        }
                        n
                    }
                };
                let stop_ids = match obj.get("stop_ids") {
                    None | Some(Value::Null) => Vec::new(),
                    Some(v) => {
                        let ids = parse_u32_array(v, "invalid_input")?;
                        if ids.iter().any(|&t| (t as usize) >= vocab) {
                            return Err("invalid_input".into());
                        }
                        ids
                    }
                };
                let mut score_ids = logits.score_ids.clone();
                if let Some(v) = obj.get("score_ids") {
                    if !v.is_null() {
                        for sid in parse_u32_array(v, "invalid_input")? {
                            if (sid as usize) >= vocab {
                                return Err("invalid_input".into());
                            }
                            if !score_ids.contains(&sid) {
                                score_ids.push(sid);
                            }
                        }
                    }
                }
                let sampler = SamplerParams::parse(obj)?;
                let steps = teacher_force_ids.as_ref().map_or(max_tokens, Vec::len);
                let total = prompt.len().checked_add(steps).ok_or("invalid_input")?;
                if total > ctx_cap {
                    return Err("invalid_input".into());
                }
                probes.push(PreparedProbe {
                    id,
                    prompt,
                    teacher_force_ids,
                    score_ids,
                    max_tokens,
                    stop_ids,
                    sampler,
                });
            }
        }
    }

    let mut tasks = Vec::new();
    if let Some(raw_tasks) = root.get("tasks") {
        if !raw_tasks.is_null() {
            let arr = raw_tasks.as_array().ok_or("invalid_input")?;
            tasks.reserve(arr.len());
            for item in arr {
                let obj = item.as_object().ok_or("invalid_input")?;
                let id = obj
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .ok_or("invalid_input")?
                    .to_owned();
                let enc = infer_encoding(obj, default_encoding)?;
                let prompt = model.encode_prompt(enc, item)?;
                if prompt.is_empty() || prompt.iter().any(|&t| (t as usize) >= max_prompt) {
                    return Err("invalid_input".into());
                }
                let max_tokens = match obj.get("max_tokens") {
                    None | Some(Value::Null) => 128usize,
                    Some(v) => {
                        let n = v
                            .as_u64()
                            .and_then(|x| usize::try_from(x).ok())
                            .ok_or("invalid_request")?;
                        if n == 0 {
                            return Err("invalid_request".into());
                        }
                        n
                    }
                };
                let stop_ids = match obj.get("stop_ids") {
                    None | Some(Value::Null) => Vec::new(),
                    Some(v) => {
                        let ids = parse_u32_array(v, "invalid_input")?;
                        if ids.iter().any(|&t| (t as usize) >= vocab) {
                            return Err("invalid_input".into());
                        }
                        ids
                    }
                };
                let sampler = SamplerParams::parse(obj)?;
                let total = prompt.len().checked_add(max_tokens).ok_or("invalid_input")?;
                if total > ctx_cap {
                    return Err("invalid_input".into());
                }
                tasks.push(PreparedTask {
                    id,
                    prompt,
                    max_tokens,
                    stop_ids,
                    sampler,
                });
            }
        }
    }

    Ok(PreparedEval {
        logits,
        probes,
        tasks,
    })
}

/// Exact numerically stable `f64` log-sum-exp over all vocabulary logits.
pub fn logsumexp_f64(logits: &[f32]) -> Result<f64> {
    if logits.is_empty() {
        return Err("empty logits".into());
    }
    let mut max = f64::NEG_INFINITY;
    for &x in logits {
        if x.is_nan() || x == f32::INFINITY {
            return Err("invalid logit".into());
        }
        let v = f64::from(x);
        if v > max {
            max = v;
        }
    }
    if !max.is_finite() {
        return Err("no finite logit".into());
    }
    let mut sum = 0.0f64;
    for &x in logits {
        sum += (f64::from(x) - max).exp();
    }
    Ok(max + sum.ln())
}

/// Exact top-`k` `(token_id, logit)` pairs sorted descending with lowest-ID
/// tie-break (treating `+0.0` and `-0.0` identically). No upper cap on `k`.
pub fn top_k_pairs(logits: &[f32], k: usize) -> Result<Vec<(u32, f32)>> {
    if k == 0 {
        return Err("invalid_request".into());
    }
    if logits.is_empty() {
        return Err("empty logits".into());
    }
    for &x in logits {
        if x.is_nan() || x == f32::INFINITY {
            return Err("invalid logit".into());
        }
    }
    let n = logits.len();
    let take = k.min(n);
    let mut ids: Vec<usize> = (0..n).collect();
    let cmp = |&a: &usize, &b: &usize| {
        logits[b]
            .partial_cmp(&logits[a])
            .unwrap()
            .then_with(|| a.cmp(&b))
    };
    if take < n {
        ids.select_nth_unstable_by(take - 1, cmp);
        ids.truncate(take);
    }
    ids.sort_unstable_by(cmp);
    let mut out = Vec::with_capacity(take);
    for id in ids {
        let token_id = u32::try_from(id).map_err(|_| "token id overflow")?;
        out.push((token_id, logits[id]));
    }
    Ok(out)
}

pub struct EvalOutput {
    pub body: Value,
    pub full_logits: Option<Vec<u8>>,
}

/// Runs all prepared probes and tasks in order, each from a clean fresh state.
pub fn execute_eval<M: EvalModel>(
    model: &M,
    budget: &Arc<Budget>,
    request_id: u64,
    model_handle: &str,
    worker: &Value,
    prepared: PreparedEval,
    cancelled: &dyn Fn() -> bool,
) -> Result<EvalOutput> {
    let vocab = model.vocab_size();
    let mut probe_results = Vec::with_capacity(prepared.probes.len());
    let mut full_bytes: Option<Vec<u8>> = match prepared.logits.mode {
        LogitsMode::Full => Some(Vec::new()),
        LogitsMode::TopK(_) => None,
    };
    let mut total_rows: usize = 0;

    for probe in &prepared.probes {
        if cancelled() {
            return Err("cancelled".into());
        }
        let steps = probe
            .teacher_force_ids
            .as_ref()
            .map_or(probe.max_tokens, Vec::len);
        let _pages = budget
            .reserve(probe.prompt.len().checked_add(steps).ok_or("context overflow")?)
            .map_err(|_| "cache page budget exceeded")?;
        let step_mode = match &probe.teacher_force_ids {
            Some(forced) => StepMode::TeacherForce(forced),
            None => StepMode::Generate {
                max_tokens: probe.max_tokens,
                sampler: probe.sampler,
                stop_ids: &probe.stop_ids,
                capture_logits: true,
            },
        };
        let seq = model.eval_sequence(&probe.prompt, step_mode, cancelled)?;
        let prompt_hash = ids_sha256(&probe.prompt);
        let logits_val = match prepared.logits.mode {
            LogitsMode::TopK(k) => {
                let mut entries = Vec::with_capacity(seq.logits_rows.len());
                for (pos, row) in seq.logits_rows.iter().enumerate() {
                    let top = top_k_pairs(row, k)?;
                    let top_json: Vec<Value> = top
                        .into_iter()
                        .map(|(tid, val)| json!([tid, val]))
                        .collect();
                    let scored_json: Vec<Value> = probe
                        .score_ids
                        .iter()
                        .map(|&sid| json!([sid, row[sid as usize]]))
                        .collect();
                    let lse = logsumexp_f64(row)?;
                    let mut entry = json!({
                        "pos": pos,
                        "top_k": top_json,
                        "scored": scored_json,
                        "lse": lse,
                    });
                    if let Some(forced) = &probe.teacher_force_ids {
                        let fid = forced[pos];
                        entry["forced_id"] = json!(fid);
                        entry["forced_logit"] = json!(row[fid as usize]);
                    }
                    entries.push(entry);
                }
                Value::Array(entries)
            }
            LogitsMode::Full => {
                let buf = full_bytes.as_mut().unwrap();
                let offset_rows = total_rows;
                let rows = seq.logits_rows.len();
                let byte_start = buf.len();
                let needed = rows
                    .checked_mul(vocab)
                    .and_then(|n| n.checked_mul(4))
                    .ok_or("logits size overflow")?;
                buf.reserve(needed);
                for row in &seq.logits_rows {
                    if row.len() != vocab {
                        return Err("wrong logits shape".into());
                    }
                    for &x in row {
                        if x.is_nan() || x == f32::INFINITY {
                            return Err("invalid logit".into());
                        }
                        buf.extend_from_slice(&x.to_le_bytes());
                    }
                }
                let slice_hash = sha256(&buf[byte_start..]);
                total_rows = total_rows.checked_add(rows).ok_or("logits row overflow")?;
                json!({
                    "offset_rows": offset_rows,
                    "rows": rows,
                    "vocab_size": vocab,
                    "sha256": slice_hash,
                })
            }
        };
        let mut entry = json!({
            "id": probe.id,
            "prompt_ids_sha256": prompt_hash,
            "prompt_tokens": probe.prompt.len(),
            "token_ids": seq.token_ids,
            "finish_reason": seq.finish_reason,
            "logits": logits_val,
        });
        if probe.teacher_force_ids.is_some() {
            entry["teacher_forced"] = json!(true);
        }
        probe_results.push(entry);
    }

    let mut task_results = Vec::with_capacity(prepared.tasks.len());
    for task in &prepared.tasks {
        if cancelled() {
            return Err("cancelled".into());
        }
        let _pages = budget
            .reserve(
                task.prompt
                    .len()
                    .checked_add(task.max_tokens)
                    .ok_or("context overflow")?,
            )
            .map_err(|_| "cache page budget exceeded")?;
        let seq = model.eval_sequence(
            &task.prompt,
            StepMode::Generate {
                max_tokens: task.max_tokens,
                sampler: task.sampler,
                stop_ids: &task.stop_ids,
                capture_logits: false,
            },
            cancelled,
        )?;
        let answer = model.decode_tokens(&seq.token_ids)?;
        task_results.push(json!({
            "id": task.id,
            "prompt_ids_sha256": ids_sha256(&task.prompt),
            "prompt_tokens": task.prompt.len(),
            "token_ids": seq.token_ids,
            "answer": answer,
            "finish_reason": seq.finish_reason,
        }));
    }

    let mut body = json!({
        "outcome": "done",
        "model": model_handle,
        "worker": worker,
        "probes": probe_results,
        "tasks": task_results,
    });
    if let Some(ref buf) = full_bytes {
        let full_hash = sha256(buf);
        body["output"] = frame::region(request_id, buf.len() as u64, frame::LOGITS_F32);
        body["logits_sha256"] = json!(full_hash);
        body["logits_meta"] = json!({
            "mode": "full",
            "dtype": "f32",
            "endian": "little",
            "stage": "pre_sample",
            "total_rows": total_rows,
            "vocab_size": vocab,
            "byte_length": buf.len(),
            "sha256": full_hash,
        });
    }
    Ok(EvalOutput { body, full_logits: full_bytes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{prompt::Config, reference::Reference};

    #[test]
    fn top_k_tie_break_and_lse_and_full_vocab() {
        let logits = [0.0f32, -0.0, 2.5, 2.5, -10.0];
        let top2 = top_k_pairs(&logits, 2).unwrap();
        assert_eq!(top2, vec![(2, 2.5), (3, 2.5)]);
        let all = top_k_pairs(&logits, 5).unwrap();
        assert_eq!(all.len(), 5);
        assert_eq!(all[0].0, 2);
        assert_eq!(all[1].0, 3);
        // +0.0 and -0.0 tie; lowest token id (0) must precede id 1.
        assert_eq!(all[2].0, 0);
        assert_eq!(all[3].0, 1);
        assert_eq!(all[4].0, 4);
        let lse = logsumexp_f64(&logits).unwrap();
        let expected = (0.0f64.exp() + 0.0f64.exp() + 2.5f64.exp() * 2.0 + (-10.0f64).exp()).ln();
        assert!((lse - expected).abs() < 1e-12);
        // Extreme magnitudes stay finite in f64.
        let big = logsumexp_f64(&[1000.0, 1000.0]).unwrap();
        assert!((big - (1000.0 + 2.0f64.ln())).abs() < 1e-12);
    }

    #[test]
    fn mt19937_matches_libstdcxx_reference() {
        let mut r = Mt::new(5489);
        assert_eq!([r.word(), r.word(), r.word()], [3499211612, 581869302, 3890346734]);
    }

    #[test]
    fn eval_run_reference_topk_teacher_force_and_full() {
        let cfg: Config = serde_json::from_value(json!({"pages": 16})).unwrap();
        let prompt = Prompt::load(&cfg).unwrap();
        let dev = Reference { drafting: false };
        let model = (&dev, &prompt);
        let budget = Budget::unbounded();
        let eval_doc = json!({
            "probes": [
                {
                    "id": "free-1",
                    "input_encoding": "token_ids",
                    "tokens": [1, 2, 3],
                    "max_tokens": 3,
                    "score_ids": [0, 25]
                },
                {
                    "id": "tf-1",
                    "input_encoding": "token_ids",
                    "tokens": [1, 2, 3],
                    "teacher_force_ids": [4, 5],
                    "score_ids": [4, 5]
                }
            ],
            "tasks": [
                {
                    "id": "task-1",
                    "input_encoding": "chat_json",
                    "messages": [{"role": "user", "content": "hi"}],
                    "max_tokens": 4
                }
            ]
        });
        let raw = serde_json::to_vec(&eval_doc).unwrap();
        let worker = json!({"kind": "neon-decode", "backend": "ref-stub"});

        // top_k == vocab_size (26): full vocab in JSON, no upper cap.
        let spec_all = parse_logits_spec(&json!({"logits": {"mode": "top_k", "top_k": 26, "score_ids": [7]}})).unwrap();
        let prep = prepare_eval(&model, &budget, "chat_json", &raw, spec_all).unwrap();
        let out = execute_eval(&model, &budget, 10, "ref-0", &worker, prep, &|| false).unwrap();
        assert!(out.full_logits.is_none());
        assert_eq!(out.body["probes"][0]["logits"][0]["top_k"].as_array().unwrap().len(), 26);
        assert_eq!(out.body["probes"][0]["prompt_ids_sha256"], ids_sha256(&[1, 2, 3]));
        assert_eq!(out.body["probes"][1]["teacher_forced"], true);
        assert_eq!(out.body["probes"][1]["token_ids"], json!([4, 5]));
        assert_eq!(out.body["probes"][1]["finish_reason"], "teacher_forced");
        assert_eq!(out.body["tasks"][0]["token_ids"].as_array().unwrap().len(), 4);
        assert!(out.body["tasks"][0]["prompt_ids_sha256"].as_str().unwrap().len() == 64);

        // full binary FD mode.
        let spec_full = parse_logits_spec(&json!({"logits": {"mode": "full"}})).unwrap();
        let prep2 = prepare_eval(&model, &budget, "chat_json", &raw, spec_full).unwrap();
        let out2 = execute_eval(&model, &budget, 11, "ref-0", &worker, prep2, &|| false).unwrap();
        let bytes = out2.full_logits.unwrap();
        assert_eq!(bytes.len(), (3 + 2) * 26 * 4);
        assert_eq!(out2.body["logits_sha256"], sha256(&bytes));
        assert_eq!(out2.body["probes"][0]["logits"]["offset_rows"], 0);
        assert_eq!(out2.body["probes"][0]["logits"]["rows"], 3);
        assert_eq!(out2.body["probes"][1]["logits"]["offset_rows"], 3);
        assert_eq!(out2.body["probes"][1]["logits"]["rows"], 2);
        let p0_end = 3 * 26 * 4;
        assert_eq!(out2.body["probes"][0]["logits"]["sha256"], sha256(&bytes[..p0_end]));
        assert_eq!(out2.body["probes"][1]["logits"]["sha256"], sha256(&bytes[p0_end..]));
    }
}
