// SPDX-License-Identifier: Apache-2.0
//! File-by-value CPU path. The only model source is an owned descriptor
//! supplied by the launcher. No path reopening or reads through stdin buffers.
pub mod blake3;
pub mod model;
mod sample;

use crate::{backend::{Budget, Reservation}, identity, sha256, Result};
use model::Model;
use sample::{Mt, Params};
use serde::Deserialize;
use serde_json::Value;
use std::{fmt::Write, fs::File, os::{fd::AsRawFd, unix::fs::FileExt}, time::Instant};

fn copy(file: &File) -> Result<Vec<u8>> {
    let fd = file.as_raw_fd();
    let meta = file.metadata().map_err(|_| "model fstat")?;
    // SAFETY: both commands take only the fd of this live, borrowed file.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if !meta.is_file() || flags < 0 || flags & libc::O_ACCMODE != libc::O_RDONLY {
        return Err("model must be a regular read-only file".into());
    }
    #[cfg(target_os = "linux")]
    {
        let seals = unsafe { libc::fcntl(fd, libc::F_GET_SEALS) };
        let required = libc::F_SEAL_WRITE | libc::F_SEAL_GROW | libc::F_SEAL_SHRINK;
        if seals >= 0 && seals & required != required { return Err("unsealed model".into()); }
    }
    let len = usize::try_from(meta.len()).map_err(|_| "model length")?;
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(len).map_err(|_| "model allocation")?;
    bytes.resize(len,0);
    file.read_exact_at(&mut bytes,0).map_err(|_| "short model read")?;
    if file.read_at(&mut [0],meta.len()).map_err(|_| "model EOF")? != 0
        || file.metadata().map_err(|_| "model fstat")?.len() != meta.len() {
        return Err("model length changed".into());
    }
    Ok(bytes)
}

pub struct Keepsake { digest: String, bytes_len: u64, model: Model }

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input { text: String }

pub(crate) struct Request {
    prompt: Vec<u32>,
    params: Params,
    _pages: Reservation,
}

pub(crate) struct Completion {
    pub prompt: Vec<u32>,
    pub ids: Vec<u32>,
    pub pieces: Vec<String>,
    pub end: &'static str,
    pub exact: bool,
    pub first_us: u128,
}

impl Keepsake {
    pub fn load(file: File, pins: Option<&Value>) -> Result<Self> {
        let prefer_sha256 = pins
            .and_then(|p| p["model"].as_str())
            .is_some_and(|s| s.starts_with("sha256:"));
        let bytes = copy(&file)?;
        let digest = Self::compute_digest(&bytes, prefer_sha256);
        if let Some(p) = pins {
            if p["model"] != digest || p["tokenizer"] != digest || p["template"] != "none" {
                return Err("identity mismatch: keepsake file".into());
            }
        }
        let bytes_len = bytes.len() as u64;
        let model = Model::parse(&bytes)?;
        drop(file);
        Ok(Self { digest, bytes_len, model })
    }
    pub fn load_unverified(file: File, prefer_sha256: bool) -> Result<Self> {
        let bytes = copy(&file)?;
        let digest = Self::compute_digest(&bytes, prefer_sha256);
        let bytes_len = bytes.len() as u64;
        let model = Model::parse(&bytes)?;
        drop(file);
        Ok(Self { digest, bytes_len, model })
    }
    fn compute_digest(bytes: &[u8], prefer_sha256: bool) -> String {
        if prefer_sha256 {
            format!("sha256:{}", sha256(bytes))
        } else {
            let mut tag = String::from("blake3:");
            for b in blake3::hash(bytes) { write!(&mut tag, "{b:02x}").unwrap(); }
            tag
        }
    }
    pub fn observed(&self) -> Result<Value> { identity::cpu(&self.digest) }
    /// The short `execution` object: a keepsake has no packed form and runs
    /// only on the exact CPU path.
    pub fn execution(&self) -> Value { crate::execution::Execution::Fixed { backend: "cpu" }.to_json() }
    pub fn model_id(&self) -> &str { &self.digest }
    pub fn resident_bytes(&self) -> u64 { self.bytes_len }
    pub fn vocab_size(&self) -> usize { self.model.vocab_size() }
    pub fn context(&self) -> usize { self.model.context }
    pub fn eos(&self) -> u32 { self.model.eos }
    pub fn encode_text(&self, text: &str) -> Result<Vec<u32>> { self.model.encode(text) }
    pub fn decode_ids(&self, ids: &[u32]) -> Result<Vec<String>> { self.model.decode(ids) }
    pub fn decoder(&self) -> model::Decoder<'_> { self.model.decoder() }

    pub(crate) fn prepare(&self, bytes: &[u8], params: Option<&Value>,
                          budget: &std::sync::Arc<Budget>) -> Result<Request> {
        self.prepare_for(bytes, params, budget, None)
    }

    pub(crate) fn prepare_for(&self, bytes: &[u8], params: Option<&Value>,
                              budget: &std::sync::Arc<Budget>, handle: Option<&str>) -> Result<Request> {
        let params = Params::read_for(params, self.model_id(), handle)?;
        // Struct deserialization detects duplicate keys. It would also accept
        // a positional array, so require an object explicitly.
        if bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
            return Err("invalid_input".into());
        }
        let input: Input = serde_json::from_slice(bytes).map_err(|_| "invalid_input")?;
        let prompt = self.model.encode(&input.text).map_err(|_| "invalid_input")?;
        let total = prompt.len().checked_add(params.max_tokens).ok_or("invalid_input")?;
        if total > self.model.context.min(budget.capacity()) { return Err("invalid_input".into()); }
        let pages = budget.reserve(total).map_err(|_| "invalid_input")?;
        Ok(Request { prompt, params, _pages: pages })
    }

    // Invalid or incomplete output bytes must be refused *before* accepted.
    // Generate once into a bounded buffer, then publish only validated pieces.
    pub(crate) fn complete(&self, request: Request, start: Instant,
                           cancelled: impl Fn() -> bool) -> Result<Completion> {
        let Request { prompt, params, _pages } = request;
        let mut decoder = self.model.decoder();
        let mut rng = Mt::new(params.seed);
        let mut ids = Vec::new();
        let mut first_us = 0;
        let mut end = "length";
        let (last, prefix) = prompt.split_last().ok_or("missing BOS")?;
        let mut last = *last;
        for block in prefix.chunks(model::PROMPT_BLOCK) {
            if cancelled() { return Err("cancelled".into()); }
            decoder.feed(block)?;
        }

        for _ in 0..params.max_tokens {
            if cancelled() { return Err("cancelled".into()); }
            last = params.pick(decoder.step(last)?, &mut rng)?;
            if ids.is_empty() { first_us = start.elapsed().as_micros(); }
            ids.push(last);
            if last == self.model.eos { end = "stop"; break; }
        }
        let pieces = self.model.decode(&ids)?;
        Ok(Completion { prompt, ids, pieces, end, exact: params.return_token_ids, first_us })
    }
}
