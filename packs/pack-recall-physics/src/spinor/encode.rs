use crate::math::{dot_f64, normalize, splitmix64};

include!("../../../recall_terms.rs");
include!("../../../recall_embedding.rs");

const SECOND_WEIGHT: f64 = std::f64::consts::FRAC_1_SQRT_2;

// Physics adds a fifth, independently normalized lemma band.
pub(super) fn encode_5band_spinor(
    text: &str,
    raw_idf: &BTreeMap<String, f64>,
    lemma_idf: &BTreeMap<String, f64>,
    dim: usize,
) -> Vec<f64> {
    let mut base = encode_raw_spinor(text, raw_idf, dim);
    let mut terms = vec![0.; dim];
    let mut pairs = vec![0.; dim];
    let lemmas = tokenize_lemmas(text);
    for (lemma, count) in counts(&lemmas) {
        let idf = lemma_idf.get(lemma).copied().unwrap_or(4.0);
        let weight = (1.0 + f64::from(count).ln()) * idf.powf(1.15);
        let hash = fnv1a_64(lemma.bytes()) ^ 0x9090_0011;
        add_signed(&mut terms, hash, weight);
        let root = morph_root(lemma);
        if root != lemma && root.len() >= 4 {
            let hash = fnv1a_64(root.bytes()) ^ 0xA0A0_0012;
            add_signed(&mut terms, hash, 0.52 * weight);
        }
    }
    for win in lemmas.windows(2) {
        let a = lemma_idf.get(&win[0]).copied().unwrap_or(3.2);
        let b = lemma_idf.get(&win[1]).copied().unwrap_or(3.2);
        let hash = pair_hash(&win[0], 0x1d, &win[1]) ^ 0xB0B0_0013;
        add_signed(&mut pairs, hash, 0.85 * (a * b).sqrt());
    }
    let has_terms = normalize(&mut terms);
    let has_pairs = normalize(&mut pairs);
    if has_terms || has_pairs {
        for (x, y) in terms.iter_mut().zip(pairs) {
            *x = (if has_terms { 0.82 * *x } else { 0.0 })
                + (if has_pairs { 0.36 * y } else { 0.0 });
        }
        fwht_inplace(&mut terms);
        normalize(&mut terms);
        for (x, y) in base.iter_mut().zip(terms) {
            *x = 0.68 * *x + 0.52 * y;
        }
        normalize(&mut base);
    }
    base
}
