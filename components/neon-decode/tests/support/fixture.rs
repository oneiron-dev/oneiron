// SPDX-License-Identifier: Apache-2.0
//! Deterministic specimens for KEEPSAKE-FORMAT.md. All three variants write
//! the same character vocabulary and signed token types.
#[path = "gguf.rs"]
mod gguf;
#[path = "splitmix.rs"]
mod random;
use gguf::{project, vocabulary, Gguf, Layer, Shape, Weights};

const D: usize = 128;
const VOCAB: usize = 360;
const SMALL: Shape = Shape { d: D, f: 480, h: 4, kv: 4, layers: 2, context: 512 };
const MOON_TEXT: &str = "moon over water.\n月夜猫。\n";

fn vocab() -> Vec<(String, u8)> {
    let tokens = vocabulary(std::iter::once('▁').chain(('!'..='~').chain("月夜猫星空。".chars())));
    assert_eq!(tokens.len(), VOCAB);
    tokens
}

struct Rng(u64);
impl Rng {
    /// SplitMix64, using the top 53 bits for a uniform draw in [-bound, bound).
    fn matrix(&mut self, len: usize, bound: f64) -> Vec<f32> {
        (0..len)
            .map(|_| {
                let unit = (random::splitmix(&mut self.0) >> 11) as f64 / 9007199254740992.0;
                ((unit * 2.0 - 1.0) * bound) as f32
            })
            .collect()
    }
}

fn weights(
    shape: Shape,
    token_embd: Vec<f32>,
    output: Vec<f32>,
    mut matrix: impl FnMut(usize, usize) -> Vec<f32>,
) -> Weights {
    let Shape { d, f, .. } = shape;
    let layers = (0..shape.layers)
        .map(|_| Layer {
            attn_norm: vec![1.0; d],
            attn_q: matrix(d, d),
            attn_k: matrix(d, d),
            attn_v: matrix(d, d),
            attn_output: matrix(d, d),
            ffn_norm: vec![1.0; d],
            ffn_gate: matrix(f, d),
            ffn_up: matrix(f, d),
            ffn_down: matrix(d, f),
        })
        .collect();
    Weights { shape, token_embd, output_norm: vec![1.0; d], output, layers }
}

/// Identical embeddings and a single nonzero output row force this id even at BOS.
pub fn constant(id: u32) -> Vec<u8> {
    let id = id as usize;
    assert!(id < VOCAB);
    let mut output = vec![0.0; VOCAB * D];
    output[id * D..][..D].fill(1.0);
    let w = weights(SMALL, vec![1.0; VOCAB * D], output, |rows, cols| vec![0.0; rows * cols]);
    Gguf::new(&w, &vocab(), true).encode().0
}

/// The timing specimen multiplies all 31,049,216 weights but suppresses
/// control and byte rows so greedy generation stays printable.
pub fn random_30m() -> (Vec<u8>, usize) {
    let shape = Shape { d: 512, f: 1536, h: 8, kv: 8, layers: 9, context: 512 };
    let mut rng = Rng(0x3030_4D4D_1337_BEEF);
    let embedding = rng.matrix(VOCAB * shape.d, 0.05);
    let mut output = vec![0.0; 259 * shape.d];
    output.extend(rng.matrix((VOCAB - 259) * shape.d, 0.05));
    let w = weights(shape, embedding, output, |rows, cols| rng.matrix(rows * cols, 0.05));
    let file = Gguf::new(&w, &vocab(), true);
    let params = file.tensors.iter().map(|t| t.data.len()).sum();
    (file.encode().0, params)
}

/// Fit the output projection to the hidden state of each prefix of the specimen.
/// Frozen random blocks make the fit sensitive to incorrect RoPE, attention or FFN.
pub fn moon() -> Vec<u8> {
    let mut rng = Rng(0x00C0_FFEE);
    let embedding = rng.matrix(VOCAB * D, 0.5);
    let mut w = weights(SMALL, embedding, Vec::new(), |rows, cols| {
        rng.matrix(rows * cols, 2.0 * 3.0_f64.sqrt() / (cols as f64).sqrt())
    });
    let vocab = vocab();
    let mut ids = vec![1];
    for ch in MOON_TEXT.chars() {
        let token = match ch {
            ' ' => "▁".to_string(),
            '\n' => "<0x0A>".to_string(),
            _ => ch.to_string(),
        };
        ids.push(vocab.iter().position(|(text, _)| text == &token).unwrap() as u32);
    }
    let states = w.hidden_states(&ids);
    ids.push(2);
    let n = states.len();
    // Augment the regularized Gram matrix with one-hot next-token targets.
    let mut gram = vec![vec![0.0; n + VOCAB]; n];
    for (i, row) in gram.iter_mut().enumerate() {
        for (j, other) in states.iter().enumerate() {
            row[j] = states[i].iter().zip(other).map(|(a, b)| a * b).sum();
        }
        row[i] += 0.01;
        row[n + ids[i + 1] as usize] = 1.0;
    }
    let alpha = solve(gram);
    for v in 0..VOCAB {
        for d in 0..D {
            let sum: f64 = alpha.iter().zip(&states).map(|(a, x)| a[v] * x[d]).sum();
            w.output.push(sum as f32);
        }
    }
    for (i, state) in states.iter().enumerate() {
        let logits = project(&w.output, state);
        let best = (0..VOCAB).rev().max_by(|&a, &b| logits[a].partial_cmp(&logits[b]).unwrap()).unwrap();
        assert_eq!(best, ids[i + 1] as usize, "moon fit at step {i}");
    }
    Gguf::new(&w, &vocab, true).encode().0
}

fn solve(mut a: Vec<Vec<f64>>) -> Vec<Vec<f64>> {
    let n = a.len();
    let m = VOCAB;
    for col in 0..n {
        let mut pivot = col;
        for row in col + 1..n {
            if a[row][col].abs() > a[pivot][col].abs() {
                pivot = row;
            }
        }
        a.swap(col, pivot);
        let diagonal = a[col][col];
        assert!(diagonal.is_finite() && diagonal != 0.0, "singular ridge system");
        for row in col + 1..n {
            let factor = a[row][col] / diagonal;
            if factor != 0.0 {
                for entry in col..n + m {
                    let pivot_value = a[col][entry];
                    a[row][entry] -= factor * pivot_value;
                }
            }
        }
    }
    let mut alpha = vec![vec![0.0; m]; n];
    for i in (0..n).rev() {
        for v in 0..m {
            let mut sum = a[i][n + v];
            for j in i + 1..n {
                sum -= a[i][j] * alpha[j][v];
            }
            alpha[i][v] = sum / a[i][i];
        }
    }
    alpha
}
