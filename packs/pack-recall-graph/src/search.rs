//! Local IDs always follow key order. Only the chronological algorithms
//! permute them; no information about a row outside this corpus is needed.
use crate::corpus::{Check, Hits, Work};
use crate::temporal::run_temporal_strata_ppr_excluding;
use crate::{
    DfrRareAnchorIndex, LemmaSpanIndex, MemoryGraph, SessionExchangeIndex, SpeakerRole,
    SubwordMorphIndex, arms::*, run_directive_rule_arm, run_gar_corpus_graph,
    run_rm3_lexical_round2,
};
use core_pack_api::base::register::Name;
use forms_recall_ranking::ArmAsked;
use std::collections::BTreeMap;

pub(crate) struct Corpus {
    texts: Vec<String>,
    times: Vec<u64>,
    roles: Vec<SpeakerRole>,
}

type Seeds = Vec<(usize, f64)>;

fn fuse(lists: &[(&Hits, f64)]) -> Seeds {
    let mut scores = BTreeMap::new();
    for &(hits, weight) in lists {
        for (rank, &(i, s)) in hits.iter().enumerate() {
            if s.is_finite() && s > 0.0 {
                *scores.entry(i).or_insert(0.0_f64) += weight / (5.0 + rank as f64);
            }
        }
    }
    let mut hits: Seeds = scores.into_iter().collect();
    hits.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    hits
}

struct First {
    lemma: LemmaSpanIndex,
    subword: SubwordMorphIndex,
    exact: Hits,
    morph: Hits,
    rare: Hits,
}

impl First {
    fn seeds(&self) -> Seeds {
        fuse(&[(&self.exact, 0.28), (&self.morph, 0.22), (&self.rare, 0.22)])
    }
}

impl Corpus {
    pub(crate) fn from_rows(rows: Vec<(u64, String, SpeakerRole)>) -> Self {
        let (times, texts, roles) = rows.into_iter().collect();
        Self {
            times,
            texts,
            roles,
        }
    }

    fn first(&self, q: &str, check: Check<'_>) -> Work<First> {
        let n = self.texts.len();
        check()?;
        let lemma = LemmaSpanIndex::build(&self.texts);
        check()?;
        let exact = lemma.search_lemma_fuzzy(q, n);
        check()?;
        let subword = SubwordMorphIndex::build(&self.texts);
        check()?;
        let morph = subword.search(q, n);
        let rare = self.rare(q, &lemma, &subword, check)?;
        Ok(First {
            lemma,
            subword,
            exact,
            morph,
            rare,
        })
    }

    fn rare(
        &self,
        q: &str,
        lemma: &LemmaSpanIndex,
        subword: &SubwordMorphIndex,
        check: Check<'_>,
    ) -> Work<Hits> {
        check()?;
        let dfr = DfrRareAnchorIndex::build(&self.texts, lemma);
        check()?;
        Ok(dfr
            .search_with_signals(q, lemma, subword, self.texts.len())
            .0)
    }

    pub(crate) fn search(
        self,
        name: &Name,
        asked: &ArmAsked,
        visible: &[usize],
        check: Check<'_>,
    ) -> Work<Hits> {
        let q = &asked.question;
        let n = self.texts.len();
        check()?;
        if *name == SUBWORD_NGRAM_BM25 {
            let subword = SubwordMorphIndex::build(&self.texts);
            check()?;
            return Ok(subword.search(q, n));
        }
        if *name == EXACT_LEMMA_FUZZY || *name == DIRECTIVE_RULE || *name == DFR_RARE_ANCHOR {
            let lemma = LemmaSpanIndex::build(&self.texts);
            check()?;
            if *name == EXACT_LEMMA_FUZZY {
                return Ok(lemma.search_lemma_fuzzy(q, n));
            }
            if *name == DIRECTIVE_RULE {
                return Ok(run_directive_rule_arm(
                    q,
                    &self.texts,
                    &lemma.active,
                    &lemma,
                    n,
                ));
            }
            let subword = SubwordMorphIndex::build(&self.texts);
            return self.rare(q, &lemma, &subword, check);
        }

        // Resolve and deduplicate before assigning ranks. Invisible seeds
        // cannot displace a real one or change the fallback to round one.
        let seeds: Seeds = if visible.is_empty() {
            let first = self.first(q, check)?;
            let seeds = first.seeds();
            check()?;
            if *name == SPAN_PROXIMITY {
                let pool: Vec<_> = seeds.iter().map(|x| x.0).collect();
                return Ok(first.lemma.search_span_proximity(q, &pool, n));
            }
            if *name == RM3_LEXICAL_R2 {
                return Ok(run_rm3_lexical_round2(q, &seeds, &first.subword, 6, 12, n));
            }
            seeds
        } else {
            let seeds: Seeds = visible
                .iter()
                .enumerate()
                .map(|(r, &id)| (id, 1.0 / (1.0 + r as f64)))
                .collect();
            if *name == SPAN_PROXIMITY {
                let lemma = LemmaSpanIndex::build(&self.texts);
                check()?;
                // Seeds themselves are not returnable. Include their lexical
                // neighbors in the candidate pool; score spans of the question.
                let mut candidates = std::collections::BTreeSet::new();
                for &(id, _) in &seeds {
                    for term in &lemma.doc_unique_lemmas[id] {
                        candidates.extend(lemma.lemma_postings[term].iter().map(|x| x.0));
                    }
                }
                let pool: Vec<_> = candidates.into_iter().collect();
                return Ok(lemma.search_span_proximity(q, &pool, n));
            }
            if *name == RM3_LEXICAL_R2 {
                let subword = SubwordMorphIndex::build(&self.texts);
                check()?;
                return Ok(run_rm3_lexical_round2(q, &seeds, &subword, 6, 12, n));
            }
            seeds
        };
        check()?;
        if *name == EXCHANGE_SESSION_PPR {
            let index =
                SessionExchangeIndex::from_millis(&self.texts, self.times, &self.roles, None);
            check()?;
            return Ok(index.run_exchange_session_arm(q, &seeds, n).0);
        }
        let graph = MemoryGraph::build_checked(self.texts, self.times, 256, 12, check)?;
        check()?;
        let option = |key: &str, default: f64| {
            asked
                .with
                .get(key)
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|v| v.is_finite())
                .unwrap_or(default)
        };
        if *name == GAR_CORPUS_GRAPH {
            return Ok(run_gar_corpus_graph(&graph, &seeds, n).0);
        }
        if *name == TEMPORAL_PHASE_PPR {
            return Ok(graph.run_temporal_phase_ppr(q, &seeds, n));
        }
        if *name == GRAPH_HEAT {
            return Ok(graph.run_heat_kernel(&seeds, option("tau", 1.35).clamp(0.1, 5.0), 5, n));
        }
        let alpha = option("alpha", 0.24).clamp(0.05, 0.85);
        let gamma = option("gamma", MemoryGraph::DEFAULT_GAMMA).clamp(0.0, 1.0);
        let (full, discovery) = graph.run_ppr_both_with_gamma(&seeds, alpha, gamma, 16, n);
        if *name == TEMPORAL_STRATA_PPR {
            let base: Hits = seeds.into_iter().map(|(i, s)| (i, s as f32)).collect();
            return Ok(run_temporal_strata_ppr_excluding(
                q,
                &graph.texts,
                &base,
                &full,
                &graph,
                visible,
                n,
            ));
        }
        Ok(if *name == GRAPH_PPR_DISCOVER {
            discovery
        } else {
            full
        })
    }

    // Library callers can ask for a single ranking combining both rounds.
    pub(crate) fn combined(self, q: &str, dim: usize, bg_rank: usize) -> Hits {
        let n = self.texts.len();
        let first = self.first(q, &|| Ok(())).expect("no deadline");
        let seeds = first.seeds();
        let rm3 = run_rm3_lexical_round2(q, &seeds, &first.subword, 6, 12, n);
        let sessions =
            SessionExchangeIndex::from_millis(&self.texts, self.times.clone(), &self.roles, None);
        let exchange = sessions.run_exchange_session_arm(q, &seeds, n).0;
        let graph = MemoryGraph::build_checked(self.texts, self.times, dim, bg_rank, &|| Ok(()))
            .expect("no deadline");
        let gar = run_gar_corpus_graph(&graph, &seeds, n).0;
        fuse(&[
            (&first.exact, 0.18),
            (&first.morph, 0.17),
            (&first.rare, 0.18),
            (&rm3, 0.12),
            (&gar, 0.10),
            (&exchange, 0.09),
        ])
        .into_iter()
        .map(|(id, s)| (id, s as f32))
        .collect()
    }
}
