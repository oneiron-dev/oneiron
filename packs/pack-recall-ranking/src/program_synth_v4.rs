//! Combine the evidence from the legs that actually ran. All statistics, including the
//! document frequencies and the session boundaries, belong to this one view of the rows.

mod coverage;
mod language;

use crate::blocks::{Said, ordered};
use crate::plan::{
    BlockStep, Decision, Found, Leg, Next, Operation, ProgramAsked, Ranked, RowAsked,
};
use core_pack_api::base::register::Name;
use language::{Intent, Lexical};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) struct ProgramSynthV4<'a> {
    rows: usize,
    tokens: u64,
    rank_k: f64,
    missing_z: f64,
    z_min: f64,
    z_max: f64,
    rm_max: f64,
    r2_enabled: bool,
    r2_margin_thresh: f64,
    r2_lex_weak_thresh: f64,
    r2_trigger_multi: bool,
    r2_legs: Option<Vec<Leg>>,
    submodular_enabled: bool,
    submodular_top_k: usize,
    submodular_lambda_order: f64,
    submodular_lambda_summary: f64,
    submodular_lambda_multi: f64,
    submodular_tau_order: f64,
    submodular_tau_default: f64,
    stop_words: BTreeSet<&'a str>,
    weights: BTreeMap<&'a str, [f64; 3]>,
    groups: [Vec<&'a str>; 4],
    primary: Primary<'a>,
    f: Features,
}

// Keep the whitelist and the names used in the score identical. Unset weights contribute zero.
macro_rules! features {
    ($($key:ident),+ $(,)?) => {
        struct Features { $($key: f64,)+ }

        impl Features {
            fn read(step: &BlockStep, said: &mut Said<'_>) -> Result<Self, String> {
                let mut weight = |key: &str| {
                    if step.values.contains_key(key) {
                        said.number(key, -100.0..=100.0)
                    } else {
                        Ok(0.0)
                    }
                };
                Ok(Self { $($key: weight(concat!("f.", stringify!($key)))?,)+ })
            }
        }
    };
}

features! {
    coh_lex_pemb, coh_lex_ptri, coh_pemb_ppr, coh_ridge_lemma, coh_ptri_graph,
    coh_lemma_maxsim, coh_maxsim_ppr, coh_span_prf, coh_dfr_subword, coh_dfr_span,
    coh_rm3_gar, coh_gar_ppr, modality_support, cosine_ghost, top3_consensus, max_arm_rm,
    lex_idf_cov, lex_rare1_hit, lex_rare2_hit, lex_bigram_idf, lex_head_tri, lex_len_factor,
    doc_is_short, doc_is_long, doc_has_directive, doc_has_pref, doc_has_date_metric,
    ix_order_x_short, ix_order_x_date, ix_summary_x_long, ix_pref_x_dirpref, ix_when_x_dir,
    ix_multi_x_short, conv_is_user, conv_is_asst, conv_has_qty, ix_asst_voice_x_asst,
    ix_user_voice_x_user, ix_qty_x_hasqty, ix_summary_x_asst, ix_lexweak_x_rm3,
    ix_lexweak_x_gar, ix_lexweak_x_prf, ix_rare1_x_span,
}

struct Primary<'a> {
    lex: &'a str,
    emb: &'a str,
    ptri: &'a str,
    ppr: &'a str,
    ridge: &'a str,
    lemma: &'a str,
    maxsim: &'a str,
    span: &'a str,
    prf: &'a str,
    dfr: &'a str,
    subword: &'a str,
    rm3: &'a str,
    gar: &'a str,
    vector: &'a str,
}

impl<'a> Primary<'a> {
    fn read(said: &mut Said<'a>) -> Result<Self, String> {
        let mut role = |key: &str| match said.optional_text(key) {
            None => Ok(""), // No Leg::name() is empty.
            Some(name) if !name.is_empty() && !name.contains(char::is_whitespace) => Ok(name),
            Some(_) => Err(format!("{key} names a single leg")),
        };
        Ok(Self {
            lex: role("leg.lex_primary")?,
            emb: role("leg.emb_primary")?,
            ptri: role("leg.ptri_primary")?,
            ppr: role("leg.ppr_primary")?,
            ridge: role("leg.ridge_primary")?,
            lemma: role("leg.lemma_primary")?,
            maxsim: role("leg.maxsim_primary")?,
            span: role("leg.span_primary")?,
            prf: role("leg.prf_primary")?,
            dfr: role("leg.dfr_primary")?,
            subword: role("leg.subword_primary")?,
            rm3: role("leg.rm3_primary")?,
            gar: role("leg.gar_primary")?,
            vector: role("leg.vector_primary")?,
        })
    }
}

fn expansion(text: &str) -> Result<Vec<Leg>, String> {
    let mut names = BTreeSet::new();
    let mut legs = Vec::new();
    for entry in text.split_whitespace() {
        let invalid = || format!("r2_legs expects name=verb:rows (1..=1000), not {entry:?}");
        let (named, read) = entry.split_once('=').ok_or_else(invalid)?;
        let (verb, count) = read.split_once(':').ok_or_else(invalid)?;
        Name::parse(named).map_err(|_| invalid())?;
        let read = Name::parse(verb).map_err(|_| invalid())?;
        let rows = count
            .parse::<u32>()
            .ok()
            .filter(|n| (1..=1000).contains(n))
            .ok_or_else(invalid)?;
        if !names.insert(named) {
            return Err(format!("r2_legs names {named} twice"));
        }
        legs.push(Leg {
            named: named.into(),
            rows: Some(rows),
            ..Leg::from(read)
        });
    }
    if legs.is_empty() {
        return Err("r2_legs must name at least one leg".into());
    }
    Ok(legs)
}

impl<'a> ProgramSynthV4<'a> {
    pub(crate) fn of(step: &'a BlockStep) -> Result<Self, String> {
        let mut said = Said::new(step);
        let z_min = said.number("z_min", -20.0..=20.0)?;
        let z_max = said.number("z_max", -20.0..=20.0)?;
        if z_min >= z_max {
            return Err("z_min must be less than z_max".into());
        }
        let mut weights = BTreeMap::new();
        for key in step.values.keys() {
            let Some((kind, name)) = key.split_once('.') else {
                continue;
            };
            let i = match kind {
                "z" => 0,
                "rm" => 1,
                "rr" => 2,
                _ => continue,
            };
            if name.is_empty() {
                return Err(format!("{key} must name a leg"));
            }
            weights.entry(name).or_insert([0.0; 3])[i] = said.number(key, -100.0..=100.0)?;
        }
        let groups = ["group.lex", "group.embed", "group.phys", "group.graph"].map(|key| {
            said.optional_text(key)
                .unwrap_or_default()
                .split_whitespace()
                .collect()
        });
        let stop_words: BTreeSet<_> = said
            .optional_text("stop_words")
            .unwrap_or_default()
            .split_whitespace()
            .collect();
        if stop_words.iter().any(|w| w.to_lowercase() != *w) {
            return Err("stop_words must be lowercase".into());
        }
        let mut flag = |key| {
            said.text(key)?
                .parse::<bool>()
                .map_err(|_| format!("{key} must be true or false"))
        };
        let config = Self {
            r2_enabled: flag("r2_enabled")?,
            r2_trigger_multi: flag("r2_trigger_multi")?,
            submodular_enabled: flag("submodular_enabled")?,
            rows: said.count("rows", 1..=1000)?,
            tokens: said.count("tokens", 0..=u32::MAX)? as u64,
            rank_k: said.number("rank_k", 0.1..=1000.0)?,
            missing_z: said.number("missing_z", -10.0..=0.0)?,
            z_min,
            z_max,
            rm_max: said.number("rm_max", 0.1..=10.0)?,
            r2_margin_thresh: said.number("r2_margin_thresh", 0.0..=100.0)?,
            r2_lex_weak_thresh: said.number("r2_lex_weak_thresh", 0.0..=100.0)?,
            r2_legs: said.optional_text("r2_legs").map(expansion).transpose()?,
            submodular_top_k: said.count("submodular_top_k", 1..=200)?,
            submodular_lambda_order: said.number("submodular_lambda_order", 0.0..=20.0)?,
            submodular_lambda_summary: said.number("submodular_lambda_summary", 0.0..=20.0)?,
            submodular_lambda_multi: said.number("submodular_lambda_multi", 0.0..=20.0)?,
            submodular_tau_order: said.number("submodular_tau_order", 0.05..=20.0)?,
            submodular_tau_default: said.number("submodular_tau_default", 0.05..=20.0)?,
            stop_words,
            weights,
            groups,
            primary: Primary::read(&mut said)?,
            f: Features::read(step, &mut said)?,
        };
        said.finish()?;
        Ok(config)
    }
}

fn flag(value: bool) -> f64 {
    f64::from(u8::from(value))
}

struct Stats {
    mean: f64,
    sd: f64,
    top: f64,
    sharpness: f64,
}

impl Stats {
    fn of(scores: &[f64]) -> Self {
        let n = scores.len().max(1) as f64;
        let mean = scores.iter().sum::<f64>() / n;
        let variance = scores.iter().map(|s| (s - mean).powi(2)).sum::<f64>() / n;
        let sd = variance.sqrt();
        let sd = if scores.len() < 2 || sd < 1e-9 {
            1.0
        } else {
            sd
        };
        let (mut top, mut second) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
        for &s in scores {
            if s > top {
                second = top;
                top = s;
            } else if s > second {
                second = s;
            }
        }
        // A lone hit competes with no evidence, not an infinite margin.
        let top = if scores.is_empty() { 0.0 } else { top };
        let second = if scores.len() < 2 { 0.0 } else { second };
        let sharpness = ((top - second) / sd).clamp(0.0, 3.5);
        Self {
            mean,
            sd,
            top,
            sharpness,
        }
    }
}

fn active(rows: &[RowAsked]) -> BTreeMap<&str, Stats> {
    let mut scores = BTreeMap::<&str, Vec<f64>>::new();
    for row in rows {
        for (name, hit) in &row.legs {
            let leg = scores.entry(name).or_default();
            if hit.score.is_finite() {
                leg.push(f64::from(hit.score));
            }
        }
    }
    scores
        .into_iter()
        .map(|(leg, scores)| (leg, Stats::of(&scores)))
        .collect()
}

#[derive(Default)]
struct Signal {
    z: f64,
    rm: f64,
    rr: f64,
    top3: bool,
}

impl ProgramSynthV4<'_> {
    fn signal(&self, leg: &Stats, hit: Option<&Found>) -> Signal {
        let Some(hit) = hit.filter(|hit| hit.score.is_finite()) else {
            return Signal {
                z: self.missing_z,
                ..Signal::default()
            };
        };
        let score = f64::from(hit.score);
        Signal {
            z: ((score - leg.mean) / leg.sd).clamp(self.z_min, self.z_max),
            rm: (score / leg.top.abs().max(1e-6)).clamp(0.0, self.rm_max),
            rr: 1.0 / (self.rank_k + f64::from(hit.rank)),
            top3: hit.rank < 3,
        }
    }

    fn score(
        &self,
        row: &RowAsked,
        stats: &BTreeMap<&str, Stats>,
        text: Lexical,
        weak: f64,
    ) -> f64 {
        let mut signals = BTreeMap::new();
        let mut raw = text.score;
        let mut top3 = 0_usize;
        let mut max_rm = 0.0_f64;
        for (&name, leg) in stats {
            let s = self.signal(leg, row.legs.get(name));
            if let Some([z, rm, rr]) = self.weights.get(name) {
                raw += z * s.z + rm * s.rm + rr * s.rr;
            }
            top3 += usize::from(s.top3);
            max_rm = max_rm.max(s.rm);
            signals.insert(name, s);
        }
        let (f, p) = (&self.f, &self.primary);
        let found = |leg: &str| signals.get(leg).is_some_and(|s| s.rr > 0.0);
        let z = |leg: &str| signals.get(leg).map_or(0.0, |s| s.z.max(0.0));
        let active = self
            .groups
            .iter()
            .filter(|g| g.iter().any(|&name| signals.contains_key(name)));
        let supported = active
            .clone()
            .filter(|g| g.iter().any(|name| z(name) > 0.0))
            .count();
        let ghost = (found(p.vector) || found(p.emb))
            && !self.groups[0].iter().any(|name| found(name))
            && text.coverage < 0.2;
        let graph = self.groups[3].iter().map(|leg| z(leg)).fold(0.0, f64::max);
        let coh = |a: &str, b: &str| (z(a) * z(b)).sqrt();
        raw + f.modality_support * supported as f64 / active.count().max(1) as f64
            + f.cosine_ghost * flag(ghost)
            + f.top3_consensus * top3 as f64 / stats.len().max(1) as f64
            + f.max_arm_rm * max_rm
            + f.coh_lex_pemb * coh(p.lex, p.emb)
            + f.coh_lex_ptri * coh(p.lex, p.ptri)
            + f.coh_pemb_ppr * coh(p.emb, p.ppr)
            + f.coh_ridge_lemma * coh(p.ridge, p.lemma)
            + f.coh_ptri_graph * (z(p.ptri) * graph).sqrt()
            + f.coh_lemma_maxsim * coh(p.lemma, p.maxsim)
            + f.coh_maxsim_ppr * coh(p.maxsim, p.ppr)
            + f.coh_span_prf * coh(p.span, p.prf)
            + f.coh_dfr_subword * coh(p.dfr, p.subword)
            + f.coh_dfr_span * coh(p.dfr, p.span)
            + f.coh_rm3_gar * coh(p.rm3, p.gar)
            + f.coh_gar_ppr * coh(p.gar, p.ppr)
            + f.ix_lexweak_x_rm3 * weak * z(p.rm3)
            + f.ix_lexweak_x_gar * weak * z(p.gar)
            + f.ix_lexweak_x_prf * weak * z(p.prf)
            + f.ix_rare1_x_span * flag(text.rare1) * z(p.span)
    }

    pub(crate) fn decide(&self, told: &ProgramAsked) -> Decision {
        if told.rows.is_empty() {
            return ordered(told, self.tokens, Vec::new());
        }
        let stats = active(&told.rows);
        let sharp = stats.get(self.primary.lex).map_or(0.0, |leg| leg.sharpness);
        let weak = (1.0 - sharp / 1.5).clamp(0.0, 1.0);
        let intent = Intent::of(&told.question);
        let lexical = self.lexical(told, &intent);
        let mut scored: Vec<_> = told
            .rows
            .iter()
            .zip(lexical)
            .map(|(row, text)| (row, self.score(row, &stats, text, weak)))
            .collect();
        scored.sort_unstable_by(|(a, x), (b, y)| y.total_cmp(x).then(a.n.cmp(&b.n)));
        let margin = scored
            .get(1)
            .map_or(f64::INFINITY, |second| scored[0].1 - second.1);
        let again = told.round == 1
            && self.r2_enabled
            && (margin < self.r2_margin_thresh
                || sharp < self.r2_lex_weak_thresh
                || self.r2_trigger_multi && intent.spans_sessions());
        // Keep scores attached to places, even if coverage changes the occupants. The
        // transform is positive and increasing on both sides of zero.
        let mut ranked: Vec<_> = scored
            .iter()
            .map(|(row, score)| Ranked {
                row: row.n,
                score: if *score < 0.0 {
                    1.0 / (1.0 - score)
                } else {
                    1.0 + score
                } as f32,
                at: None,
                span: None,
            })
            .collect();
        if again {
            // Order is also a filter: no row may drop out before the next gather.
            return Decision {
                operations: vec![Operation::Order { rows: ranked }],
                next: Next::Again {
                    gather: self.r2_legs.clone(),
                },
            };
        }
        if self.submodular_enabled && intent.spans_sessions() && scored.len() > 3 {
            self.cover(&intent, &scored, &mut ranked);
        }
        ranked.truncate(self.rows);
        ordered(told, self.tokens, ranked)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks;
    use crate::plan::{Process, shipped};
    use core_pack_api::rows::scope::Place;
    use proptest::prelude::*;

    fn step() -> BlockStep {
        let plan = shipped("program_synth_v4").unwrap();
        let Process::Block(step) = &plan.rounds[0].process else {
            unreachable!()
        };
        step.clone()
    }

    // Isolate the signals under test from the other weights of the shipped plan.
    fn only(values: &[(&str, &str)]) -> BlockStep {
        let mut block = step();
        block.values.retain(|k, _| !k.contains('.'));
        block
            .values
            .extend(values.iter().map(|&(k, v)| (k.to_owned(), v.to_owned())));
        block
    }

    fn asked(question: &str, texts: &[&str]) -> ProgramAsked {
        let place = Place::whole_world(proofs_host::seats::id("shown"));
        let rows = (0..)
            .zip(texts)
            .map(|(n, &text)| RowAsked {
                n,
                place,
                kind: core_memory::shapes::KIND_RECORD,
                text: text.into(),
                learned: 0,
                occurred: None,
                fields: BTreeMap::new(),
                legs: BTreeMap::new(),
            })
            .collect();
        ProgramAsked {
            question: question.into(),
            round: 1,
            now_ms: 0,
            values: BTreeMap::new(),
            rows,
            reader_tokens: None,
        }
    }

    fn hit(row: &mut RowAsked, leg: &str, rank: u32, score: f32) {
        row.legs.insert(
            leg.into(),
            Found {
                rank,
                score,
                span: None,
            },
        );
    }

    fn order(decision: &Decision) -> &[Ranked] {
        match &decision.operations[0] {
            Operation::Order { rows } => rows,
            Operation::Cut { rows: Some(0) } => &[],
            other => panic!("unexpected {other:?}"),
        }
    }

    fn ids(decision: &Decision) -> Vec<u32> {
        order(decision).iter().map(|r| r.row).collect()
    }

    fn monotone(rows: &[Ranked]) -> bool {
        rows.iter().all(|r| r.score.is_finite() && r.score > 0.0)
            && rows.windows(2).all(|w| w[0].score >= w[1].score)
    }

    #[test]
    fn invalid_controls_are_rejected_before_scoring() {
        for key in step()
            .values
            .keys()
            .filter(|k| !k.contains('.') && *k != "stop_words")
        {
            let mut bad = step();
            bad.values.remove(key);
            assert!(blocks::check(&bad).is_err(), "missing {key}");
        }
        for (key, value) in [
            ("tokens", "4294967296"),
            ("rows", "0"),
            ("rank_k", "NaN"),
            ("z_min", "4"),
            ("z_max", "-2.5"),
            ("missing_z", "0.1"),
            ("rm_max", "inf"),
            ("submodular_top_k", "201"),
            ("submodular_tau_order", "0"),
            ("z.", "1"),
            ("rr.x", "101"),
            ("rm.x", "NaN"),
            ("f.coh_gar_ppr", "-inf"),
            ("leg.lex_primary", "a b"),
            ("stop_words", "UPPER"),
            ("r2_enabled", "1"),
            ("r2_trigger_multi", "yes"),
            ("submodular_enabled", "False"),
            ("r2_legs", ""),
            ("r2_legs", "x:10"),
            ("r2_legs", "a=bad..name:10"),
            ("r2_legs", "a=read:1 a=other:10"),
            ("r2_legs", "=read:3"),
            ("r2_legs", "a=read:0"),
            ("r2_legs", "a=read:1001"),
            ("f.unheard", "0"),
            ("group.other", "a"),
            ("leg.no_primary", "a"),
            ("extra", ""),
        ] {
            let mut bad = step();
            bad.values.insert(key.into(), value.into());
            assert!(blocks::check(&bad).is_err(), "{key}={value}");
        }
    }

    #[test]
    fn coherence_rewards_joint_positive_evidence_not_just_a_high_single_score() {
        let step = only(&[
            ("leg.lex_primary", "a"),
            ("leg.emb_primary", "b"),
            ("f.coh_lex_pemb", "1"),
        ]);
        let mut told = asked("", &["", "", ""]);
        hit(&mut told.rows[0], "a", 0, 10.0);
        hit(&mut told.rows[1], "a", 1, 9.0);
        hit(&mut told.rows[1], "b", 0, 8.0);
        hit(&mut told.rows[2], "a", 2, 1.0);
        hit(&mut told.rows[2], "b", 1, 2.0);
        assert_eq!(ids(&blocks::decide(&step, &told).unwrap()), [1, 0, 2]);
    }

    #[test]
    fn a_vector_hit_needs_lexical_evidence_to_escape_the_ghost_penalty() {
        let step = only(&[
            ("leg.vector_primary", "v"),
            ("group.lex", "l"),
            ("f.cosine_ghost", "-2"),
        ]);
        let mut told = asked("orchids", &["toolbox", "orchid", "planter"]);
        for row in &mut told.rows {
            hit(row, "v", 0, 0.9);
        }
        hit(&mut told.rows[2], "l", 0, 0.1);
        assert_eq!(ids(&blocks::decide(&step, &told).unwrap()), [1, 2, 0]);
    }

    #[test]
    fn absent_legs_do_not_dilute_consensus_or_change_ties() {
        let mut step = only(&[
            ("group.lex", "a"),
            ("f.modality_support", "1"),
            ("f.top3_consensus", "1"),
        ]);
        let mut told = asked("", &["", "", ""]);
        hit(&mut told.rows[0], "a", 0, 2.0);
        hit(&mut told.rows[1], "a", 1, 1.0);
        hit(&mut told.rows[2], "a", 2, 1.0);
        told.rows.reverse();
        let before = blocks::decide(&step, &told).unwrap();
        assert_eq!(ids(&before), [0, 1, 2]);
        assert!(order(&before)[0].score > order(&before)[1].score);
        step.values.insert("z.absent".into(), "100".into());
        step.values.insert("group.graph".into(), "absent".into());
        assert_eq!(blocks::decide(&step, &told).unwrap(), before);
    }

    #[test]
    fn rare_terms_and_ordered_pairs_count_after_inflection_and_stop_removal() {
        let step = only(&[("f.lex_rare1_hit", "1"), ("f.lex_bigram_idf", "1")]);
        let told = asked(
            "running the cafés",
            &["run", "cafés run", "run CAFÉS", "run"],
        );
        assert_eq!(ids(&blocks::decide(&step, &told).unwrap()), [2, 1, 0, 3]);
    }

    #[test]
    fn advice_and_quantity_cues_respect_the_speaker_shown() {
        let step = only(&[("f.ix_asst_voice_x_asst", "1"), ("f.ix_qty_x_hasqty", "1")]);
        let mut told = asked(
            "how many did you suggest?",
            &["user: 5", "assistant: several", "5"],
        );
        told.rows[2]
            .fields
            .insert("role".into(), "assistant".into());
        assert_eq!(ids(&blocks::decide(&step, &told).unwrap())[0], 2);
    }

    #[test]
    fn expand_only_when_needed_and_keep_every_candidate_until_return() {
        let mut step = only(&[("leg.lex_primary", "a"), ("rm.a", "2"), ("rows", "1")]);
        let mut told = asked("quartz", &["a", "b"]);
        hit(&mut told.rows[0], "a", 1, 1.0);
        hit(&mut told.rows[1], "a", 0, 10.0);
        let confident = blocks::decide(&step, &told).unwrap();
        assert_eq!(confident.next, Next::Return);
        assert_eq!(ids(&confident), [1]);

        let again = |step: &BlockStep, told: &ProgramAsked| {
            let d = blocks::decide(step, told).unwrap();
            assert!(matches!(d.operations.as_slice(), [Operation::Order { .. }]));
            assert_eq!(ids(&d), [1, 0]);
            assert!(monotone(order(&d)));
            d.next
        };
        told.question = "compare all samples".into();
        assert_eq!(again(&step, &told), Next::Again { gather: None });
        told.question = "quartz".into();
        step.values.insert("r2_lex_weak_thresh".into(), "0".into());
        hit(&mut told.rows[0], "a", 1, 9.9);
        assert_eq!(again(&step, &told), Next::Again { gather: None });

        step.values.insert("r2_margin_thresh".into(), "0".into());
        step.values.insert("r2_lex_weak_thresh".into(), "1".into());
        step.values
            .insert("r2_legs".into(), "more=recall.arm.words:7".into());
        told.rows[0].legs.clear();
        hit(&mut told.rows[1], "a", 0, 0.1);
        let Next::Again { gather: Some(legs) } = again(&step, &told) else {
            panic!("custom gather")
        };
        assert_eq!(
            (legs[0].name(), &legs[0].read, legs[0].rows),
            ("more", &crate::arms::WORDS, Some(7))
        );
        told.round = 2;
        let last = blocks::decide(&step, &told).unwrap();
        assert_eq!(last.next, Next::Return);
        assert_eq!(ids(&last), [1]);
    }

    #[test]
    fn chronological_coverage_spreads_the_prefix_only_when_sessions_are_known() {
        let step = only(&[("rm.a", "1"), ("submodular_top_k", "2")]);
        let mut told = asked("timeline", &["", "", "", ""]);
        told.round = 2;
        for (rank, row) in (0..).zip(&mut told.rows) {
            hit(row, "a", rank, 10.0 - rank as f32);
        }
        let raw = blocks::decide(&step, &told).unwrap();
        assert_eq!(ids(&raw), [0, 1, 2, 3]);
        told.rows[3].occurred = Some(4_000_000);
        let spread = blocks::decide(&step, &told).unwrap();
        assert_eq!(ids(&spread), [0, 3, 1, 2]);
        assert!(monotone(order(&spread)));
        for row in &mut told.rows {
            let session = if row.n == 2 { "b" } else { "a" };
            row.fields.insert("session_id".into(), session.into());
        }
        assert_eq!(ids(&blocks::decide(&step, &told).unwrap()), [0, 2, 1, 3]);
        told.question = "quartz".into();
        assert_eq!(blocks::decide(&step, &told).unwrap(), raw);
    }

    proptest! {
        #[test]
        fn decisions_are_bounded_orders(
            question in ".{0,80}", round in prop_oneof![Just(1u32), Just(2), any::<u32>()],
            docs in prop::collection::vec((".{0,100}", any::<u32>(), any::<f32>(), any::<u64>()), 0..30),
        ) {
            let texts: Vec<_> = docs.iter().map(|d| d.0.as_str()).collect();
            let mut told = asked(&question, &texts);
            told.round = round;
            let plan = shipped("program_synth_v4").unwrap();
            for (row, (_, subset, score, time)) in told.rows.iter_mut().zip(docs) {
                row.learned = time;
                for (i, leg) in plan.rounds.iter().flat_map(|r| &r.gather).enumerate() {
                    if subset & (1 << i) != 0 {
                        let rank = row.n;
                        hit(row, leg.name(), rank, score);
                    }
                }
            }
            let step = step();
            let d = blocks::decide(&step, &told).unwrap();
            prop_assert_eq!(d.check(), Ok(()));
            prop_assert!(round == 1 && !told.rows.is_empty() || d.next == Next::Return);
            let rows = order(&d);
            let unique: BTreeSet<_> = rows.iter().map(|r| r.row).collect();
            prop_assert_eq!(rows.len(), unique.len());
            prop_assert!(unique.iter().all(|&n| (n as usize) < told.rows.len()));
            let limit = step.values["rows"].parse::<usize>().unwrap();
            let count = if d.next == Next::Return {
                limit.min(told.rows.len())
            } else {
                told.rows.len()
            };
            prop_assert_eq!(rows.len(), count);
            prop_assert!(monotone(rows));
        }
    }
}
