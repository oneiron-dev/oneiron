// SPDX-License-Identifier: Apache-2.0
//! File-by-value CPU path. The only model source is an owned descriptor
//! supplied by the launcher. No path reopening or reads through stdin buffers.
pub mod blake3;
pub mod model;
mod sample;

use crate::{backend::{Budget, Reservation, TokenMix}, exact_memory::{EntryKind, ModeError, TextEncoder, Vocab},
            identity, sha256, Result};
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
        self.complete_with(request, start, cancelled, None)
    }

    /// [`Keepsake::complete`] with `mix` between each step's logits and the sampler's pick: the prompt's ids
    /// are committed before the first step, and each pick right after it. The sampler's top-k, top-p and
    /// temperature act on the mixed logits; nothing masks the logits before the mix.
    pub(crate) fn complete_with(&self, request: Request, start: Instant, cancelled: impl Fn() -> bool,
                                mut mix: Option<&mut dyn TokenMix>) -> Result<Completion> {
        let Request { prompt, params, _pages } = request;
        if let Some(mix) = mix.as_deref_mut() {
            prompt.iter().try_for_each(|&id| mix.commit(id))?;
        }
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

        let mut mixed = Vec::new();
        for _ in 0..params.max_tokens {
            if cancelled() { return Err("cancelled".into()); }
            let logits = decoder.step(last)?;
            last = match mix.as_deref_mut() {
                None => params.pick(logits, &mut rng)?,
                Some(mix) => {
                    mixed.clear();
                    mixed.extend_from_slice(logits);
                    mix.mix(&mut mixed)?;
                    params.pick(&mixed, &mut rng)?
                }
            };
            if let Some(mix) = mix.as_deref_mut() { mix.commit(last)?; }
            if ids.is_empty() { first_us = start.elapsed().as_micros(); }
            ids.push(last);
            if last == self.model.eos { end = "stop"; break; }
        }
        let pieces = self.model.decode(&ids)?;
        Ok(Completion { prompt, ids, pieces, end, exact: params.return_token_ids, first_us })
    }
}

/// GGUF token types (llama.cpp's `llama_token_type`) as the character table stores them.
const TOKEN_NORMAL: u8 = 1;
const TOKEN_UNKNOWN: u8 = 2;
const TOKEN_CONTROL: u8 = 3;
const TOKEN_USER_DEFINED: u8 = 4;
const TOKEN_UNUSED: u8 = 5;
const TOKEN_BYTE: u8 = 6;

/// The byte of a BYTE piece `<0xXX>` (two uppercase hex digits, as the loader requires).
fn byte_piece(piece: &str) -> Option<u8> {
    let hex = piece.strip_prefix("<0x")?.strip_suffix('>')?;
    (hex.len() == 2 && hex.bytes().all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b)))
        .then(|| u8::from_str_radix(hex, 16).ok())?
}

impl Keepsake {
    /// The exact memory's table of token bytes for this model (rule page 4.4 with N3 of answer 29): the bytes
    /// the keepsake decoder gives for each token inside a run. A NORMAL piece is its one scalar (U+2581 is a
    /// space); a BYTE piece `<0xXX>` is its byte; UNKNOWN and UNUSED tokens decode to nothing; every CONTROL
    /// and USER_DEFINED token (BOS and EOS among them) is emptied (N3 b). The loader refuses every other piece,
    /// so this table has no inexact entry and the mode is never refused for a loaded keepsake.
    pub fn exact_memory_vocab(&self) -> std::result::Result<Vocab, ModeError> {
        let n = self.model.vocab_size();
        let ids = 0..u32::try_from(n).unwrap_or(u32::MAX);
        let emptied: Vec<u32> = ids
            .filter(|&id| matches!(self.model.token_piece(id), Some((_, TOKEN_CONTROL | TOKEN_USER_DEFINED))))
            .collect();
        Vocab::build(n, &emptied, "keepsake:characters", |id, out| match self.model.token_piece(id) {
            None => EntryKind::Absent,
            Some(("\u{2581}", TOKEN_NORMAL)) => {
                out.push(b' ');
                EntryKind::Exact
            }
            Some((piece, TOKEN_NORMAL)) => {
                out.extend_from_slice(piece.as_bytes());
                EntryKind::Exact
            }
            Some((_, TOKEN_UNKNOWN | TOKEN_UNUSED)) => EntryKind::Exact,
            Some((piece, TOKEN_BYTE)) => match byte_piece(piece) {
                Some(byte) => {
                    out.push(byte);
                    EntryKind::Exact
                }
                None => EntryKind::Inexact,
            },
            Some(_) => EntryKind::Inexact,
        })
    }
}

impl Keepsake {
    /// Step A's encoder of the exact memory: the model's own character table.
    pub fn text_encoder(&self) -> &dyn TextEncoder {
        &self.model
    }
}

/// Step A's encoder over the character table: the ids `encode` gives, without the BOS it puts first.
impl TextEncoder for Model {
    fn encode_text(&self, text: &str) -> Result<Vec<u32>> {
        let mut ids = self.encode(text)?;
        ids.remove(0);
        Ok(ids)
    }

    /// The character table encodes one scalar at a time, so the first id is the first scalar's alone. A
    /// scalar outside the table has no canonical id: `None`, and step B maps the tail by its bytes.
    fn first_token(&self, text: &str) -> Result<Option<u32>> {
        let Some(first) = text.chars().next() else { return Ok(None) };
        let mut buf = [0u8; 4];
        Ok(self.encode(first.encode_utf8(&mut buf)).ok().and_then(|ids| ids.get(1).copied()))
    }
}
