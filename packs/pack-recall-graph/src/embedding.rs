use crate::terms::{is_stop_word, tokenize_words};

include!("../../recall_embedding.rs");

pub const FWHT_DIM: usize = 512;
// One ulp below FRAC_1_SQRT_2. Graph scores rely on the original rounding.
const SECOND_WEIGHT: f64 = std::f64::consts::FRAC_1_SQRT_2.next_down();

#[inline]
fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e3779b97f4a7c15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}

fn normalize(v: &mut [f64]) -> bool {
    let n2: f64 = v.iter().map(|x| x * x).sum();
    if n2 > 1e-18 {
        let inv = 1.0 / n2.sqrt();
        for x in v.iter_mut() {
            *x *= inv;
        }
        true
    } else {
        false
    }
}

pub struct PhysicsEmbedder {
    pub whitened_vecs: Vec<Vec<f64>>,
    pub mrl_order: Vec<usize>,
}

pub fn dot_f64(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

impl PhysicsEmbedder {
    pub fn build(
        texts: &[String],
        idf: &BTreeMap<String, f64>,
        dim: usize,
        bg_rank: usize,
        check: Check<'_>,
    ) -> Work<Self> {
        let d = dim.clamp(64, FWHT_DIM).next_power_of_two();
        let n = texts.len();
        let rank = bg_rank.min(d / 4).min(n / 8);
        let mut vectors = Vec::with_capacity(n);
        let mut mean = vec![0.0; d];
        let mut cov = if rank > 0 {
            vec![0.0; d * d]
        } else {
            Vec::new()
        };
        for (i, text) in texts.iter().enumerate() {
            if i % 16 == 0 {
                check()?;
            }
            let x = encode_raw_spinor(text, idf, d);
            for (m, xi) in mean.iter_mut().zip(&x) {
                *m += xi;
            }
            for (r, row) in cov.chunks_exact_mut(d).enumerate() {
                for j in r..d {
                    row[j] += x[r] * x[j];
                }
            }
            vectors.push(x);
        }
        let nf = n.max(1) as f64;
        for m in &mut mean {
            *m /= nf;
        }
        if rank > 0 {
            for i in 0..d {
                for j in i..d {
                    let val = cov[i * d + j] / nf - mean[i] * mean[j];
                    cov[i * d + j] = val;
                    cov[j * d + i] = val;
                }
            }
        }
        let modes = top_eigenmodes(cov, d, rank, check)?;
        let mut coord_var = vec![0.0; d];
        for (i, v) in vectors.iter_mut().enumerate() {
            if i % 32 == 0 {
                check()?;
            }
            if n >= 20 {
                for (x, m) in v.iter_mut().zip(&mean) {
                    *x -= 0.35 * m;
                }
            }
            whiten(v, &modes, n);
            for (energy, &x) in coord_var.iter_mut().zip(v.iter()) {
                *energy += x * x;
            }
        }
        let mut mrl_order: Vec<_> = (0..d).collect();
        mrl_order.sort_unstable_by(|&a, &b| {
            coord_var[b]
                .total_cmp(&coord_var[a])
                .then_with(|| a.cmp(&b))
        });
        Ok(Self {
            whitened_vecs: vectors,
            mrl_order,
        })
    }
}
