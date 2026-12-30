//! One SU(2)^K field per call. All indices here are local to the narrowed
//! corpus, in key order; chronology is a separate permutation.
mod field;
mod graph;
mod pack;
mod sleep;
mod transducer;
use crate::arms;
use crate::corpus::{Check, Hits, Work, option};
use crate::math::{axpy_f64, dot_f64, normalize, ordered_scores};
use core_pack_api::base::register::Name;
use forms_recall_ranking::ArmAsked;
use std::collections::{BTreeMap, BTreeSet};
use transducer::{
    SU2TriBandTransducerV6, split_wave_packets, tokenize_clean, tokenize_unique_ordered,
};

type Bands = [Vec<f64>; 3];
fn empty(dim: usize) -> Bands {
    std::array::from_fn(|_| vec![0.; dim])
}

struct Turn {
    phi: Bands,
    packets: Vec<Bands>,
    seconds: f64,
    session: usize,
}
impl Turn {
    // The one-packet case borrows the already normalized IR field.
    fn packets(&self) -> &[Bands] {
        if self.packets.is_empty() {
            std::slice::from_ref(&self.phi)
        } else {
            &self.packets
        }
    }
}

struct Term {
    bands: Bands,
    mass: f64,
}
struct TriBandEngine {
    turns: Vec<Turn>,
    query: Vec<Term>,
    dim: usize,
    adj: Vec<Vec<(usize, f64)>>,
    pairs: Vec<(usize, usize)>,
}

struct Encoder {
    transducer: SU2TriBandTransducerV6,
    masses: BTreeMap<String, f64>,
    oov: f64,
    fast: bool,
}

impl Encoder {
    fn new(channels: usize, docs: &[Vec<String>], fast: bool) -> Self {
        let mut df = BTreeMap::new();
        for words in docs {
            for word in words.iter().collect::<BTreeSet<_>>() {
                *df.entry(word).or_insert(0) += 1;
            }
        }
        // Klein-Gordon mass gap m0^2=1.2 keeps even ubiquitous words massive.
        let mass = |freq: usize| {
            let rarity = ((docs.len() + 1) as f64 / (freq + 1) as f64).ln();
            (1.2 + rarity * rarity).powf(0.5)
        };
        let masses = df
            .into_iter()
            .map(|(word, freq)| (word.clone(), mass(freq)))
            .collect();
        Self {
            transducer: SU2TriBandTransducerV6::new(channels, 101),
            masses,
            oov: mass(0),
            fast,
        }
    }

    fn term(&self, word: &str) -> Term {
        let d = self.transducer.dim;
        let mut bands = empty(d);
        let [c, b, m] = &mut bands;
        if self.fast {
            self.transducer.wilson_path_into(word.as_bytes(), c);
        } else {
            self.transducer
                .uncached_into(word, c, b, m, &mut vec![0.; 2 * d]);
        }
        Term {
            bands,
            mass: self.masses.get(word).copied().unwrap_or(self.oov),
        }
    }

    fn field(&self, tokens: &[String], check: Check<'_>) -> Work<Bands> {
        let mut counts = BTreeMap::new();
        for word in tokens {
            *counts.entry(word).or_insert(0usize) += 1;
        }
        let mut out = empty(self.transducer.dim);
        for (i, (word, tf)) in counts.into_iter().enumerate() {
            if i % 32 == 0 {
                check()?;
            }
            let term = self.term(word);
            let w = term.mass * (1. + (tf as f64).ln());
            for (dst, src) in out.iter_mut().zip(term.bands) {
                axpy_f64(dst, &src, w);
            }
        }
        for band in &mut out {
            normalize(band);
        }
        Ok(out)
    }
}

impl TriBandEngine {
    fn build(
        texts: &[String],
        seconds: &[f64],
        q: &str,
        channels: usize,
        fast: bool,
        check: Check<'_>,
    ) -> Work<Self> {
        let mut docs = Vec::new();
        for text in texts {
            check()?;
            docs.push(tokenize_clean(text));
        }
        check()?;
        let encoder = Encoder::new(channels, &docs, fast);
        let dim = encoder.transducer.dim;
        let mut query = Vec::new();
        for word in tokenize_unique_ordered(q) {
            check()?;
            query.push(encoder.term(&word));
        }
        let mut turns = Vec::new();
        for (tokens, &seconds) in docs.into_iter().zip(seconds) {
            check()?;
            let phi = encoder.field(&tokens, check)?;
            let mut packets = Vec::new();
            if !fast && tokens.len() > 56 {
                for patch in split_wave_packets(&tokens, 56, 36) {
                    packets.push(encoder.field(&patch, check)?);
                }
            }
            turns.push(Turn {
                phi,
                packets,
                seconds,
                session: 0,
            });
        }
        let mut engine = Self {
            turns,
            query,
            dim,
            adj: vec![vec![]; texts.len()],
            pairs: vec![],
        };
        if !fast {
            engine.connect();
        }
        Ok(engine)
    }

    fn connect(&mut self) {
        let mut order: Vec<_> = (0..self.turns.len()).collect();
        order.sort_by(|&a, &b| self.turns[a].seconds.total_cmp(&self.turns[b].seconds));
        let mut session = 0;
        for pair in order.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if self.turns[b].seconds - self.turns[a].seconds > 3600. {
                session += 1;
            } else {
                self.pairs.push((a, b));
                self.adj[a].push((b, 1.));
                self.adj[b].push((a, 1.));
            }
            self.turns[b].session = session;
        }
        for row in &mut self.adj {
            let degree = row.len() as f64;
            for (_, w) in row {
                *w /= degree;
            }
        }
    }

    fn seeded_ref(&self, scores: &mut [f64], seeds: &[usize]) {
        let high = peak(scores);
        for &i in seeds {
            scores[i] = high;
            for &(j, w) in &self.adj[i] {
                scores[j] = high.min(scores[j] + 0.35 * w * high);
            }
        }
    }

    fn retrieve_reuse(
        &self,
        name: &Name,
        seeds: &[usize],
        k: usize,
        check: Check<'_>,
    ) -> Work<Hits> {
        check()?;
        if self.query.is_empty() {
            return Ok(vec![]);
        }
        let n = self.turns.len();
        if *name == arms::PHYSICS_FAST {
            let scores = self.fast_reuse(check)?;
            return Ok(physics_result_to_arm_rows(top(&scores, k), &scores));
        }
        let valid = if *name == arms::PHYSICS_SLEEP && (4..=2048).contains(&n) {
            self.sleep_query(k, check)?
        } else {
            vec![true; n]
        };
        check()?;
        let (ir, uv, sharp) = self.retrieve_encoded(&valid, check)?;
        let mut scores = self.propagate(ir, &uv, sharp, &valid, check)?;
        // Only packing consumes this vector. Delay it until after seeding
        // rather than packing once and discarding that first selection.
        if *name == arms::PHYSICS_SEEDED {
            self.seeded_ref(&mut scores, seeds);
        }
        let chosen = self.explicit_pack(&scores, sharp, k, &valid, check)?;
        Ok(physics_result_to_arm_rows(chosen, &scores))
    }
}

pub(super) fn search(
    name: &Name,
    asked: &ArmAsked,
    texts: &[String],
    seconds: &[f64],
    seeds: &[usize],
    k: usize,
    check: Check<'_>,
) -> Work<Hits> {
    let channels = option(asked, "channels", 64, 16, 128);
    let engine = TriBandEngine::build(
        texts,
        seconds,
        &asked.question,
        channels,
        *name == arms::PHYSICS_FAST,
        check,
    )?;
    engine.retrieve_reuse(name, seeds, k, check)
}

fn top(scores: &[f64], k: usize) -> Vec<usize> {
    let mut ids: Vec<_> = (0..scores.len()).collect();
    ids.sort_unstable_by(|&a, &b| scores[b].total_cmp(&scores[a]).then(a.cmp(&b)));
    ids.truncate(k);
    ids
}
fn peak(scores: &[f64]) -> f64 {
    scores.iter().copied().fold(0., f64::max)
}
fn scale(scores: &mut [f64]) {
    let high = peak(scores);
    if high > 1e-12 {
        for x in scores {
            *x /= high;
        }
    }
}

pub fn spread(values: &[f64]) -> Option<(f64, f64)> {
    if values.len() <= 1 {
        return None;
    }
    let mean = values.iter().sum::<f64>() / values.len() as f64;
    let variance = values
        .iter()
        .map(|value| (value - mean) * (value - mean))
        .sum::<f64>()
        / values.len() as f64;
    let stddev = variance.sqrt();
    (stddev > f64::EPSILON).then_some((mean, stddev))
}
fn physics_result_to_arm_rows(chosen: Vec<usize>, scores: &[f64]) -> Hits {
    let values: Vec<_> = chosen.iter().map(|&i| scores[i]).collect();
    let (mean, sd) = spread(&values).unwrap_or((values.first().copied().unwrap_or_default(), 1.0));
    ordered_scores(
        chosen,
        values
            .iter()
            .map(|s| 0.12 * ((s - mean) / sd.max(1e-9)).clamp(-2.5, 4.)),
    )
}

#[test]
fn sleep_consolidates_related_turns_before_retrieving_members() {
    let q = "Kyoto ceramic press";
    let mut docs = vec![q.to_owned(); 5];
    docs.push("alpine weather bulletin".into());
    let engine = TriBandEngine::build(
        &docs,
        &[0., 1., 2., 3., 4., 9000.],
        q,
        64,
        false,
        &|| Ok(()),
    )
    .unwrap();
    let valleys = engine.sleep_renormalize(&|| Ok(())).unwrap();
    assert_eq!(valleys.len(), 1);
    assert_eq!(valleys[0].members.len(), 5);
    let hits = engine
        .retrieve_reuse(&arms::PHYSICS_SLEEP, &[], 6, &|| Ok(()))
        .unwrap();
    assert_eq!(hits.len(), 5);
    assert!(hits.iter().all(|(i, _)| *i < 5));
}
