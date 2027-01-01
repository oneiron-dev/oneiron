// SPDX-License-Identifier: Apache-2.0
//! Pure-Rust GGUF v3 reader for `qwen35` models.
//!
//! The parser is strict on purpose: the architecture string, every
//! hyperparameter that the forward pass relies on, the shape (GGML
//! dimension order, `dims[0]` = contiguous/inner dimension) of every
//! required tensor, tensor spans (alignment, bounds, non-overlap) and
//! the tokenizer tables are all validated before a `Model` is handed
//! to the CPU or Metal engines. Shapes that would overflow `usize`
//! arithmetic or force absurd allocations are rejected against the
//! limits below. Optional tokenizer metadata (absent in tiny test
//! models) yields empty `tokens`/`token_types`/`merges`/`template`
//! and `eos: None`; when present it must agree with the embedding
//! table's vocabulary size.
//!
//! Both tensor forms used in the wild are accepted, but never mixed
//! within one layer:
//!
//! * recurrent (GDN) layers: fused `attn_qkv_gate.weight` plus
//!   `ssm_beta_alpha.weight` (or `ssm_beta_alpha_cat.weight`), or the
//!   split `attn_qkv.weight` + `attn_gate.weight` and
//!   `ssm_beta.weight` + `ssm_alpha.weight`;
//! * full-attention layers: split `attn_q.weight` (query+gate fused
//!   per head, as in the real file), a fused `attn_qkv.weight`, or a
//!   split with a separate `attn_gate.weight`.
//!
//! `tokenizer_spans` records, in encounter order, the raw byte range
//! of every `tokenizer.*` metadata entry except `tokenizer.chat_template*`,
//! from its key-length prefix through the end of its value, so callers
//! can hash exactly the bytes that were hashed for `MODEL.json`.

use crate::quant::row_bytes;
use crate::Result;
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

// Metadata value types (GGUF v3).
const META_UINT8: u32 = 0;
const META_INT8: u32 = 1;
const META_UINT16: u32 = 2;
const META_INT16: u32 = 3;
const META_UINT32: u32 = 4;
const META_INT32: u32 = 5;
const META_FLOAT32: u32 = 6;
const META_BOOL: u32 = 7;
const META_STRING: u32 = 8;
const META_ARRAY: u32 = 9;
const META_UINT64: u32 = 10;
const META_INT64: u32 = 11;
const META_FLOAT64: u32 = 12;

// Hard limits. The real 9B file sits far inside all of them
// (32 layers, 4096-wide, 248320 vocab, 262144 context); tiny models
// are far below. Anything outside is rejected before the engines
// allocate buffers sized by these numbers.
const MAX_LAYERS: usize = 256;
const MAX_EMBD: usize = 32768;
const MAX_FF: usize = 131072;
const MAX_HEADS: usize = 1024;
const MAX_HEAD_DIM: usize = 2048;
const MAX_INTERVAL: usize = 1_048_576;
const MAX_CONV: usize = 256;
const MAX_STATE: usize = 2048;
const MAX_RANK: usize = 4096;
const MAX_GROUPS: usize = 4096;
const MAX_INNER: usize = 1_048_576;
const MAX_CONTEXT: usize = 1_048_576;
const MAX_VOCAB: usize = 2_000_000;
const MAX_DIM: usize = 1_048_576;
const MAX_CONV_DIM: usize = 2_097_152;
const MAX_RANK_DIMS: usize = 4;

/// One GGUF tensor: an absolute byte span plus GGML-order dimensions.
#[derive(Clone, Debug)]
pub struct Tensor {
    /// GGML order: `dims[0]` is the contiguous (input) dimension.
    pub dims: Vec<usize>,
    /// GGML type id (0 F32, 1 F16, 8 Q8_0, 12 Q4_K, 13 Q5_K, 14 Q6_K, 30 BF16).
    pub kind: u32,
    /// Absolute offset of the tensor data in the file.
    pub offset: usize,
    /// Length of the tensor data in bytes.
    pub len: usize,
}

impl Tensor {
    pub(crate) fn check_dims(&self, name: &str, dims: &[usize]) -> Result<()> {
        if self.dims != dims {
            return Err(format!(
                "tensor {name} dims {:?}, expected {dims:?}",
                self.dims
            ));
        }
        Ok(())
    }

    /// Borrow the original packed bytes from a complete GGUF mapping. `offset`
    /// already includes the aligned data base; there is no second alignment.
    pub fn bytes<'a>(&self, data: &'a [u8]) -> Result<&'a [u8]> {
        let end = self.offset.checked_add(self.len).ok_or("tensor span overflow")?;
        data.get(self.offset..end).ok_or_else(|| "truncated tensor span".into())
    }
}

/// Qwen3.5 hyperparameters extracted from `qwen35.*` metadata.
#[derive(Clone, Debug)]
pub struct Hp {
    pub layers: usize,
    pub embd: usize,
    pub ff: usize,
    pub heads: usize,
    pub kv_heads: usize,
    /// Attention key per-head dimension (`qwen35.attention.key_length`).
    pub head_dim: usize,
    /// Attention value per-head dimension (`qwen35.attention.value_length`).
    pub value_dim: usize,
    /// Full-attention interval (`qwen35.full_attention_interval`).
    pub interval: usize,
    /// Partial rotary dimension (`qwen35.rope.dimension_count`).
    pub rope_dim: usize,
    /// GDN causal-conv kernel size (`qwen35.ssm.conv_kernel`).
    pub conv: usize,
    /// GDN inner size (`qwen35.ssm.inner_size`); equals `rank * state`.
    pub inner: usize,
    /// GDN head state size (`qwen35.ssm.state_size`).
    pub state: usize,
    /// GDN time-step rank / value-head count (`qwen35.ssm.time_step_rank`).
    pub rank: usize,
    /// GDN key/query head (group) count (`qwen35.ssm.group_count`).
    pub groups: usize,
    pub vocab: usize,
    pub context: usize,
    /// MRoPE dimension sections; they sum to `rope_dim / 2`.
    pub sections: [usize; 4],
    pub eps: f32,
    pub freq_base: f32,
}

impl Hp {
    /// True when layer `i` is a recurrent gated-delta-net layer.
    /// Layers at or beyond `layers` (e.g. MTP blocks) are not recurrent.
    pub fn recurrent(&self, i: usize) -> bool {
        i < self.layers && self.interval > 0 && (i + 1) % self.interval != 0
    }
}

/// A parsed and validated qwen35 GGUF model (no borrowed file data).
#[derive(Clone, Debug)]
pub struct Model {
    pub hp: Hp,
    pub tensors: BTreeMap<String, Tensor>,
    pub tokens: Vec<String>,
    pub token_types: Vec<i32>,
    pub merges: Vec<String>,
    pub template: String,
    pub eos: Option<u32>,
    /// Raw `tokenizer.*` metadata entry spans (excluding
    /// `tokenizer.chat_template*`), in encounter order.
    pub tokenizer_spans: Vec<Range<usize>>,
}

#[derive(Clone, Debug)]
enum MetaValue {
    U8(u8),
    I8(i8),
    U16(u16),
    I16(i16),
    U32(u32),
    I32(i32),
    F32(f32),
    Bool(bool),
    Str(String),
    Array(u32, Vec<MetaValue>),
    U64(u64),
    I64(i64),
    F64(f64),
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Reader { data, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if n > self.remaining() {
            return Err("truncated GGUF data".to_string());
        }
        let out = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(out)
    }

    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn i16(&mut self) -> Result<i16> {
        Ok(self.u16()? as i16)
    }

    fn u32(&mut self) -> Result<u32> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn i32(&mut self) -> Result<i32> {
        Ok(self.u32()? as i32)
    }

    fn u64(&mut self) -> Result<u64> {
        let b = self.take(8)?;
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    fn gguf_string(&mut self) -> Result<String> {
        let len = usize::try_from(self.u64()?).map_err(|_| "GGUF string length overflow".to_string())?;
        if len > 16 * 1024 * 1024 { return Err("oversized GGUF string".into()); }
        let bytes = self.take(len)?;
        String::from_utf8(bytes.to_vec()).map_err(|_| "invalid UTF-8 in GGUF string".to_string())
    }
}

fn read_meta_value(r: &mut Reader, ty: u32, depth: usize) -> Result<MetaValue> {
    match ty {
        META_UINT8 => Ok(MetaValue::U8(r.u8()?)),
        META_INT8 => Ok(MetaValue::I8(r.u8()? as i8)),
        META_UINT16 => Ok(MetaValue::U16(r.u16()?)),
        META_INT16 => Ok(MetaValue::I16(r.i16()?)),
        META_UINT32 => Ok(MetaValue::U32(r.u32()?)),
        META_INT32 => Ok(MetaValue::I32(r.i32()?)),
        META_FLOAT32 => {
            let b = r.take(4)?;
            Ok(MetaValue::F32(f32::from_le_bytes([b[0], b[1], b[2], b[3]])))
        }
        META_BOOL => match r.u8()? {
            0 => Ok(MetaValue::Bool(false)),
            1 => Ok(MetaValue::Bool(true)),
            _ => Err("invalid GGUF boolean value".to_string()),
        },
        META_STRING => Ok(MetaValue::Str(r.gguf_string()?)),
        META_ARRAY => {
            if depth > 4 {
                return Err("GGUF metadata array nesting too deep".to_string());
            }
            let elem_ty = r.u32()?;
            let count =
                usize::try_from(r.u64()?).map_err(|_| "GGUF array length overflow".to_string())?;
            // Every element occupies at least one byte.
            if count > MAX_VOCAB || count > r.remaining() {
                return Err("GGUF array length exceeds remaining data".to_string());
            }
            let mut values = Vec::new();
            for _ in 0..count {
                values.push(read_meta_value(r, elem_ty, depth + 1)?);
            }
            Ok(MetaValue::Array(elem_ty, values))
        }
        META_UINT64 => Ok(MetaValue::U64(r.u64()?)),
        META_INT64 => Ok(MetaValue::I64(r.u64()? as i64)),
        META_FLOAT64 => {
            let b = r.take(8)?;
            Ok(MetaValue::F64(f64::from_le_bytes([
                b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
            ])))
        }
        _ => Err(format!("unsupported GGUF metadata type {ty}")),
    }
}

fn align_up(v: usize, alignment: usize) -> Result<usize> {
    if alignment == 0 {
        return Err("zero GGUF alignment".to_string());
    }
    let bumped = v
        .checked_add(alignment - 1)
        .ok_or_else(|| "GGUF offset overflow".to_string())?;
    Ok(bumped / alignment * alignment)
}

fn value_as_i64(v: &MetaValue) -> Result<i64> {
    match v {
        MetaValue::U8(x) => Ok(*x as i64),
        MetaValue::I8(x) => Ok(*x as i64),
        MetaValue::U16(x) => Ok(*x as i64),
        MetaValue::I16(x) => Ok(*x as i64),
        MetaValue::U32(x) => Ok(*x as i64),
        MetaValue::I32(x) => Ok(*x as i64),
        MetaValue::U64(x) => {
            i64::try_from(*x).map_err(|_| "GGUF integer out of i64 range".to_string())
        }
        MetaValue::I64(x) => Ok(*x),
        _ => Err("expected an integer GGUF metadata value".to_string()),
    }
}

fn value_as_usize(v: &MetaValue) -> Result<usize> {
    usize::try_from(value_as_i64(v)?).map_err(|_| "GGUF integer out of usize range".into())
}

fn value_as_u32(v: &MetaValue) -> Result<u32> {
    u32::try_from(value_as_i64(v)?).map_err(|_| "GGUF integer out of u32 range".into())
}

type MetaMap = HashMap<String, MetaValue>;

fn meta_string(m: &MetaMap, key: &str) -> Result<String> {
    match m.get(key) {
        None => Err(format!("missing GGUF metadata {key}")),
        Some(MetaValue::Str(s)) => Ok(s.clone()),
        Some(_) => Err(format!("GGUF metadata {key} is not a string")),
    }
}

fn meta_usize(m: &MetaMap, key: &str) -> Result<usize> {
    match m.get(key) {
        None => Err(format!("missing GGUF metadata {key}")),
        Some(v) => value_as_usize(v).map_err(|_| format!("GGUF metadata {key} is not a non-negative integer")),
    }
}

fn meta_usize_opt(m: &MetaMap, key: &str, default: usize) -> Result<usize> {
    match m.get(key) {
        None => Ok(default),
        Some(v) => value_as_usize(v).map_err(|_| format!("GGUF metadata {key} is not a non-negative integer")),
    }
}

fn meta_f32_opt(m: &MetaMap, key: &str, default: f32) -> Result<f32> {
    match m.get(key) {
        None => Ok(default),
        Some(MetaValue::F32(x)) => Ok(*x),
        Some(MetaValue::F64(x)) => Ok(*x as f32),
        Some(v) => match value_as_i64(v) {
            Ok(i) => Ok(i as f32),
            Err(_) => Err(format!("GGUF metadata {key} is not a number")),
        },
    }
}

fn bounded(name: &str, v: usize, max: usize) -> Result<usize> {
    if v == 0 || v > max {
        return Err(format!("{name} value {v} out of range 1..={max}"));
    }
    Ok(v)
}

fn product2(
    name: &str,
    a: usize,
    b: usize,
    max: usize,
) -> Result<usize> {
    let v = a
        .checked_mul(b)
        .ok_or_else(|| format!("{name} dimensions overflow"))?;
    bounded(name, v, max)
}

struct TensorInfo {
    name: String,
    dims: Vec<usize>,
    kind: u32,
    offset: u64,
}

/// GGUF aliases in lookup order. Parsing rejects ambiguity. Execution also
/// accepts hand-built models and uses the first available name.
pub(crate) struct Block(pub usize);

impl Block {
    pub(crate) fn name(&self, leaf: &str) -> String {
        format!("blk.{}.{leaf}", self.0)
    }
    pub(crate) fn qkvz(&self) -> [String; 2] {
        [
            self.name("attn_qkv_gate.weight"),
            self.name("attn_qkvz.weight"),
        ]
    }
    pub(crate) fn gate(&self) -> [String; 2] {
        [self.name("attn_gate.weight"), self.name("attn_z.weight")]
    }
    pub(crate) fn ssm_a(&self) -> [String; 2] {
        [self.name("ssm_a"), self.name("ssm_a.weight")]
    }
    pub(crate) fn beta_alpha(&self) -> [String; 2] {
        [
            self.name("ssm_beta_alpha.weight"),
            self.name("ssm_beta_alpha_cat.weight"),
        ]
    }
    pub(crate) fn attn_output(&self) -> [String; 2] {
        [
            self.name("attn_output.weight"),
            self.name("attn_out.weight"),
        ]
    }
    pub(crate) fn post_norm(&self) -> [String; 2] {
        [
            self.name("post_attention_norm.weight"),
            self.name("attn_post_norm.weight"),
        ]
    }
}

fn parse_tokenizer_meta(
    m: &MetaMap,
    vocab: usize,
) -> Result<(Vec<String>, Vec<i32>, Vec<String>, String, Option<u32>)> {
    // When present, the tokenizer must be the qwen35 GPT-2-style BPE.
    if let Some(v) = m.get("tokenizer.ggml.model") {
        match v {
            MetaValue::Str(s) if s == "gpt2" => {}
            MetaValue::Str(s) => {
                return Err(format!("tokenizer.ggml.model is {s:?}, expected \"gpt2\""))
            }
            _ => return Err("tokenizer.ggml.model is not a string".to_string()),
        }
    }
    if let Some(v) = m.get("tokenizer.ggml.pre") {
        match v {
            MetaValue::Str(s) if s == "qwen35" => {}
            MetaValue::Str(s) => {
                return Err(format!("tokenizer.ggml.pre is {s:?}, expected \"qwen35\""))
            }
            _ => return Err("tokenizer.ggml.pre is not a string".to_string()),
        }
    }

    let tokens: Vec<String> = match m.get("tokenizer.ggml.tokens") {
        None => Vec::new(),
        Some(MetaValue::Array(META_STRING, values)) => {
            if values.len() != vocab {
                return Err(format!(
                    "tokenizer.ggml.tokens has {} entries, vocabulary is {vocab}",
                    values.len()
                ));
            }
            let mut out = Vec::new();
            for v in values {
                match v {
                    MetaValue::Str(s) => out.push(s.clone()),
                    _ => return Err("tokenizer.ggml.tokens is not a string array".to_string()),
                }
            }
            out
        }
        Some(_) => return Err("tokenizer.ggml.tokens is not an array".to_string()),
    };
    let has_tokens = m.contains_key("tokenizer.ggml.tokens");

    if let Some(v) = m.get("tokenizer.ggml.scores") {
        match v {
            MetaValue::Array(_, values) => {
                if values.len() != vocab {
                    return Err(format!(
                        "tokenizer.ggml.scores has {} entries, vocabulary is {vocab}",
                        values.len()
                    ));
                }
            }
            _ => return Err("tokenizer.ggml.scores is not an array".to_string()),
        }
    }

    let token_types: Vec<i32> = match m.get("tokenizer.ggml.token_type") {
        None => Vec::new(),
        Some(MetaValue::Array(_, values)) => {
            if !has_tokens {
                return Err("tokenizer.ggml.token_type without tokenizer.ggml.tokens".to_string());
            }
            if values.len() != vocab {
                return Err(format!(
                    "tokenizer.ggml.token_type has {} entries, vocabulary is {vocab}",
                    values.len()
                ));
            }
            let mut out = Vec::new();
            for v in values {
                let raw = value_as_i64(v)
                    .map_err(|_| "tokenizer.ggml.token_type is not an integer array".to_string())?;
                let ty = i32::try_from(raw)
                    .map_err(|_| "tokenizer.ggml.token_type out of i32 range".to_string())?;
                if !(0..=6).contains(&ty) {
                    return Err(format!("invalid tokenizer token_type {ty}"));
                }
                out.push(ty);
            }
            out
        }
        Some(_) => return Err("tokenizer.ggml.token_type is not an array".to_string()),
    };

    let merges: Vec<String> = match m.get("tokenizer.ggml.merges") {
        None => Vec::new(),
        Some(MetaValue::Array(_, values)) => {
            if !has_tokens {
                return Err("tokenizer.ggml.merges without tokenizer.ggml.tokens".to_string());
            }
            let mut out = Vec::new();
            for v in values {
                match v {
                    MetaValue::Str(s) => out.push(s.clone()),
                    _ => return Err("tokenizer.ggml.merges is not a string array".to_string()),
                }
            }
            out
        }
        Some(_) => return Err("tokenizer.ggml.merges is not an array".to_string()),
    };

    let template = match m.get("tokenizer.chat_template") {
        Some(MetaValue::Str(s)) => s.clone(),
        Some(_) => return Err("tokenizer.chat_template is not a string".to_string()),
        None => match m.get("chat_template") {
            Some(MetaValue::Str(s)) => s.clone(),
            Some(_) => return Err("chat_template is not a string".to_string()),
            None => String::new(),
        },
    };

    let eos = match m
        .get("tokenizer.ggml.eos_token_id")
        .or_else(|| m.get("tokenizer.ggml.eos_token"))
    {
        None => None,
        Some(v) => {
            let id = value_as_u32(v)
                .map_err(|_| "tokenizer.ggml.eos_token_id is not a u32".to_string())?;
            if id as usize >= vocab {
                return Err(format!("eos token id {id} outside vocabulary {vocab}"));
            }
            Some(id)
        }
    };

    Ok((tokens, token_types, merges, template, eos))
}

impl Model {
    /// Parse and validate a complete little-endian GGUF v3 file with
    /// `general.architecture == "qwen35"`.
    pub fn parse(data: &[u8]) -> Result<Model> {
        let mut r = Reader::new(data);
        if r.take(4)? != b"GGUF".as_slice() {
            return Err("bad GGUF magic".to_string());
        }
        let version = r.u32()?;
        if version != 3 {
            return Err(format!("unsupported GGUF version {version}"));
        }
        let tensor_count = usize::try_from(r.u64()?)
            .map_err(|_| "GGUF tensor count overflow".to_string())?;
        let kv_count =
            usize::try_from(r.u64()?).map_err(|_| "GGUF metadata count overflow".to_string())?;
        if tensor_count > 65_536 || kv_count > 65_536 || tensor_count > data.len() || kv_count > data.len() {
            return Err("GGUF entry count exceeds file size".to_string());
        }

        let mut metadata: MetaMap = HashMap::new();
        let mut tokenizer_spans: Vec<Range<usize>> = Vec::new();
        for _ in 0..kv_count {
            let start = r.pos;
            let key = r.gguf_string()?;
            if key.is_empty() {
                return Err("empty GGUF metadata key".to_string());
            }
            let value_type = r.u32()?;
            let value = read_meta_value(&mut r, value_type, 0)?;
            let end = r.pos;
            if key.starts_with("tokenizer.") && !key.starts_with("tokenizer.chat_template") {
                tokenizer_spans.push(start..end);
            }
            if metadata.insert(key.clone(), value).is_some() {
                return Err(format!("duplicate GGUF metadata key {key}"));
            }
        }

        let mut raw_tensors: Vec<TensorInfo> = Vec::new();
        for _ in 0..tensor_count {
            let name = r.gguf_string()?;
            if name.is_empty() {
                return Err("empty GGUF tensor name".to_string());
            }
            let n_dims = r.u32()?;
            if n_dims == 0 || n_dims > MAX_RANK_DIMS as u32 {
                return Err(format!("unsupported GGUF rank for tensor {name}"));
            }
            let mut dims = Vec::new();
            for _ in 0..n_dims {
                let dim64 = r.u64()?;
                if dim64 == 0 {
                    return Err(format!("zero GGUF dimension for tensor {name}"));
                }
                let dim = usize::try_from(dim64)
                    .map_err(|_| format!("GGUF dimension overflow for tensor {name}"))?;
                dims.push(dim);
            }
            let kind = r.u32()?;
            let offset = r.u64()?;
            raw_tensors.push(TensorInfo {
                name,
                dims,
                kind,
                offset,
            });
        }

        let alignment = match metadata.get("general.alignment") {
            None => 32usize,
            Some(v) => {
                let a = value_as_usize(v)
                    .map_err(|_| "general.alignment is not an integer".to_string())?;
                if a < 8 || a > 65536 || !a.is_power_of_two() {
                    return Err("invalid GGUF alignment".to_string());
                }
                a
            }
        };
        let data_start = align_up(r.pos, alignment)?;
        if data_start > data.len() {
            return Err("truncated GGUF tensor data".to_string());
        }

        let mut tensors: BTreeMap<String, Tensor> = BTreeMap::new();
        for ti in raw_tensors {
            let rows_bytes = row_bytes(ti.kind, ti.dims[0])
                .map_err(|e| format!("tensor {}: {e}", ti.name))?;
            let mut rest: usize = 1;
            for &d in &ti.dims[1..] {
                rest = rest
                    .checked_mul(d)
                    .ok_or_else(|| format!("GGUF tensor size overflow for {}", ti.name))?;
            }
            let len = rows_bytes
                .checked_mul(rest)
                .ok_or_else(|| format!("GGUF tensor size overflow for {}", ti.name))?;
            let rel = usize::try_from(ti.offset)
                .map_err(|_| format!("GGUF tensor offset overflow for {}", ti.name))?;
            if rel % alignment != 0 {
                return Err(format!("misaligned GGUF tensor {}", ti.name));
            }
            let offset = data_start
                .checked_add(rel)
                .ok_or_else(|| format!("GGUF tensor offset overflow for {}", ti.name))?;
            let end = offset
                .checked_add(len)
                .ok_or_else(|| format!("GGUF tensor size overflow for {}", ti.name))?;
            if end > data.len() {
                return Err(format!("truncated GGUF tensor {}", ti.name));
            }
            let tensor = Tensor {
                dims: ti.dims,
                kind: ti.kind,
                offset,
                len,
            };
            if tensors.insert(ti.name.clone(), tensor).is_some() {
                return Err(format!("duplicate GGUF tensor {}", ti.name));
            }
        }

        // Spans must not overlap, and nothing but alignment padding
        // may follow the last tensor.
        let mut sorted: Vec<&Tensor> = tensors.values().collect();
        sorted.sort_by_key(|t| t.offset);
        for pair in sorted.windows(2) {
            let a = pair[0];
            let b = pair[1];
            if a.offset + a.len > b.offset {
                return Err("overlapping GGUF tensor data".to_string());
            }
        }
        if let Some(last) = sorted.last() {
            let end = last.offset + last.len;
            if data.len() != end && data.len() != align_up(end, alignment)? {
                return Err("trailing data after GGUF tensors".to_string());
            }
        }

        if meta_string(&metadata, "general.architecture")? != "qwen35" {
            return Err("general.architecture is not qwen35".to_string());
        }

        // ---- Hyperparameters -------------------------------------------
        let layers = bounded(
            "qwen35.block_count",
            meta_usize(&metadata, "qwen35.block_count")?,
            MAX_LAYERS,
        )?;
        let embd = bounded(
            "qwen35.embedding_length",
            meta_usize(&metadata, "qwen35.embedding_length")?,
            MAX_EMBD,
        )?;
        let ff = bounded(
            "qwen35.feed_forward_length",
            meta_usize(&metadata, "qwen35.feed_forward_length")?,
            MAX_FF,
        )?;
        let heads = bounded(
            "qwen35.attention.head_count",
            meta_usize(&metadata, "qwen35.attention.head_count")?,
            MAX_HEADS,
        )?;
        let kv_heads = bounded(
            "qwen35.attention.head_count_kv",
            meta_usize(&metadata, "qwen35.attention.head_count_kv")?,
            MAX_HEADS,
        )?;
        if kv_heads > heads || heads % kv_heads != 0 {
            return Err("qwen35 head_count_kv must divide head_count".to_string());
        }
        let head_dim = bounded(
            "qwen35.attention.key_length",
            meta_usize(&metadata, "qwen35.attention.key_length")?,
            MAX_HEAD_DIM,
        )?;
        let value_dim = bounded(
            "qwen35.attention.value_length",
            meta_usize(&metadata, "qwen35.attention.value_length")?,
            MAX_HEAD_DIM,
        )?;
        if head_dim != value_dim || head_dim % 32 != 0 {
            return Err("qwen35 Q8_0 needs equal key/value lengths in 32-value blocks".into());
        }
        let interval = meta_usize_opt(&metadata, "qwen35.full_attention_interval", 4)?;
        if interval == 0 || interval > MAX_INTERVAL {
            return Err(format!("qwen35.full_attention_interval {interval} out of range"));
        }
        let rope_dim = meta_usize_opt(&metadata, "qwen35.rope.dimension_count", head_dim)?;
        if rope_dim == 0 || rope_dim > head_dim || rope_dim % 2 != 0 {
            return Err(format!(
                "qwen35.rope.dimension_count {rope_dim} is not an even value in 2..={head_dim}"
            ));
        }
        let sections: [usize; 4] = match metadata.get("qwen35.rope.dimension_sections") {
            None => [rope_dim / 2, 0, 0, 0],
            Some(MetaValue::Array(_, values)) => {
                if values.len() != 4 {
                    return Err(format!(
                        "qwen35.rope.dimension_sections has {} entries, expected 4",
                        values.len()
                    ));
                }
                let mut s = [0usize; 4];
                for (i, v) in values.iter().enumerate() {
                    s[i] = value_as_usize(v).map_err(|_| {
                        "qwen35.rope.dimension_sections is not an integer array".to_string()
                    })?;
                }
                s
            }
            Some(_) => return Err("qwen35.rope.dimension_sections is not an array".to_string()),
        };
        let section_sum: usize = sections.iter().try_fold(0usize, |acc, &v| {
            acc.checked_add(v).ok_or_else(|| {
                "qwen35.rope.dimension_sections sum overflow".to_string()
            })
        })?;
        if section_sum != rope_dim / 2 {
            return Err(format!(
                "qwen35.rope.dimension_sections sum {section_sum}, expected {}",
                rope_dim / 2
            ));
        }
        let eps = meta_f32_opt(&metadata, "qwen35.attention.layer_norm_rms_epsilon", 1e-6)?;
        if !eps.is_finite() || eps <= 0.0 || eps >= 1.0 {
            return Err(format!("qwen35 rms epsilon {eps} out of range"));
        }
        let freq_base =
            meta_f32_opt(&metadata, "qwen35.rope.freq_base", 10_000_000.0)?;
        if !freq_base.is_finite() || freq_base <= 0.0 {
            return Err(format!("qwen35.rope.freq_base {freq_base} out of range"));
        }
        let context = bounded(
            "qwen35.context_length",
            meta_usize(&metadata, "qwen35.context_length")?,
            MAX_CONTEXT,
        )?;
        let conv = bounded(
            "qwen35.ssm.conv_kernel",
            meta_usize_opt(&metadata, "qwen35.ssm.conv_kernel", 4)?,
            MAX_CONV,
        )?;
        let state = bounded(
            "qwen35.ssm.state_size",
            meta_usize_opt(&metadata, "qwen35.ssm.state_size", 128)?,
            MAX_STATE,
        )?;
        let rank = bounded(
            "qwen35.ssm.time_step_rank",
            meta_usize_opt(&metadata, "qwen35.ssm.time_step_rank", 32)?,
            MAX_RANK,
        )?;
        let groups = bounded(
            "qwen35.ssm.group_count",
            meta_usize_opt(&metadata, "qwen35.ssm.group_count", 16)?,
            MAX_GROUPS,
        )?;
        if rank % groups != 0 { return Err("qwen35 ssm.group_count must divide time_step_rank".into()); }
        let inner_default = rank
            .checked_mul(state)
            .ok_or_else(|| "qwen35 ssm inner size overflow".to_string())?;
        let inner = bounded(
            "qwen35.ssm.inner_size",
            meta_usize_opt(&metadata, "qwen35.ssm.inner_size", inner_default)?,
            MAX_INNER,
        )?;
        if inner != inner_default {
            return Err(format!(
                "qwen35.ssm.inner_size {inner} != time_step_rank * state_size ({inner_default})"
            ));
        }

        // Derived dimensions used by the engines, all overflow- and
        // size-checked before any tensor shape is trusted.
        let q_dim = product2("q_dim", heads, head_dim, MAX_DIM)?;
        let kv_dim = product2("kv_dim", kv_heads, head_dim, MAX_DIM)?;
        let gdn_key_dim = product2("gdn_key_dim", state, groups, MAX_DIM)?;
        let conv_dim = 2usize
            .checked_mul(gdn_key_dim)
            .and_then(|v| v.checked_add(inner))
            .ok_or_else(|| "gdn conv dimension overflow".to_string())?;
        if conv_dim == 0 || conv_dim > MAX_CONV_DIM {
            return Err(format!("gdn conv dimension {conv_dim} out of range"));
        }
        let qgate_dim = 2usize
            .checked_mul(q_dim)
            .ok_or_else(|| "qgate dimension overflow".to_string())?;

        // An explicit recurrent-layer mask, when present, must agree
        // with the interval rule that `Hp::recurrent` implements.
        for key in [
            "qwen35.attention.recurrent_layers",
            "qwen35.attention.recurrent_layer_mask",
        ] {
            if let Some(MetaValue::Array(_, values)) = metadata.get(key) {
                if values.len() != layers {
                    return Err(format!("{key} has {} entries, expected {layers}", values.len()));
                }
                for (j, v) in values.iter().enumerate() {
                    let expected = (j + 1) % interval != 0;
                    match v {
                        MetaValue::Bool(b) if *b == expected => {}
                        _ => {
                            return Err(format!(
                                "{key}[{j}] disagrees with full_attention_interval"
                            ))
                        }
                    }
                }
            } else if metadata.contains_key(key) {
                return Err(format!("{key} is not a boolean array"));
            }
        }

        // Vocabulary comes from the embedding table itself.
        let tok_embd = tensors
            .get("token_embd.weight")
            .ok_or_else(|| "missing tensor token_embd.weight".to_string())?;
        if tok_embd.dims.len() != 2 || tok_embd.dims[0] != embd {
            return Err(format!(
                "tensor token_embd.weight has dims {:?}, expected [{embd}, vocab]",
                tok_embd.dims
            ));
        }
        let vocab = bounded("vocab", tok_embd.dims[1], MAX_VOCAB)?;

        let hp = Hp {
            layers,
            embd,
            ff,
            heads,
            kv_heads,
            head_dim,
            value_dim,
            interval,
            rope_dim,
            conv,
            inner,
            state,
            rank,
            groups,
            vocab,
            context,
            sections,
            eps,
            freq_base,
        };

        let (tokens, token_types, merges, template, eos) =
            parse_tokenizer_meta(&metadata, vocab)?;

        let model = Model {
            hp,
            tensors,
            tokens,
            token_types,
            merges,
            template,
            eos,
            tokenizer_spans,
        };
        model.validate_shapes(q_dim, kv_dim, qgate_dim, conv_dim)?;
        Ok(model)
    }

    pub(crate) fn has_any(&self, names: &[String]) -> bool {
        names.iter().any(|n| self.tensors.contains_key(n))
    }

    pub(crate) fn tensor(&self, names: &[String], role: &str) -> Result<(&str, &Tensor)> {
        names
            .iter()
            .find_map(|n| self.tensors.get_key_value(n))
            .map(|(name, t)| (name.as_str(), t))
            .ok_or_else(|| format!("missing tensor for {role}: {}", names.join(", ")))
    }

    fn expect_dims(&self, name: &str, expected: &[usize]) -> Result<()> {
        let t = self
            .tensors
            .get(name)
            .ok_or_else(|| format!("missing tensor {name}"))?;
        if t.dims != expected {
            return Err(format!(
                "tensor {name} has dims {:?}, expected {expected:?}",
                t.dims
            ));
        }
        Ok(())
    }

    fn expect_one(&self, [a, b]: &[String; 2], expected: &[usize], role: &str) -> Result<()> {
        match (self.tensors.contains_key(a), self.tensors.contains_key(b)) {
            (true, false) => self.expect_dims(a, expected),
            (false, true) => self.expect_dims(b, expected),
            (true, true) => Err(format!("ambiguous tensors for {role}: {a}, {b}")),
            (false, false) => Err(format!("missing tensor for {role} ({a}, {b})")),
        }
    }

    fn validate_shapes(
        &self,
        q_dim: usize,
        kv_dim: usize,
        qgate_dim: usize,
        conv_dim: usize,
    ) -> Result<()> {
        let Hp {
            layers,
            embd,
            ff,
            head_dim,
            state,
            rank,
            conv,
            inner,
            vocab,
            ..
        } = self.hp;
        self.expect_dims("output_norm.weight", &[embd])?;
        if self.tensors.contains_key("output.weight") {
            self.expect_dims("output.weight", &[embd, vocab])?;
        }

        for i in 0..layers {
            let block = Block(i);
            self.expect_dims(&block.name("attn_norm.weight"), &[embd])?;
            self.expect_one(&block.post_norm(), &[embd], "post-attention norm")?;
            self.expect_dims(&block.name("ffn_gate.weight"), &[embd, ff])?;
            self.expect_dims(&block.name("ffn_up.weight"), &[embd, ff])?;
            self.expect_dims(&block.name("ffn_down.weight"), &[ff, embd])?;

            if self.hp.recurrent(i) {
                // GDN: fused (qkv+z, beta+alpha) xor split forms.
                let qkvz_candidates = block.qkvz();
                let gate_candidates = block.gate();
                let qkv = block.name("attn_qkv.weight");
                if self.has_any(&qkvz_candidates) {
                    if self.tensors.contains_key(&qkv) || self.has_any(&gate_candidates) {
                        return Err(format!("layer {i} mixes fused and split GDN qkvz tensors"));
                    }
                    let fused_rows = conv_dim
                        .checked_add(inner)
                        .ok_or_else(|| "gdn fused dimension overflow".to_string())?;
                    self.expect_one(&qkvz_candidates, &[embd, fused_rows], "attn_qkv_gate")?;
                } else {
                    self.expect_dims(&qkv, &[embd, conv_dim])?;
                    self.expect_one(&gate_candidates, &[embd, inner], "attn_gate")?;
                }

                self.expect_dims(&block.name("ssm_conv1d.weight"), &[conv, conv_dim])?;
                self.expect_dims(&block.name("ssm_dt.bias"), &[rank])?;
                self.expect_one(&block.ssm_a(), &[rank], "ssm_a")?;

                let ba_candidates = block.beta_alpha();
                let beta = block.name("ssm_beta.weight");
                let alpha = block.name("ssm_alpha.weight");
                if self.has_any(&ba_candidates) {
                    if self.tensors.contains_key(&beta) || self.tensors.contains_key(&alpha) {
                        return Err(format!(
                            "layer {i} mixes fused and split ssm beta/alpha tensors"
                        ));
                    }
                    let rows = 2usize
                        .checked_mul(rank)
                        .ok_or_else(|| "ssm beta/alpha dimension overflow".to_string())?;
                    self.expect_one(&ba_candidates, &[embd, rows], "ssm_beta_alpha")?;
                } else {
                    self.expect_dims(&beta, &[embd, rank])?;
                    self.expect_dims(&alpha, &[embd, rank])?;
                }
                self.expect_dims(&block.name("ssm_norm.weight"), &[state])?;
                self.expect_dims(&block.name("ssm_out.weight"), &[inner, embd])?;
            } else {
                // Full attention: fused qkv xor split q/k/v (with the
                // gate either fused into attn_q per head or separate).
                let q_name = block.name("attn_q.weight");
                let k_name = block.name("attn_k.weight");
                let v_name = block.name("attn_v.weight");
                let gate_candidates = block.gate();
                let qkv = block.name("attn_qkv.weight");
                let gate_present = self.has_any(&gate_candidates);
                if self.tensors.contains_key(&qkv) {
                    if self.tensors.contains_key(&q_name)
                        || self.tensors.contains_key(&k_name)
                        || self.tensors.contains_key(&v_name)
                        || gate_present
                    {
                        return Err(format!(
                            "layer {i} mixes fused and split attention qkv tensors"
                        ));
                    }
                    let rows = qgate_dim
                        .checked_add(
                            2usize
                                .checked_mul(kv_dim)
                                .ok_or_else(|| "attention kv dimension overflow".to_string())?,
                        )
                        .ok_or_else(|| "attention fused dimension overflow".to_string())?;
                    self.expect_dims(&qkv, &[embd, rows])?;
                } else {
                    let width = if gate_present { q_dim } else { qgate_dim };
                    self.expect_dims(&q_name, &[embd, width])?;
                    if gate_present {
                        self.expect_one(&gate_candidates, &[embd, q_dim], "attn_gate")?;
                    }
                    self.expect_dims(&k_name, &[embd, kv_dim])?;
                    self.expect_dims(&v_name, &[embd, kv_dim])?;
                }
                self.expect_one(&block.attn_output(), &[q_dim, embd], "attn_output")?;
                self.expect_dims(&block.name("attn_q_norm.weight"), &[head_dim])?;
                self.expect_dims(&block.name("attn_k_norm.weight"), &[head_dim])?;
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ops::Range;
    use crate::quant::{row_bytes as quant_row_bytes, GGML_BF16, GGML_F16, GGML_Q4_K, GGML_Q5_K, GGML_Q6_K, GGML_Q8_0};

    #[derive(Clone, Default)]
    struct Opts {
        fused_gdn: bool,
        beta_cat: bool,
        full_fused: bool,
        full_gate_split: bool,
        include_output: bool,
        include_tokenizer: bool,
        breakage: &'static str,
    }

    struct Spec {
        name: String,
        dims: Vec<usize>,
        kind: u32,
    }

    fn spec(name: &str, dims: &[usize], kind: u32) -> Spec {
        Spec {
            name: name.to_string(),
            dims: dims.to_vec(),
            kind,
        }
    }

    fn tensor_bytes(dims: &[usize], kind: u32) -> usize {
        let rest: usize = dims[1..].iter().product();
        match quant_row_bytes(kind, dims[0]) {
            Ok(rb) => rb * rest,
            Err(_) => dims.iter().product::<usize>() * 4,
        }
    }

    fn push_str(out: &mut Vec<u8>, s: &str) {
        out.extend_from_slice(&(s.len() as u64).to_le_bytes());
        out.extend_from_slice(s.as_bytes());
    }

    fn kv_str(out: &mut Vec<u8>, key: &str, val: &str) {
        push_str(out, key);
        out.extend_from_slice(&8u32.to_le_bytes());
        push_str(out, val);
    }

    fn kv_u32(out: &mut Vec<u8>, key: &str, val: u32) {
        push_str(out, key);
        out.extend_from_slice(&4u32.to_le_bytes());
        out.extend_from_slice(&val.to_le_bytes());
    }

    fn kv_f32(out: &mut Vec<u8>, key: &str, val: f32) {
        push_str(out, key);
        out.extend_from_slice(&6u32.to_le_bytes());
        out.extend_from_slice(&val.to_le_bytes());
    }

    fn kv_u32_array(out: &mut Vec<u8>, key: &str, vals: &[u32]) {
        push_str(out, key);
        out.extend_from_slice(&9u32.to_le_bytes());
        out.extend_from_slice(&4u32.to_le_bytes());
        out.extend_from_slice(&(vals.len() as u64).to_le_bytes());
        for v in vals {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }

    fn kv_i32_array(out: &mut Vec<u8>, key: &str, vals: &[i32]) {
        push_str(out, key);
        out.extend_from_slice(&9u32.to_le_bytes());
        out.extend_from_slice(&5u32.to_le_bytes());
        out.extend_from_slice(&(vals.len() as u64).to_le_bytes());
        for v in vals {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }

    fn kv_str_array(out: &mut Vec<u8>, key: &str, vals: &[&str]) {
        push_str(out, key);
        out.extend_from_slice(&9u32.to_le_bytes());
        out.extend_from_slice(&8u32.to_le_bytes());
        out.extend_from_slice(&(vals.len() as u64).to_le_bytes());
        for v in vals {
            push_str(out, v);
        }
    }

    // Tiny model: embd 256, ff 512, 2 layers (0 recurrent, 1 full),
    // heads 2, kv 1, head_dim 32, rope 16, conv 2, state 16, rank 4,
    // groups 2, inner 64, vocab 8, context 64.
    fn build(opts: &Opts) -> Vec<u8> {
        let bad = opts.breakage;
        let mut kv: Vec<u8> = Vec::new();
        kv_str(&mut kv, "general.architecture", "qwen35");
        kv_u32(&mut kv, "general.alignment", 32);
        kv_u32(&mut kv, "qwen35.block_count", 2);
        kv_u32(&mut kv, "qwen35.context_length", 64);
        kv_u32(&mut kv, "qwen35.embedding_length", 256);
        kv_u32(&mut kv, "qwen35.feed_forward_length", 512);
        kv_u32(&mut kv, "qwen35.attention.head_count", 2);
        kv_u32(&mut kv, "qwen35.attention.head_count_kv", 1);
        kv_u32(&mut kv, "qwen35.attention.key_length", 32);
        kv_u32(&mut kv, "qwen35.attention.value_length", 32);
        kv_f32(&mut kv, "qwen35.rope.freq_base", 10_000_000.0);
        kv_u32(&mut kv, "qwen35.rope.dimension_count", 16);
        if bad == "bad_sections" {
            kv_u32_array(&mut kv, "qwen35.rope.dimension_sections", &[4, 2, 1, 2]);
        } else {
            kv_u32_array(&mut kv, "qwen35.rope.dimension_sections", &[4, 2, 1, 1]);
        }
        kv_f32(&mut kv, "qwen35.attention.layer_norm_rms_epsilon", 1e-6);
        kv_u32(&mut kv, "qwen35.full_attention_interval", 2);
        kv_u32(&mut kv, "qwen35.ssm.conv_kernel", 2);
        kv_u32(&mut kv, "qwen35.ssm.state_size", 16);
        kv_u32(&mut kv, "qwen35.ssm.group_count", 2);
        kv_u32(&mut kv, "qwen35.ssm.time_step_rank", 4);
        kv_u32(&mut kv, "qwen35.ssm.inner_size", 64);
        let mut tokenizer_kv_count: u64 = 0;
        if opts.include_tokenizer {
            tokenizer_kv_count = 7;
            let model = if bad == "bad_tokenizer_model" { "llama" } else { "gpt2" };
            let pre = if bad == "bad_pre" { "qwen2" } else { "qwen35" };
            kv_str(&mut kv, "tokenizer.ggml.model", model);
            kv_str(&mut kv, "tokenizer.ggml.pre", pre);
            if bad == "bad_vocab_tokens" {
                kv_str_array(
                    &mut kv,
                    "tokenizer.ggml.tokens",
                    &["<unk>", "a", "b", "c", "d", "e", "f"],
                );
            } else {
                kv_str_array(
                    &mut kv,
                    "tokenizer.ggml.tokens",
                    &["<unk>", "a", "b", "c", "d", "e", "f", "g"],
                );
            }
            kv_i32_array(&mut kv, "tokenizer.ggml.token_type", &[2, 1, 1, 1, 6, 6, 1, 1]);
            kv_str_array(&mut kv, "tokenizer.ggml.merges", &["a b"]);
            kv_u32(&mut kv, "tokenizer.ggml.eos_token_id", 7);
            kv_str(&mut kv, "tokenizer.chat_template", "<|im_start|>test");
        }
        let kv_count = (20 + tokenizer_kv_count) as u64;

        let mut tensors: Vec<Spec> = Vec::new();
        let embd_kind = if bad == "bad_kind" { 99 } else { GGML_F16 };
        tensors.push(spec("token_embd.weight", &[256, 8], embd_kind));
        tensors.push(spec("output_norm.weight", &[256], 0));
        if opts.include_output {
            tensors.push(spec("output.weight", &[256, 8], GGML_BF16));
        }
        // Layer 0: recurrent GDN.
        tensors.push(spec("blk.0.attn_norm.weight", &[256], 0));
        tensors.push(spec("blk.0.post_attention_norm.weight", &[256], 0));
        if opts.fused_gdn || bad == "both_fused_split" {
            tensors.push(spec("blk.0.attn_qkv_gate.weight", &[256, 192], GGML_Q4_K));
        }
        if !opts.fused_gdn || bad == "both_fused_split" {
            tensors.push(spec("blk.0.attn_qkv.weight", &[256, 128], GGML_Q6_K));
            tensors.push(spec("blk.0.attn_gate.weight", &[256, 64], 0));
        }
        tensors.push(spec("blk.0.ssm_conv1d.weight", &[2, 128], 0));
        tensors.push(spec("blk.0.ssm_dt.bias", &[4], 0));
        if bad != "missing_ssm_a" {
            tensors.push(spec("blk.0.ssm_a", &[4], 0));
        }
        if opts.beta_cat {
            tensors.push(spec("blk.0.ssm_beta_alpha_cat.weight", &[256, 8], GGML_Q8_0));
        } else {
            tensors.push(spec("blk.0.ssm_beta.weight", &[256, 4], GGML_Q8_0));
            tensors.push(spec("blk.0.ssm_alpha.weight", &[256, 4], GGML_Q8_0));
        }
        tensors.push(spec("blk.0.ssm_norm.weight", &[16], 0));
        tensors.push(spec("blk.0.ssm_out.weight", &[64, 256], 0));
        tensors.push(spec("blk.0.ffn_gate.weight", &[256, 512], GGML_Q8_0));
        tensors.push(spec("blk.0.ffn_up.weight", &[256, 512], 0));
        if bad == "bad_down" {
            tensors.push(spec("blk.0.ffn_down.weight", &[256, 512], 0));
        } else {
            tensors.push(spec("blk.0.ffn_down.weight", &[512, 256], 0));
        }
        // Layer 1: full attention.
        tensors.push(spec("blk.1.attn_norm.weight", &[256], 0));
        tensors.push(spec("blk.1.post_attention_norm.weight", &[256], 0));
        if opts.full_fused {
            tensors.push(spec("blk.1.attn_qkv.weight", &[256, 192], GGML_Q5_K));
        } else if opts.full_gate_split {
            tensors.push(spec("blk.1.attn_q.weight", &[256, 64], GGML_Q4_K));
            tensors.push(spec("blk.1.attn_gate.weight", &[256, 64], 0));
            tensors.push(spec("blk.1.attn_k.weight", &[256, 32], 0));
            tensors.push(spec("blk.1.attn_v.weight", &[256, 32], 0));
        } else {
            tensors.push(spec("blk.1.attn_q.weight", &[256, 128], GGML_Q4_K));
            tensors.push(spec("blk.1.attn_k.weight", &[256, 32], 0));
            tensors.push(spec("blk.1.attn_v.weight", &[256, 32], 0));
        }
        tensors.push(spec("blk.1.attn_output.weight", &[64, 256], 0));
        tensors.push(spec("blk.1.attn_q_norm.weight", &[32], 0));
        tensors.push(spec("blk.1.attn_k_norm.weight", &[32], 0));
        tensors.push(spec("blk.1.ffn_gate.weight", &[256, 512], 0));
        tensors.push(spec("blk.1.ffn_up.weight", &[256, 512], 0));
        tensors.push(spec("blk.1.ffn_down.weight", &[512, 256], 0));
        if bad == "duplicate_tensor" {
            tensors.push(spec("output_norm.weight", &[256], 0));
        }

        let mut offsets: Vec<u64> = Vec::new();
        let mut cur: u64 = 0;
        for t in &tensors {
            offsets.push(cur);
            cur += tensor_bytes(&t.dims, t.kind) as u64;
            cur = (cur + 31) / 32 * 32;
        }
        if bad == "overlap" && offsets.len() > 1 {
            offsets[1] = offsets[0];
        }

        let mut out: Vec<u8> = Vec::new();
        out.extend_from_slice(b"GGUF");
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&(tensors.len() as u64).to_le_bytes());
        out.extend_from_slice(&kv_count.to_le_bytes());
        out.extend_from_slice(&kv);
        for (t, off) in tensors.iter().zip(offsets.iter()) {
            push_str(&mut out, &t.name);
            out.extend_from_slice(&(t.dims.len() as u32).to_le_bytes());
            for d in &t.dims {
                out.extend_from_slice(&(*d as u64).to_le_bytes());
            }
            out.extend_from_slice(&t.kind.to_le_bytes());
            out.extend_from_slice(&off.to_le_bytes());
        }
        while out.len() % 32 != 0 {
            out.push(0);
        }
        let data_start = out.len();
        for (t, off) in tensors.iter().zip(offsets.iter()) {
            let target = data_start + *off as usize;
            if out.len() < target {
                out.resize(target, 0);
            }
            let n = tensor_bytes(&t.dims, t.kind);
            let start = out.len();
            out.resize(start + n, 0);
            for i in 0..n {
                out[start + i] = ((i * 31 + 7) & 0xFF) as u8;
            }
        }
        out
    }

    fn base_opts() -> Opts {
        Opts {
            include_output: true,
            include_tokenizer: true,
            ..Default::default()
        }
    }

    fn span_keys(data: &[u8], spans: &[Range<usize>]) -> Vec<String> {
        spans
            .iter()
            .map(|s| {
                let raw = &data[s.clone()];
                let len = u64::from_le_bytes(raw[0..8].try_into().unwrap()) as usize;
                String::from_utf8(raw[8..8 + len].to_vec()).unwrap()
            })
            .collect()
    }

    #[test]
    fn parses_tiny_split_model_with_tokenizer_spans() {
        let data = build(&base_opts());
        let m = Model::parse(&data).unwrap();
        assert_eq!(m.hp.layers, 2);
        assert_eq!(m.hp.embd, 256);
        assert_eq!(m.hp.ff, 512);
        assert_eq!(m.hp.heads, 2);
        assert_eq!(m.hp.kv_heads, 1);
        assert_eq!(m.hp.head_dim, 32);
        assert_eq!(m.hp.value_dim, 32);
        assert_eq!(m.hp.interval, 2);
        assert_eq!(m.hp.rope_dim, 16);
        assert_eq!(m.hp.sections, [4, 2, 1, 1]);
        assert_eq!(m.hp.conv, 2);
        assert_eq!(m.hp.inner, 64);
        assert_eq!(m.hp.state, 16);
        assert_eq!(m.hp.rank, 4);
        assert_eq!(m.hp.groups, 2);
        assert_eq!(m.hp.vocab, 8);
        assert_eq!(m.hp.context, 64);
        assert!(m.hp.eps > 0.0 && m.hp.eps < 0.001);
        assert_eq!(m.hp.freq_base, 10_000_000.0);
        assert!(m.hp.recurrent(0));
        assert!(!m.hp.recurrent(1));
        assert!(!m.hp.recurrent(2)); // at/beyond trunk layers

        assert_eq!(m.tokens.len(), 8);
        assert_eq!(m.token_types, vec![2, 1, 1, 1, 6, 6, 1, 1]);
        assert_eq!(m.merges, vec!["a b".to_string()]);
        assert_eq!(m.template, "<|im_start|>test");
        assert_eq!(m.eos, Some(7));

        let keys = span_keys(&data, &m.tokenizer_spans);
        assert_eq!(
            keys,
            vec![
                "tokenizer.ggml.model",
                "tokenizer.ggml.pre",
                "tokenizer.ggml.tokens",
                "tokenizer.ggml.token_type",
                "tokenizer.ggml.merges",
                "tokenizer.ggml.eos_token_id",
            ]
        );
        for s in &m.tokenizer_spans {
            assert!(s.start < s.end && s.end <= data.len());
        }

        let embd = m.tensors.get("token_embd.weight").unwrap();
        assert_eq!(embd.dims, vec![256, 8]);
        assert_eq!(embd.kind, GGML_F16);
        assert_eq!(embd.len, 256 * 8 * 2);
        assert!(embd.offset + embd.len <= data.len());
        assert!(m.tensors.contains_key("blk.0.ssm_beta.weight"));
        assert!(!m.tensors.contains_key("blk.0.attn_qkv_gate.weight"));
        assert_eq!(
            m.tensors.get("blk.1.attn_q.weight").unwrap().dims,
            vec![256, 128]
        );
        assert_eq!(
            m.tensors.get("blk.0.ssm_a").unwrap().dims,
            vec![4]
        );
    }

    #[test]
    fn parses_fused_and_gate_split_forms() {
        let mut o = base_opts();
        o.fused_gdn = true;
        o.beta_cat = true;
        o.full_fused = true;
        let data = build(&o);
        let m = Model::parse(&data).unwrap();
        assert_eq!(
            m.tensors.get("blk.0.attn_qkv_gate.weight").unwrap().dims,
            vec![256, 192]
        );
        assert_eq!(
            m.tensors.get("blk.0.ssm_beta_alpha_cat.weight").unwrap().dims,
            vec![256, 8]
        );
        assert_eq!(
            m.tensors.get("blk.1.attn_qkv.weight").unwrap().dims,
            vec![256, 192]
        );
        assert!(!m.tensors.contains_key("blk.1.attn_q.weight"));

        let mut o = base_opts();
        o.full_gate_split = true;
        let m = Model::parse(&build(&o)).unwrap();
        assert_eq!(
            m.tensors.get("blk.1.attn_q.weight").unwrap().dims,
            vec![256, 64]
        );
        assert_eq!(
            m.tensors.get("blk.1.attn_gate.weight").unwrap().dims,
            vec![256, 64]
        );
    }

    #[test]
    fn parses_without_tokenizer_or_output() {
        let mut o = base_opts();
        o.include_tokenizer = false;
        o.include_output = false;
        let m = Model::parse(&build(&o)).unwrap();
        assert!(m.tokens.is_empty());
        assert!(m.token_types.is_empty());
        assert!(m.merges.is_empty());
        assert!(m.template.is_empty());
        assert_eq!(m.eos, None);
        assert!(m.tokenizer_spans.is_empty());
        assert!(!m.tensors.contains_key("output.weight"));
    }

    #[test]
    fn rejects_broken_models() {
        for case in [
            "bad_down",
            "missing_ssm_a",
            "both_fused_split",
            "bad_kind",
            "duplicate_tensor",
            "overlap",
            "bad_sections",
            "bad_tokenizer_model",
            "bad_pre",
            "bad_vocab_tokens",
        ] {
            let mut o = base_opts();
            o.breakage = case;
            let data = build(&o);
            assert!(Model::parse(&data).is_err(), "case {case} must fail");
        }
        let data = build(&base_opts());
        assert!(Model::parse(&data[..data.len() - 1]).is_err()); // truncated
        let mut bad_magic = data.clone();
        bad_magic[0] = b'X';
        assert!(Model::parse(&bad_magic).is_err());
        let mut bad_version = data;
        bad_version[4..8].copy_from_slice(&2u32.to_le_bytes());
        assert!(Model::parse(&bad_version).is_err());
    }

    #[test]
    fn recurrent_interval_edges() {
        let m = Model::parse(&build(&base_opts())).unwrap();
        let mut hp = m.hp.clone();
        hp.interval = 1;
        assert!(!hp.recurrent(0) && !hp.recurrent(1));
        hp.interval = 4;
        assert!(hp.recurrent(0) && hp.recurrent(1));
        hp.interval = 0; // defensive: never divides by zero
        assert!(!hp.recurrent(0));
    }
}
