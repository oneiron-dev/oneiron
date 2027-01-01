// SPDX-License-Identifier: Apache-2.0
//! Independent F32 GGUF writer and f64 transformer oracle. The parser tests use
//! small grouped heads. The wire specimens fit a projection to the same states.
use std::collections::HashMap;

#[derive(Clone, Copy)]
pub struct Shape {
    pub d: usize,
    pub f: usize,
    pub h: usize,
    pub kv: usize,
    pub layers: usize,
    pub context: usize,
}

pub struct Layer {
    pub attn_norm: Vec<f32>,
    pub attn_q: Vec<f32>,
    pub attn_k: Vec<f32>,
    pub attn_v: Vec<f32>,
    pub attn_output: Vec<f32>,
    pub ffn_norm: Vec<f32>,
    pub ffn_gate: Vec<f32>,
    pub ffn_up: Vec<f32>,
    pub ffn_down: Vec<f32>,
}

pub struct Weights {
    pub shape: Shape,
    pub token_embd: Vec<f32>,
    pub output_norm: Vec<f32>,
    pub output: Vec<f32>,
    pub layers: Vec<Layer>,
}

pub fn vocabulary(chars: impl Iterator<Item = char>) -> Vec<(String, u8)> {
    let mut result = vec![("<unk>".into(), 2), ("<s>".into(), 3), ("</s>".into(), 3)];
    result.extend((0..=255).map(|byte| (format!("<0x{byte:02X}>"), 6)));
    result.extend(chars.map(|ch| (ch.to_string(), 1)));
    result
}

pub fn project(matrix: &[f32], input: &[f64]) -> Vec<f64> {
    assert_eq!(matrix.len() % input.len(), 0);
    matrix
        .chunks_exact(input.len())
        .map(|row| row.iter().zip(input).map(|(&w, &v)| f64::from(w) * v).sum())
        .collect()
}

fn norm(x: &[f64], weight: &[f32]) -> Vec<f64> {
    let scale = 1.0 / (x.iter().map(|x| x * x).sum::<f64>() / x.len() as f64 + 1e-5).sqrt();
    x.iter().zip(weight).map(|(v, w)| v * scale * f64::from(*w)).collect()
}

fn rotate(v: &mut [f64], width: usize, pos: usize) {
    for head in v.chunks_exact_mut(width) {
        for (j, pair) in head.chunks_exact_mut(2).enumerate() {
            let freq = 10_000f64.powf(-((2 * j) as f64) / width as f64);
            let (sin, cos) = (pos as f64 * freq).sin_cos();
            let (x, y) = (pair[0], pair[1]);
            pair[0] = x * cos - y * sin;
            pair[1] = x * sin + y * cos;
        }
    }
}

impl Weights {
    /// Post-normalization states at every prefix, before the output projection.
    pub fn hidden_states(&self, ids: &[u32]) -> Vec<Vec<f64>> {
        let Shape { d, h, kv, .. } = self.shape;
        let width = d / h;
        let mut states: Vec<Vec<_>> = ids
            .iter()
            .map(|&id| self.token_embd[id as usize * d..][..d].iter().map(|&w| f64::from(w)).collect())
            .collect();
        for layer in &self.layers {
            let mut keys = Vec::new();
            let mut values = Vec::new();
            for (pos, state) in states.iter_mut().enumerate() {
                let x = norm(state, &layer.attn_norm);
                let mut query = project(&layer.attn_q, &x);
                let mut key = project(&layer.attn_k, &x);
                rotate(&mut query, width, pos);
                rotate(&mut key, width, pos);
                keys.push(key);
                values.push(project(&layer.attn_v, &x));

                let mut context = vec![0.0; d];
                for (head, q) in query.chunks_exact(width).enumerate() {
                    let start = head / (h / kv) * width;
                    let mut scores: Vec<_> = keys
                        .iter()
                        .map(|k| {
                            let dot: f64 = q.iter().zip(&k[start..]).map(|(a, b)| a * b).sum();
                            dot / (width as f64).sqrt()
                        })
                        .collect();
                    let max = scores.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                    for score in &mut scores {
                        *score = (*score - max).exp();
                    }
                    let sum: f64 = scores.iter().sum();
                    for (score, v) in scores.iter().zip(&values) {
                        for i in 0..width {
                            context[head * width + i] += score / sum * v[start + i];
                        }
                    }
                }
                for (v, delta) in state.iter_mut().zip(project(&layer.attn_output, &context)) {
                    *v += delta;
                }
                let x = norm(state, &layer.ffn_norm);
                let gate = project(&layer.ffn_gate, &x);
                let hidden: Vec<_> = gate
                    .iter()
                    .zip(project(&layer.ffn_up, &x))
                    .map(|(g, u)| g / (1.0 + (-g).exp()) * u)
                    .collect();
                for (v, delta) in state.iter_mut().zip(project(&layer.ffn_down, &hidden)) {
                    *v += delta;
                }
            }
        }
        states.iter().map(|x| norm(x, &self.output_norm)).collect()
    }
}

fn put_string(out: &mut Vec<u8>, text: &str) {
    out.extend((text.len() as u64).to_le_bytes());
    out.extend(text.as_bytes());
}

pub struct Tensor<'a> {
    pub name: String,
    pub dims: Vec<usize>,
    pub kind: u32,
    pub data: &'a [f32],
}

pub struct Gguf<'a> {
    pub tensors: Vec<Tensor<'a>>,
    pub alignment: Option<usize>,
    pub version: u32,
    pub metadata: Vec<(&'static str, u32, Vec<u8>)>,
}

impl<'a> Gguf<'a> {
    pub fn new(w: &'a Weights, vocab: &[(String, u8)], signed_types: bool) -> Self {
        let Shape { d, f, h, kv, layers, context } = w.shape;
        let kv_dim = kv * (d / h);
        let v = w.token_embd.len() / d;
        let mut tensors = Vec::new();
        // GGUF stores dimensions in [in, out] order over row-major [out, in] data.
        let mut push = |name: String, dims: Vec<usize>, data: &'a [f32]| {
            assert_eq!(dims.iter().product::<usize>(), data.len());
            tensors.push(Tensor { name: format!("{name}.weight"), dims, kind: 0, data });
        };
        push("token_embd".into(), vec![d, v], &w.token_embd);
        push("output_norm".into(), vec![d], &w.output_norm);
        push("output".into(), vec![d, v], &w.output);
        for (i, l) in w.layers.iter().enumerate() {
            push(format!("blk.{i}.attn_norm"), vec![d], &l.attn_norm);
            push(format!("blk.{i}.attn_q"), vec![d, d], &l.attn_q);
            push(format!("blk.{i}.attn_k"), vec![d, kv_dim], &l.attn_k);
            push(format!("blk.{i}.attn_v"), vec![d, kv_dim], &l.attn_v);
            push(format!("blk.{i}.attn_output"), vec![d, d], &l.attn_output);
            push(format!("blk.{i}.ffn_norm"), vec![d], &l.ffn_norm);
            push(format!("blk.{i}.ffn_gate"), vec![d, f], &l.ffn_gate);
            push(format!("blk.{i}.ffn_up"), vec![d, f], &l.ffn_up);
            push(format!("blk.{i}.ffn_down"), vec![f, d], &l.ffn_down);
        }

        let integer = |key, n: usize| (key, 4, (n as u32).to_le_bytes().to_vec());
        let float = |key, x: f32| (key, 6, x.to_le_bytes().to_vec());
        let string = |key, text: &str| {
            let mut data = Vec::new();
            put_string(&mut data, text);
            (key, 8, data)
        };
        let array = |key, kind: u32, values: Vec<u8>| {
            let mut data = kind.to_le_bytes().to_vec();
            data.extend((vocab.len() as u64).to_le_bytes());
            data.extend(values);
            (key, 9, data)
        };
        let mut pieces = Vec::new();
        for (text, _) in vocab {
            put_string(&mut pieces, text);
        }
        let types = vocab.iter().flat_map(|(_, kind)| u32::from(*kind).to_le_bytes()).collect();
        let metadata = vec![
            string("general.architecture", "llama"),
            integer("general.file_type", 0),
            integer("llama.context_length", context),
            integer("llama.embedding_length", d),
            integer("llama.feed_forward_length", f),
            integer("llama.block_count", layers),
            integer("llama.attention.head_count", h),
            integer("llama.attention.head_count_kv", kv),
            integer("llama.rope.dimension_count", d / h),
            float("llama.rope.freq_base", 10_000.0),
            float("llama.attention.layer_norm_rms_epsilon", 1e-5),
            string("tokenizer.ggml.model", "llama"),
            array("tokenizer.ggml.tokens", 8, pieces),
            array("tokenizer.ggml.scores", 6, vec![0; 4 * vocab.len()]),
            array("tokenizer.ggml.token_type", if signed_types { 5 } else { 4 }, types),
            integer("tokenizer.ggml.unknown_token_id", 0),
            integer("tokenizer.ggml.bos_token_id", 1),
            integer("tokenizer.ggml.eos_token_id", 2),
            ("tokenizer.ggml.add_bos_token", 7, vec![1]),
            ("tokenizer.ggml.add_eos_token", 7, vec![0]),
            ("tokenizer.ggml.add_space_prefix", 7, vec![0]),
            ("tokenizer.ggml.remove_extra_whitespaces", 7, vec![0]),
        ];
        Self { version: 3, alignment: None, metadata, tensors }
    }

    pub fn encode(mut self) -> (Vec<u8>, HashMap<String, usize>) {
        if let Some(n) = self.alignment {
            self.metadata.insert(2, ("general.alignment", 10, (n as u64).to_le_bytes().to_vec()));
        }
        let align = self.alignment.unwrap_or(32).max(1);
        let mut out = b"GGUF".to_vec();
        out.extend(self.version.to_le_bytes());
        out.extend((self.tensors.len() as u64).to_le_bytes());
        out.extend((self.metadata.len() as u64).to_le_bytes());
        for (key, tag, data) in self.metadata {
            put_string(&mut out, key);
            out.extend(tag.to_le_bytes());
            out.extend(data);
        }
        let mut cursor = 0usize;
        for t in &self.tensors {
            put_string(&mut out, &t.name);
            out.extend((t.dims.len() as u32).to_le_bytes());
            for &dim in &t.dims {
                out.extend((dim as u64).to_le_bytes());
            }
            out.extend(t.kind.to_le_bytes());
            out.extend((cursor as u64).to_le_bytes());
            cursor = (cursor + 4 * t.data.len()).next_multiple_of(align);
        }
        out.reserve(cursor + align);
        let mut offsets = HashMap::new();
        for t in self.tensors {
            out.resize(out.len().next_multiple_of(align), 0);
            offsets.insert(t.name, out.len());
            for value in t.data {
                out.extend_from_slice(&value.to_le_bytes());
            }
        }
        (out, offsets)
    }
}
