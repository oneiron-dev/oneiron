//! Pure-Rust GGUF v3 keepsake reader, strict character tokenizer and
//! F32 Llama CPU forward pass.
//!
//! GGUF dimension order is the one written by `gguf.GGUFWriter.add_tensor`:
//! a logical matrix stored row-major as `[out, in]` has GGUF dimensions
//! `[in, out]` (`ne[0] = in`, `ne[1] = out`) and its F32 data stays in
//! `[out][in]` row-major order. One-dimensional tensors are unchanged.
//!
//! The tokenizer is the keepsake character table, not general SentencePiece:
//! one Unicode scalar per NORMAL token, a literal U+2581 reserved for the
//! space mapping, no special-token parsing and no byte fallback on encode.

use neon_decode_keepsake_math::{
    add_assign, apply_rope, rms_norm,
    simd::{scaled_softmax, swiglu_mul, weighted_row_sum, PackedRows},
};
use std::collections::{HashMap, HashSet};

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

const TOKEN_NORMAL: u8 = 1;
const TOKEN_UNKNOWN: u8 = 2;
const TOKEN_CONTROL: u8 = 3;
const TOKEN_USER_DEFINED: u8 = 4;
const TOKEN_UNUSED: u8 = 5;
const TOKEN_BYTE: u8 = 6;

/// Prompt tokens that go through the layers together. Large enough to reuse
/// the weights in the caches, small enough to answer a cancel promptly.
pub const PROMPT_BLOCK: usize = 32;

const GGML_F32: u32 = 0;
const SPACE_MARKER: char = '\u{2581}';

/// A parsed keepsake model. Tensor data is owned by the model: parsing an
/// in-memory copy never retains a borrow of the caller's byte slice.
pub struct Model {
    pub context: usize,
    pub eos: u32,
    vocab_size: usize,
    d_model: usize,
    d_ff: usize,
    n_head: usize,
    n_kv_head: usize,
    head_dim: usize,
    rope_dim: usize,
    /// `freq_base^(2j/rope_dim)`: position divided by this is the angle.
    rope_divisors: Vec<f64>,
    eps: f32,
    kv_dim: usize,
    attn_scale: f32,
    token_embd: Vec<f32>,
    output_norm: Vec<f32>,
    output: PackedRows,
    layers: Vec<Layer>,
    tokenizer: Tokenizer,
}

struct Layer {
    attn_norm: Vec<f32>,
    attn_q: PackedRows,
    attn_k: PackedRows,
    attn_v: PackedRows,
    attn_output: PackedRows,
    ffn_norm: Vec<f32>,
    ffn_gate: PackedRows,
    ffn_up: PackedRows,
    ffn_down: PackedRows,
}

struct Tokenizer {
    pieces: Vec<String>,
    types: Vec<u8>,
    bos: u32,
    eos: u32,
    space_id: Option<u32>,
    newline_id: Option<u32>,
    char_ids: HashMap<char, u32>,
}

/// Incremental CPU decoder. Each successful `step` consumes one token at
/// the current position, appends its K/V rows, and leaves the logits that
/// predict the next token in the returned slice.
pub struct Decoder<'a> {
    model: &'a Model,
    caches: Vec<LayerCache>,
    pos: usize,
    logits: Vec<f32>,
    scratch: Scratch,
}

/// One entry per K/V head. K rows are packed so that several positions are
/// scored at once; V rows are contiguous.
struct LayerCache {
    k: Vec<PackedRows>,
    v: Vec<Vec<f32>>,
}

/// Buffers for up to [`PROMPT_BLOCK`] tokens, one row a token.
#[derive(Default)]
struct Scratch {
    x: Vec<f32>,
    normed: Vec<f32>,
    q: Vec<f32>,
    k: Vec<f32>,
    v: Vec<f32>,
    attn: Vec<f32>,
    proj: Vec<f32>,
    gate: Vec<f32>,
    up: Vec<f32>,
    exp: Vec<f32>,
    scores: Vec<f32>,
    cos: Vec<f32>,
    sin: Vec<f32>,
}

impl Model {
    /// Parse and validate a complete little-endian GGUF v3 keepsake file.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let mut reader = Reader::new(bytes);
        if reader.take(4)? != b"GGUF".as_slice() {
            return Err("bad GGUF magic".to_string());
        }
        let version = reader.u32()?;
        if version != 3 {
            return Err(format!("unsupported GGUF version {version}"));
        }
        let tensor_count = usize::try_from(reader.u64()?)
            .map_err(|_| "GGUF tensor count overflow".to_string())?;
        let kv_count = usize::try_from(reader.u64()?)
            .map_err(|_| "GGUF metadata count overflow".to_string())?;

        let mut metadata: HashMap<String, MetaValue> = HashMap::new();
        for _ in 0..kv_count {
            let key = reader.gguf_string()?;
            if key.is_empty() {
                return Err("empty GGUF metadata key".to_string());
            }
            let value_type = reader.u32()?;
            let value = read_meta_value(&mut reader, value_type)?;
            if metadata.insert(key.clone(), value).is_some() {
                return Err(format!("duplicate GGUF metadata key {key}"));
            }
        }

        let mut tensors: Vec<TensorInfo> = Vec::new();
        for _ in 0..tensor_count {
            let name = reader.gguf_string()?;
            if name.is_empty() {
                return Err("empty GGUF tensor name".to_string());
            }
            let n_dims = reader.u32()?;
            if n_dims == 0 || n_dims > 4 {
                return Err(format!("unsupported GGUF rank for tensor {name}"));
            }
            let mut dims = Vec::with_capacity(n_dims as usize);
            for _ in 0..n_dims {
                // GGUF v3 stores each tensor dimension as u64.
                let dim64 = reader.u64()?;
                if dim64 == 0 {
                    return Err(format!("zero GGUF dimension for tensor {name}"));
                }
                let dim = usize::try_from(dim64)
                    .map_err(|_| format!("GGUF dimension overflow for tensor {name}"))?;
                dims.push(dim);
            }
            let ty = reader.u32()?;
            let offset = reader.u64()?;
            tensors.push(TensorInfo {
                name,
                dims,
                ty,
                offset,
                byte_start: 0,
                byte_len: 0,
            });
        }

        let alignment = match metadata.get("general.alignment") {
            None => 32usize,
            Some(_) => {
                let value = meta_usize(&metadata, "general.alignment")?;
                if value < 8 || !value.is_power_of_two() {
                    return Err("invalid GGUF alignment".to_string());
                }
                value
            }
        };
        let data_start = align_up(reader.pos, alignment)?;
        if data_start > bytes.len() {
            return Err("truncated GGUF tensor data".to_string());
        }

        for tensor in &mut tensors {
            if tensor.ty != GGML_F32 {
                return Err(format!("non-F32 GGUF tensor {}", tensor.name));
            }
            let mut numel = 1usize;
            for &dim in &tensor.dims {
                numel = numel
                    .checked_mul(dim)
                    .ok_or_else(|| format!("GGUF tensor size overflow for {}", tensor.name))?;
            }
            tensor.byte_len = numel
                .checked_mul(4)
                .ok_or_else(|| format!("GGUF tensor size overflow for {}", tensor.name))?;
            let rel = usize::try_from(tensor.offset)
                .map_err(|_| format!("GGUF tensor offset overflow for {}", tensor.name))?;
            if rel % alignment != 0 {
                return Err("misaligned GGUF tensor".into());
            }
            tensor.byte_start = data_start
                .checked_add(rel)
                .ok_or_else(|| format!("GGUF tensor offset overflow for {}", tensor.name))?;
            let end = tensor
                .byte_start
                .checked_add(tensor.byte_len)
                .ok_or_else(|| format!("GGUF tensor size overflow for {}", tensor.name))?;
            if end > bytes.len() {
                return Err(format!("truncated GGUF tensor {}", tensor.name));
            }
        }

        let mut by_name: HashMap<&str, &TensorInfo> = HashMap::new();
        for tensor in &tensors {
            if by_name.insert(tensor.name.as_str(), tensor).is_some() {
                return Err(format!("duplicate GGUF tensor {}", tensor.name));
            }
        }
        let mut order: Vec<usize> = (0..tensors.len()).collect();
        order.sort_by_key(|&i| tensors[i].byte_start);
        for pair in order.windows(2) {
            let a = &tensors[pair[0]];
            let b = &tensors[pair[1]];
            if a.byte_start + a.byte_len > b.byte_start {
                return Err("overlapping GGUF tensor data".to_string());
            }
        }

        if let Some(&last) = order.last() {
            let end = tensors[last].byte_start + tensors[last].byte_len;
            if bytes.len() != end && bytes.len() != align_up(end, alignment)? {
                return Err("trailing data after GGUF tensors".into());
            }
        }

        // Required general / llama metadata.
        if meta_string(&metadata, "general.architecture")? != "llama" {
            return Err("general.architecture is not llama".to_string());
        }
        if meta_u64(&metadata, "general.file_type")? != 0 {
            return Err("general.file_type is not 0 (F32)".to_string());
        }
        if metadata.contains_key("split.count") && meta_u64(&metadata, "split.count")? != 1 {
            return Err("split GGUF is not a keepsake".into());
        }
        if metadata.contains_key("llama.rope.scaling.type")
            && meta_string(&metadata, "llama.rope.scaling.type")? != "none" {
            return Err("scaled RoPE is not supported".into());
        }
        for key in ["llama.attention.logit_softcapping", "llama.final_logit_softcapping",
                    "llama.attention.sliding_window"] {
            if metadata.contains_key(key) && meta_f64(&metadata, key)? != 0.0 {
                return Err(format!("unsupported llama option {key}"));
            }
        }
        let context = meta_usize(&metadata, "llama.context_length")?;
        let d_model = meta_usize(&metadata, "llama.embedding_length")?;
        let d_ff = meta_usize(&metadata, "llama.feed_forward_length")?;
        let block_count = meta_usize(&metadata, "llama.block_count")?;
        let n_head = meta_usize(&metadata, "llama.attention.head_count")?;
        let n_kv_head = meta_usize(&metadata, "llama.attention.head_count_kv")?;
        let rope_dim = meta_usize(&metadata, "llama.rope.dimension_count")?;
        let freq_base = meta_f64(&metadata, "llama.rope.freq_base")?;
        let eps64 = meta_f64(&metadata, "llama.attention.layer_norm_rms_epsilon")?;

        if context == 0 {
            return Err("llama.context_length is zero".to_string());
        }
        if d_model == 0 || d_ff == 0 || block_count == 0 {
            return Err("zero llama dimension or layer count".to_string());
        }
        if n_head == 0 || n_kv_head == 0 || n_head % n_kv_head != 0 {
            return Err("llama head counts do not form MHA/GQA".to_string());
        }
        if d_model % n_head != 0 {
            return Err("llama.embedding_length is not divisible by head_count".to_string());
        }
        let head_dim = d_model / n_head;
        if head_dim == 0 || rope_dim == 0 || rope_dim % 2 != 0 || rope_dim != head_dim {
            return Err("llama.rope.dimension_count is not the full head dimension".to_string());
        }
        if !freq_base.is_finite() || freq_base <= 0.0 {
            return Err("invalid llama.rope.freq_base".to_string());
        }
        if !eps64.is_finite() || eps64 <= 0.0 {
            return Err("invalid llama.attention.layer_norm_rms_epsilon".to_string());
        }
        let eps = eps64 as f32;
        if !eps.is_finite() || eps <= 0.0 {
            return Err("llama RMS epsilon is not representable in F32".to_string());
        }
        let kv_dim = n_kv_head
            .checked_mul(head_dim)
            .ok_or_else(|| "head dimension overflow".to_string())?;
        let q_dim = n_head
            .checked_mul(head_dim)
            .ok_or_else(|| "head dimension overflow".to_string())?;
        let attn_scale = 1.0 / (head_dim as f32).sqrt();
        let rope_divisors = (0..rope_dim / 2)
            .map(|j| freq_base.powf((2 * j) as f64 / rope_dim as f64))
            .collect();

        let tokenizer = parse_tokenizer(&metadata)?;
        let vocab_size = tokenizer.pieces.len();

        for (key, expected) in [("llama.vocab_size", vocab_size),
                               ("llama.attention.key_length", head_dim),
                               ("llama.attention.value_length", head_dim)] {
            if metadata.contains_key(key) && meta_usize(&metadata,key)? != expected {
                return Err(format!("inconsistent {key}"));
            }
        }

        let expected_tensors = 3usize
            .checked_add(
                block_count
                    .checked_mul(9)
                    .ok_or_else(|| "llama.block_count overflow".to_string())?,
            )
            .ok_or_else(|| "llama.block_count overflow".to_string())?;
        if tensors.len() != expected_tensors {
            return Err(format!(
                "expected {expected_tensors} GGUF tensors, found {}",
                tensors.len()
            ));
        }

        let token_embd_info = find_tensor(&by_name, "token_embd.weight")?;
        expect_2d(token_embd_info, d_model, vocab_size)?;
        let output_info = find_tensor(&by_name, "output.weight")?;
        expect_2d(output_info, d_model, vocab_size)?;
        let output_norm_info = find_tensor(&by_name, "output_norm.weight")?;
        expect_1d(output_norm_info, d_model)?;

        let token_embd = tensor_f32(bytes, token_embd_info)?;
        let packed = |info: &TensorInfo| PackedRows::from_rows(&tensor_f32(bytes, info)?, info.dims[0]);
        let output = packed(output_info)?;
        let output_norm = tensor_f32(bytes, output_norm_info)?;

        let mut layers = Vec::with_capacity(block_count);
        for i in 0..block_count {
            let prefix = format!("blk.{i}");
            let attn_norm_info = find_tensor(&by_name, &format!("{prefix}.attn_norm.weight"))?;
            expect_1d(attn_norm_info, d_model)?;
            let ffn_norm_info = find_tensor(&by_name, &format!("{prefix}.ffn_norm.weight"))?;
            expect_1d(ffn_norm_info, d_model)?;
            let q_info = find_tensor(&by_name, &format!("{prefix}.attn_q.weight"))?;
            expect_2d(q_info, d_model, q_dim)?;
            let k_info = find_tensor(&by_name, &format!("{prefix}.attn_k.weight"))?;
            expect_2d(k_info, d_model, kv_dim)?;
            let v_info = find_tensor(&by_name, &format!("{prefix}.attn_v.weight"))?;
            expect_2d(v_info, d_model, kv_dim)?;
            let o_info = find_tensor(&by_name, &format!("{prefix}.attn_output.weight"))?;
            expect_2d(o_info, q_dim, d_model)?;
            let gate_info = find_tensor(&by_name, &format!("{prefix}.ffn_gate.weight"))?;
            expect_2d(gate_info, d_model, d_ff)?;
            let up_info = find_tensor(&by_name, &format!("{prefix}.ffn_up.weight"))?;
            expect_2d(up_info, d_model, d_ff)?;
            let down_info = find_tensor(&by_name, &format!("{prefix}.ffn_down.weight"))?;
            expect_2d(down_info, d_ff, d_model)?;

            layers.push(Layer {
                attn_norm: tensor_f32(bytes, attn_norm_info)?,
                attn_q: packed(q_info)?,
                attn_k: packed(k_info)?,
                attn_v: packed(v_info)?,
                attn_output: packed(o_info)?,
                ffn_norm: tensor_f32(bytes, ffn_norm_info)?,
                ffn_gate: packed(gate_info)?,
                ffn_up: packed(up_info)?,
                ffn_down: packed(down_info)?,
            });
        }

        let eos = tokenizer.eos;
        Ok(Self {
            context,
            eos,
            vocab_size,
            d_model,
            d_ff,
            n_head,
            n_kv_head,
            head_dim,
            rope_dim,
            rope_divisors,
            eps,
            kv_dim,
            attn_scale,
            token_embd,
            output_norm,
            output,
            layers,
            tokenizer,
        })
    }

    /// Encode exactly as the keepsake character table prescribes: one BOS,
    /// no EOS, no special-token parsing, and refusal (never replacement)
    /// for a literal U+2581 or any character outside the table.
    pub fn encode(&self, text: &str) -> Result<Vec<u32>, String> {
        self.tokenizer.encode(text)
    }

    /// Decode one output string per input id, including empty strings for
    /// suppressed tokens and for BYTE tokens whose UTF-8 sequence is still
    /// pending. Invalid or incomplete byte sequences are refused.
    pub fn decode(&self, ids: &[u32]) -> Result<Vec<String>, String> {
        self.tokenizer.decode(ids, self.eos)
    }

    pub fn decoder(&self) -> Decoder<'_> {
        Decoder::new(self)
    }

    pub fn vocab_size(&self) -> usize {
        self.vocab_size
    }

    /// The tokenizer's piece and GGUF token type of `id` (1 NORMAL to 6 BYTE), for the exact memory's table
    /// of token bytes. `None` outside the vocabulary.
    pub fn token_piece(&self, id: u32) -> Option<(&str, u8)> {
        let i = usize::try_from(id).ok()?;
        Some((self.tokenizer.pieces.get(i)?.as_str(), *self.tokenizer.types.get(i)?))
    }
}

impl Tokenizer {
    fn encode(&self, text: &str) -> Result<Vec<u32>, String> {
        let mut ids = Vec::with_capacity(text.len() + 1);
        ids.push(self.bos);
        for ch in text.chars() {
            let id = if ch == SPACE_MARKER {
                return Err("invalid_input".to_string());
            } else if ch == ' ' {
                match self.space_id {
                    Some(id) => id,
                    None => return Err("invalid_input".to_string()),
                }
            } else if ch == '\n' {
                match self.newline_id {
                    Some(id) => id,
                    None => return Err("invalid_input".to_string()),
                }
            } else {
                match self.char_ids.get(&ch) {
                    Some(&id) => id,
                    None => return Err("invalid_input".to_string()),
                }
            };
            ids.push(id);
        }
        Ok(ids)
    }

    fn decode(&self, ids: &[u32], eos: u32) -> Result<Vec<String>, String> {
        let mut out: Vec<String> = Vec::with_capacity(ids.len());
        let mut pending: Vec<u8> = Vec::new();
        for &id in ids {
            let idx = usize::try_from(id).map_err(|_| "invalid_input".to_string())?;
            let piece = self
                .pieces
                .get(idx)
                .ok_or_else(|| "invalid_input".to_string())?;
            let ty = self.types[idx];
            if id == eos
                || id == self.bos
                || matches!(
                    ty,
                    TOKEN_UNKNOWN | TOKEN_CONTROL | TOKEN_USER_DEFINED | TOKEN_UNUSED
                )
            {
                out.push(String::new());
            } else if ty == TOKEN_BYTE {
                let byte = parse_byte_piece(piece)
                    .ok_or_else(|| "invalid_input".to_string())?;
                pending.push(byte);
                match std::str::from_utf8(&pending) {
                    Ok(s) => {
                        out.push(s.to_string());
                        pending.clear();
                    }
                    // We flush after each completed scalar, so an incomplete
                    // pending sequence never has an earlier valid prefix.
                    Err(e) if e.error_len().is_none() => out.push(String::new()),
                    Err(_) => return Err("invalid_input".to_string()),
                }
            } else if ty == TOKEN_NORMAL {
                if !pending.is_empty() {
                    return Err("invalid_input".to_string());
                }
                if piece.as_str() == "\u{2581}" {
                    out.push(" ".to_string());
                } else {
                    out.push(piece.clone());
                }
            } else {
                return Err("invalid_input".to_string());
            }
        }
        if !pending.is_empty() {
            return Err("invalid_input".to_string());
        }
        Ok(out)
    }
}

fn parse_tokenizer(metadata: &HashMap<String, MetaValue>) -> Result<Tokenizer, String> {
    if meta_string(metadata, "tokenizer.ggml.model")? != "llama" {
        return Err("tokenizer.ggml.model is not llama".to_string());
    }
    if !meta_bool(metadata, "tokenizer.ggml.add_bos_token")? {
        return Err("tokenizer.ggml.add_bos_token is not true".to_string());
    }
    if meta_bool(metadata, "tokenizer.ggml.add_eos_token")? {
        return Err("tokenizer.ggml.add_eos_token is not false".to_string());
    }
    if meta_bool(metadata, "tokenizer.ggml.add_space_prefix")? {
        return Err("tokenizer.ggml.add_space_prefix is not false".to_string());
    }
    if meta_bool(metadata, "tokenizer.ggml.remove_extra_whitespaces")? {
        return Err("tokenizer.ggml.remove_extra_whitespaces is not false".to_string());
    }

    let (tokens_ty, token_values) = meta_array(metadata, "tokenizer.ggml.tokens")?;
    if tokens_ty != META_STRING {
        return Err("tokenizer.ggml.tokens is not a string array".to_string());
    }
    let mut pieces: Vec<String> = Vec::new();
    for value in token_values {
        match value {
            MetaValue::Str(s) => pieces.push(s.clone()),
            _ => return Err("tokenizer.ggml.tokens is not a string array".to_string()),
        }
    }
    if pieces.is_empty() {
        return Err("tokenizer.ggml.tokens is empty".to_string());
    }
    let vocab_size = pieces.len();

    let (score_ty, score_values) = meta_array(metadata, "tokenizer.ggml.scores")?;
    if score_ty != META_FLOAT32 { return Err("expected F32 tokenizer scores".into()); }
    if score_values.len() != vocab_size {
        return Err("tokenizer.ggml.scores length does not match tokens".to_string());
    }
    for value in score_values {
        let score = value_as_f64(value)?;
        if score != 0.0 {
            return Err("nonzero character tokenizer score".to_string());
        }
    }

    let (_, type_values) = meta_array(metadata, "tokenizer.ggml.token_type")?;
    if type_values.len() != vocab_size {
        return Err("tokenizer.ggml.token_type length does not match tokens".to_string());
    }
    let mut types: Vec<u8> = Vec::with_capacity(vocab_size);
    for value in type_values {
        let raw = value_as_u64(value)?;
        let ty = u8::try_from(raw)
            .map_err(|_| "invalid tokenizer token_type".to_string())?;
        if !(TOKEN_NORMAL..=TOKEN_BYTE).contains(&ty) {
            return Err("invalid tokenizer token_type".to_string());
        }
        types.push(ty);
    }

    let unknown_id = token_id(metadata, "tokenizer.ggml.unknown_token_id", vocab_size)?;
    let bos = token_id(metadata, "tokenizer.ggml.bos_token_id", vocab_size)?;
    let eos = token_id(metadata, "tokenizer.ggml.eos_token_id", vocab_size)?;
    if unknown_id == bos || unknown_id == eos || bos == eos {
        return Err("tokenizer special token ids are not distinct".to_string());
    }
    if types[unknown_id as usize] != TOKEN_UNKNOWN {
        return Err("unknown_token_id does not name an UNKNOWN token".to_string());
    }
    if types[bos as usize] != TOKEN_CONTROL || types[eos as usize] != TOKEN_CONTROL {
        return Err("BOS/EOS token ids do not name CONTROL tokens".to_string());
    }

    let mut seen: HashSet<&str> = HashSet::new();
    let mut char_ids: HashMap<char, u32> = HashMap::new();
    let mut space_id: Option<u32> = None;
    let mut newline_normal_id: Option<u32> = None;
    let mut byte_ids: [Option<u32>; 256] = [None; 256];

    for (idx, piece) in pieces.iter().enumerate() {
        if piece.is_empty() {
            return Err("empty tokenizer piece".to_string());
        }
        if !seen.insert(piece.as_str()) {
            return Err("duplicate tokenizer piece".to_string());
        }
        let id = u32::try_from(idx).map_err(|_| "token id overflow".to_string())?;
        match types[idx] {
            TOKEN_BYTE => {
                let byte = parse_byte_piece(piece)
                    .ok_or_else(|| "malformed BYTE tokenizer piece".to_string())?;
                byte_ids[byte as usize] = Some(id);
            }
            TOKEN_NORMAL => {
                let mut chars = piece.chars();
                let ch = chars.next().unwrap_or('\0');
                if chars.next().is_some() {
                    return Err("NORMAL tokenizer piece is not one scalar".to_string());
                }
                if ch == SPACE_MARKER {
                    space_id = Some(id);
                } else if ch == '\n' {
                    newline_normal_id = Some(id);
                } else if ch == ' ' {
                    return Err("literal space instead of SPM marker".into());
                } else {
                    char_ids.insert(ch, id);
                }
            }
            _ => {}
        }
    }

    Ok(Tokenizer {
        pieces,
        types,
        bos,
        eos,
        space_id,
        newline_id: newline_normal_id.or(byte_ids[b'\n' as usize]),
        char_ids,
    })
}

fn token_id(
    metadata: &HashMap<String, MetaValue>,
    key: &str,
    vocab_size: usize,
) -> Result<u32, String> {
    let raw = meta_u64(metadata, key)?;
    let id = u32::try_from(raw).map_err(|_| format!("{key} overflows u32"))?;
    if (id as usize) >= vocab_size {
        return Err(format!("{key} is outside the vocabulary"));
    }
    Ok(id)
}

fn parse_byte_piece(piece: &str) -> Option<u8> {
    let bytes = piece.as_bytes();
    if bytes.len() != 6 || bytes[0] != b'<' || bytes[1] != b'0' || bytes[2] != b'x' || bytes[5] != b'>' {
        return None;
    }
    let hi = hex_upper_value(bytes[3])?;
    let lo = hex_upper_value(bytes[4])?;
    Some((hi << 4) | lo)
}

fn hex_upper_value(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

impl<'a> Decoder<'a> {
    fn new(model: &'a Model) -> Self {
        let caches = (0..model.layers.len())
            .map(|_| LayerCache {
                k: (0..model.n_kv_head).map(|_| PackedRows::new(model.head_dim)).collect(),
                v: vec![Vec::new(); model.n_kv_head],
            })
            .collect();
        Self {
            model,
            caches,
            pos: 0,
            logits: vec![0.0; model.vocab_size],
            scratch: Scratch::default(),
        }
    }

    /// Feed one token and return the logits for the next token.
    pub fn step(&mut self, id: u32) -> Result<&[f32], String> {
        self.check(&[id])?;
        self.forward(&[id], true)?;
        Ok(&self.logits)
    }

    /// Feed prompt tokens whose next-token logits nobody reads. The state
    /// afterwards is bit-identical to one [`Self::step`] per token.
    pub fn feed(&mut self, ids: &[u32]) -> Result<(), String> {
        self.check(ids)?;
        for block in ids.chunks(PROMPT_BLOCK) {
            self.forward(block, false)?;
        }
        Ok(())
    }

    fn check(&self, ids: &[u32]) -> Result<(), String> {
        if ids.iter().any(|&id| (id as usize) >= self.model.vocab_size) {
            return Err("token id out of range".to_string());
        }
        if ids.len() > self.model.context.saturating_sub(self.pos) {
            return Err("context overflow".to_string());
        }
        Ok(())
    }

    /// One pass over the layers for all of `ids`. Without `want_logits` the
    /// last layer stops at its K/V rows: nothing later reads anything else.
    fn forward(&mut self, ids: &[u32], want_logits: bool) -> Result<(), String> {
        let Self { model, caches, pos, logits, scratch } = self;
        let (model, first, n) = (*model, *pos, ids.len());
        let (d, head_dim) = (model.d_model, model.head_dim);
        let q_dim = model.n_head * head_dim;
        let rope_pairs = model.rope_dim / 2;
        let Scratch { x, normed, q, k, v, attn, proj, gate, up, exp, scores, cos, sin } = scratch;
        x.clear();
        for &id in ids {
            x.extend_from_slice(&model.token_embd[id as usize * d..][..d]);
        }
        for buffer in [&mut *normed, &mut *proj] {
            buffer.resize(n * d, 0.0);
        }
        for buffer in [&mut *q, &mut *attn] {
            buffer.resize(n * q_dim, 0.0);
        }
        for buffer in [&mut *k, &mut *v] {
            buffer.resize(n * model.kv_dim, 0.0);
        }
        for buffer in [&mut *gate, &mut *up] {
            buffer.resize(n * model.d_ff, 0.0);
        }
        cos.clear();
        sin.clear();
        for t in 0..n {
            for divisor in &model.rope_divisors {
                let angle = (first + t) as f64 / divisor;
                cos.push(angle.cos() as f32);
                sin.push(angle.sin() as f32);
            }
        }
        let rope = |vec: &mut [f32], heads: usize| {
            for (t, row) in vec.chunks_exact_mut(heads * head_dim).enumerate() {
                let at = t * rope_pairs..(t + 1) * rope_pairs;
                apply_rope(row, heads, head_dim, model.rope_dim, &cos[at.clone()], &sin[at]);
            }
        };

        for (index, (layer, cache)) in model.layers.iter().zip(caches.iter_mut()).enumerate() {
            norm_rows(normed, x, &layer.attn_norm, model.eps)?;
            layer.attn_k.mul(model.kv_dim, normed, k)?;
            rope(k, model.n_kv_head);
            layer.attn_v.mul(model.kv_dim, normed, v)?;
            for (k, v) in k.chunks_exact(model.kv_dim).zip(v.chunks_exact(model.kv_dim)) {
                for head in 0..model.n_kv_head {
                    let at = head * head_dim..(head + 1) * head_dim;
                    cache.k[head].push(&k[at.clone()]);
                    cache.v[head].extend_from_slice(&v[at]);
                }
            }
            if index + 1 == model.layers.len() && !want_logits {
                break;
            }

            layer.attn_q.mul(q_dim, normed, q)?;
            rope(q, model.n_head);
            let group = model.n_head / model.n_kv_head;
            for t in 0..n {
                scores.resize(first + t + 1, 0.0);
                for head in 0..model.n_head {
                    let at = t * q_dim + head * head_dim;
                    cache.k[head / group].mul(first + t + 1, &q[at..at + head_dim], scores)?;
                    scaled_softmax(scores, model.attn_scale);
                    weighted_row_sum(scores, &cache.v[head / group], head_dim, &mut attn[at..at + head_dim]);
                }
            }
            layer.attn_output.mul(d, attn, proj)?;
            add_assign(x, proj);

            norm_rows(normed, x, &layer.ffn_norm, model.eps)?;
            layer.ffn_gate.mul(model.d_ff, normed, gate)?;
            layer.ffn_up.mul(model.d_ff, normed, up)?;
            swiglu_mul(gate, up, exp);
            layer.ffn_down.mul(d, gate, proj)?;
            add_assign(x, proj);
        }
        *pos += n;
        if want_logits {
            let last = (n - 1) * d;
            rms_norm(&mut normed[..d], &x[last..], &model.output_norm, model.eps)?;
            model.output.mul(model.vocab_size, &normed[..d], logits)?;
        }
        Ok(())
    }
}

fn norm_rows(out: &mut [f32], x: &[f32], weight: &[f32], eps: f32) -> Result<(), String> {
    for (out, x) in out.chunks_exact_mut(weight.len()).zip(x.chunks_exact(weight.len())) {
        rms_norm(out, x, weight, eps)?;
    }
    Ok(())
}

struct TensorInfo {
    name: String,
    dims: Vec<usize>,
    ty: u32,
    offset: u64,
    byte_start: usize,
    byte_len: usize,
}

fn find_tensor<'a>(
    by_name: &HashMap<&'a str, &'a TensorInfo>,
    name: &str,
) -> Result<&'a TensorInfo, String> {
    by_name
        .get(name)
        .copied()
        .ok_or_else(|| format!("missing GGUF tensor {name}"))
}

fn expect_1d(info: &TensorInfo, len: usize) -> Result<(), String> {
    if info.dims.len() == 1 && info.dims[0] == len {
        Ok(())
    } else {
        Err(format!(
            "tensor {} has dims {:?}, expected [{len}]",
            info.name, info.dims
        ))
    }
}

fn expect_2d(info: &TensorInfo, input: usize, output: usize) -> Result<(), String> {
    if info.dims.len() == 2 && info.dims[0] == input && info.dims[1] == output {
        Ok(())
    } else {
        Err(format!(
            "tensor {} has GGUF dims {:?}, expected [{input}, {output}]",
            info.name, info.dims
        ))
    }
}

fn tensor_f32(bytes: &[u8], info: &TensorInfo) -> Result<Vec<f32>, String> {
    let end = info
        .byte_start
        .checked_add(info.byte_len)
        .ok_or_else(|| format!("GGUF tensor size overflow for {}", info.name))?;
    let slice = bytes
        .get(info.byte_start..end)
        .ok_or_else(|| format!("truncated GGUF tensor {}", info.name))?;
    let mut out = Vec::with_capacity(slice.len() / 4);
    for chunk in slice.chunks_exact(4) {
        let bits = u32::from_le_bytes(
            chunk
                .try_into()
                .map_err(|_| format!("unaligned GGUF tensor {}", info.name))?,
        );
        let value = f32::from_bits(bits);
        if !value.is_finite() {
            return Err(format!("non-finite value in GGUF tensor {}", info.name));
        }
        out.push(value);
    }
    Ok(out)
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or_else(|| "GGUF offset overflow".to_string())?;
        let slice = self
            .bytes
            .get(self.pos..end)
            .ok_or_else(|| "truncated GGUF".to_string())?;
        self.pos = end;
        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn i8(&mut self) -> Result<i8, String> {
        Ok(self.u8()? as i8)
    }

    fn u16(&mut self) -> Result<u16, String> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn i16(&mut self) -> Result<i16, String> {
        Ok(self.u16()? as i16)
    }

    fn u32(&mut self) -> Result<u32, String> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn i32(&mut self) -> Result<i32, String> {
        Ok(self.u32()? as i32)
    }

    fn u64(&mut self) -> Result<u64, String> {
        let b = self.take(8)?;
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    fn i64(&mut self) -> Result<i64, String> {
        Ok(self.u64()? as i64)
    }

    fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_bits(self.u32()?))
    }

    fn f64(&mut self) -> Result<f64, String> {
        Ok(f64::from_bits(self.u64()?))
    }

    fn gguf_string(&mut self) -> Result<String, String> {
        let len = usize::try_from(self.u64()?)
            .map_err(|_| "GGUF string length overflow".to_string())?;
        let bytes = self.take(len)?;
        String::from_utf8(bytes.to_vec()).map_err(|_| "invalid UTF-8 in GGUF string".to_string())
    }
}

fn align_up(value: usize, alignment: usize) -> Result<usize, String> {
    if alignment == 0 {
        return Err("invalid GGUF alignment".to_string());
    }
    let rem = value % alignment;
    if rem == 0 {
        Ok(value)
    } else {
        value
            .checked_add(alignment - rem)
            .ok_or_else(|| "GGUF alignment overflow".to_string())
    }
}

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

fn read_meta_value(reader: &mut Reader<'_>, ty: u32) -> Result<MetaValue, String> {
    match ty {
        META_UINT8 => Ok(MetaValue::U8(reader.u8()?)),
        META_INT8 => Ok(MetaValue::I8(reader.i8()?)),
        META_UINT16 => Ok(MetaValue::U16(reader.u16()?)),
        META_INT16 => Ok(MetaValue::I16(reader.i16()?)),
        META_UINT32 => Ok(MetaValue::U32(reader.u32()?)),
        META_INT32 => Ok(MetaValue::I32(reader.i32()?)),
        META_FLOAT32 => Ok(MetaValue::F32(reader.f32()?)),
        META_BOOL => match reader.u8()? {
            0 => Ok(MetaValue::Bool(false)),
            1 => Ok(MetaValue::Bool(true)),
            _ => Err("invalid GGUF boolean".to_string()),
        },
        META_STRING => Ok(MetaValue::Str(reader.gguf_string()?)),
        META_ARRAY => {
            let elem_ty = reader.u32()?;
            if elem_ty == META_ARRAY {
                return Err("nested GGUF metadata array".to_string());
            }
            let len = reader.u64()?;
            let mut values = Vec::new();
            for _ in 0..len {
                values.push(read_meta_value(reader, elem_ty)?);
            }
            Ok(MetaValue::Array(elem_ty, values))
        }
        META_UINT64 => Ok(MetaValue::U64(reader.u64()?)),
        META_INT64 => Ok(MetaValue::I64(reader.i64()?)),
        META_FLOAT64 => Ok(MetaValue::F64(reader.f64()?)),
        other => Err(format!("unsupported GGUF metadata type {other}")),
    }
}

fn meta_required<'a>(
    metadata: &'a HashMap<String, MetaValue>,
    key: &str,
) -> Result<&'a MetaValue, String> {
    metadata
        .get(key)
        .ok_or_else(|| format!("missing GGUF metadata {key}"))
}

fn meta_string(metadata: &HashMap<String, MetaValue>, key: &str) -> Result<String, String> {
    match meta_required(metadata, key)? {
        MetaValue::Str(s) => Ok(s.clone()),
        _ => Err(format!("GGUF metadata {key} is not a string")),
    }
}

fn meta_bool(metadata: &HashMap<String, MetaValue>, key: &str) -> Result<bool, String> {
    match meta_required(metadata, key)? {
        MetaValue::Bool(b) => Ok(*b),
        _ => Err(format!("GGUF metadata {key} is not a boolean")),
    }
}

fn meta_u64(metadata: &HashMap<String, MetaValue>, key: &str) -> Result<u64, String> {
    value_as_u64(meta_required(metadata, key)?)
}

fn meta_usize(metadata: &HashMap<String, MetaValue>, key: &str) -> Result<usize, String> {
    usize::try_from(meta_u64(metadata, key)?)
        .map_err(|_| format!("GGUF metadata {key} overflows usize"))
}

fn meta_f64(metadata: &HashMap<String, MetaValue>, key: &str) -> Result<f64, String> {
    value_as_f64(meta_required(metadata, key)?)
}

fn meta_array<'a>(
    metadata: &'a HashMap<String, MetaValue>,
    key: &str,
) -> Result<(u32, &'a [MetaValue]), String> {
    match meta_required(metadata, key)? {
        MetaValue::Array(elem_ty, values) => Ok((*elem_ty, values.as_slice())),
        _ => Err(format!("GGUF metadata {key} is not an array")),
    }
}

fn value_as_u64(value: &MetaValue) -> Result<u64, String> {
    match value {
        MetaValue::U8(v) => Ok(u64::from(*v)),
        MetaValue::I8(v) => u64::try_from(i64::from(*v))
            .map_err(|_| "negative GGUF integer".to_string()),
        MetaValue::U16(v) => Ok(u64::from(*v)),
        MetaValue::I16(v) => u64::try_from(i64::from(*v))
            .map_err(|_| "negative GGUF integer".to_string()),
        MetaValue::U32(v) => Ok(u64::from(*v)),
        MetaValue::I32(v) => u64::try_from(i64::from(*v))
            .map_err(|_| "negative GGUF integer".to_string()),
        MetaValue::U64(v) => Ok(*v),
        MetaValue::I64(v) => {
            u64::try_from(*v).map_err(|_| "negative GGUF integer".to_string())
        }
        _ => Err("GGUF value is not an integer".to_string()),
    }
}

fn value_as_f64(value: &MetaValue) -> Result<f64, String> {
    match value {
        MetaValue::U8(v) => Ok(f64::from(*v)),
        MetaValue::I8(v) => Ok(f64::from(*v)),
        MetaValue::U16(v) => Ok(f64::from(*v)),
        MetaValue::I16(v) => Ok(f64::from(*v)),
        MetaValue::U32(v) => Ok(f64::from(*v)),
        MetaValue::I32(v) => Ok(f64::from(*v)),
        MetaValue::F32(v) => Ok(f64::from(*v)),
        MetaValue::U64(v) => Ok(*v as f64),
        MetaValue::I64(v) => Ok(*v as f64),
        MetaValue::F64(v) => Ok(*v),
        _ => Err("GGUF value is not numeric".to_string()),
    }
}

#[cfg(test)]
#[path = "../../tests/support/gguf.rs"]
mod gguf;

#[cfg(test)]
mod tests {
    use super::{
        gguf::{project, vocabulary, Gguf, Layer, Shape, Weights},
        Model,
    };

    const TINY: Shape = Shape { d: 8, f: 12, h: 4, kv: 2, layers: 2, context: 16 };
    fn tokens() -> Vec<(String, u8)> {
        vocabulary("▁abc<s>月".chars())
    }

    fn tiny(shape: Shape) -> Weights {
        let Shape { d, f, h, kv, layers, .. } = shape;
        let v = tokens().len();
        let kv_dim = kv * (d / h);
        let random = |n, seed: u32, scale| {
            let mut state = seed | 1;
            (0..n)
                .map(|_| {
                    state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (((state >> 8) as f32 / 16_777_216.0) * 2.0 - 1.0) * scale
                })
                .collect::<Vec<f32>>()
        };
        let norm = |seed| random(d, seed, 0.5).into_iter().map(|x| x + 1.0).collect();
        let layers = (0..layers)
            .map(|i| {
                let s = 100 + i as u32 * 17;
                Layer {
                    attn_norm: norm(s),
                    attn_q: random(d * d, s + 1, 0.3),
                    attn_k: random(kv_dim * d, s + 2, 0.3),
                    attn_v: random(kv_dim * d, s + 3, 0.3),
                    attn_output: random(d * d, s + 4, 0.3),
                    ffn_norm: norm(s + 5),
                    ffn_gate: random(f * d, s + 6, 0.3),
                    ffn_up: random(f * d, s + 7, 0.3),
                    ffn_down: random(d * f, s + 8, 0.3),
                }
            })
            .collect();
        Weights {
            shape,
            layers,
            token_embd: random(v * d, 11, 0.5),
            output_norm: norm(12),
            output: random(v * d, 13, 0.3),
        }
    }

    fn parse(weights: &Weights, alignment: Option<usize>) -> Model {
        let mut file = Gguf::new(weights, &tokens(), false);
        file.alignment = alignment;
        Model::parse(&file.encode().0).unwrap()
    }

    #[test]
    fn tokenizer_strict_round_trip() {
        let model = parse(&tiny(TINY), None);
        assert_eq!(model.context, 16);
        for (text, ids) in [
            ("", vec![1]),
            ("ab a", vec![1, 260, 261, 259, 260]),
            ("\n", vec![1, 13]),
            ("<s>", vec![1, 263, 264, 265]),
            ("月", vec![1, 266]),
        ] {
            assert_eq!(model.encode(text).unwrap(), ids);
            assert_eq!(model.decode(&ids).unwrap().concat(), text);
        }
        for invalid in ["▁", "Ω", "aΩb"] {
            assert_eq!(model.encode(invalid).unwrap_err(), "invalid_input");
        }
        assert_eq!(model.decode(&[1, 260, 261, 259, 260, 2]).unwrap(), ["", "a", "b", " ", "a", ""]);
        assert_eq!(model.decode(&[0, 2]).unwrap(), ["", ""]);
        assert!(model.decode(&[]).unwrap().is_empty());
        let moon = "月".as_bytes().iter().map(|&byte| u32::from(byte) + 3).collect::<Vec<_>>();
        assert_eq!(model.decode(&moon).unwrap(), ["", "", "月"]);
        for invalid in [&[258][..], &moon[..2]] {
            assert_eq!(model.decode(invalid).unwrap_err(), "invalid_input");
        }
        assert!(model.decode(&[u32::MAX]).is_err());
    }

    fn assert_close(actual: &[f32], expected: &[f64]) {
        assert_eq!(actual.len(), expected.len());
        for (pos, (&a, &e)) in actual.iter().zip(expected).enumerate() {
            assert!((f64::from(a) - e).abs() <= 1e-4 + 1e-4 * e.abs(), "logit {pos}: got {a}, expected {e}");
        }
    }

    #[test]
    fn gqa_and_mha_match_reference() {
        for (h, kv) in [(4, 2), (4, 4), (4, 1), (2, 2)] {
            let weights = tiny(Shape { h, kv, ..TINY });
            for alignment in [None, Some(16), Some(32)] {
                let model = parse(&weights, alignment);
                let mut decoder = model.decoder();
                let mut ids = model.encode("ab a月").unwrap();
                ids.push(261);
                for (id, state) in ids.iter().zip(weights.hidden_states(&ids)) {
                    assert_close(decoder.step(*id).unwrap(), &project(&weights.output, &state));
                }
            }
        }
    }

    #[test]
    fn context_overflow_and_bad_step_do_not_advance() {
        let weights = tiny(Shape { context: 3, ..TINY });
        let model = parse(&weights, None);
        assert_eq!(model.context, 3);
        let mut decoder = model.decoder();
        assert!(decoder.step(tokens().len() as u32).is_err());
        let ids = model.encode("ab").unwrap();
        for (id, state) in ids.iter().zip(weights.hidden_states(&ids)) {
            assert_close(decoder.step(*id).unwrap(), &project(&weights.output, &state));
        }
        assert!(decoder.step(ids[1]).is_err());
        assert!(decoder.step(ids[1]).is_err());
    }

    #[test]
    fn rejects_malformed_files() {
        let weights = tiny(TINY);
        let file = || Gguf::new(&weights, &tokens(), false);
        let (bytes, offsets) = file().encode();
        let reject = |data: &[u8]| assert!(Model::parse(data).is_err());
        for len in [0, 3, bytes.len() - 7] {
            reject(&bytes[..len]);
        }
        let mut extra = bytes.clone();
        extra.push(0);
        reject(&extra);
        let mut bad_magic = bytes.clone();
        bad_magic[0] = 0;
        reject(&bad_magic);
        for (name, bad) in [("token_embd.weight", f32::NAN), ("output_norm.weight", f32::INFINITY)] {
            let mut corrupted = bytes.clone();
            corrupted[offsets[name]..][..4].copy_from_slice(&bad.to_le_bytes());
            reject(&corrupted);
        }
        let mutate = |edit: fn(&mut Gguf<'_>)| {
            let mut bad = file();
            edit(&mut bad);
            reject(&bad.encode().0);
        };
        mutate(|f| f.version = 2);
        mutate(|f| f.alignment = Some(3));
        mutate(|f| f.alignment = Some(0));
        mutate(|f| f.metadata.push(f.metadata[0].clone()));
        mutate(|f| f.tensors.retain(|t| t.name != "output.weight"));
        mutate(|f| f.tensors.iter_mut().find(|t| t.name == "blk.0.attn_q.weight").unwrap().kind = 8);
        mutate(|f| {
            f.tensors.iter_mut().find(|t| t.name == "blk.0.ffn_down.weight").unwrap().dims = vec![8, 12]
        });
        reject(&Gguf::new(&weights, &tokens()[..tokens().len() - 1], false).encode().0);
        reject(&Gguf::new(&tiny(Shape { kv: 3, ..TINY }), &tokens(), false).encode().0);
        let mut mistral = 7u64.to_le_bytes().to_vec();
        mistral.extend(b"mistral");
        for (shape, key, payload) in [
            (TINY, "general.architecture", mistral),
            (TINY, "general.file_type", 1u32.to_le_bytes().to_vec()),
            (TINY, "tokenizer.ggml.add_bos_token", vec![0]),
            (TINY, "llama.rope.dimension_count", 3u32.to_le_bytes().to_vec()),
            (Shape { d: 16, h: 2, ..TINY }, "llama.rope.dimension_count", 4u32.to_le_bytes().to_vec()),
        ] {
            let weights = tiny(shape);
            let mut file = Gguf::new(&weights, &tokens(), false);
            file.metadata.iter_mut().find(|entry| entry.0 == key).unwrap().2 = payload;
            reject(&file.encode().0);
        }
    }
}
