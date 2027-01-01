use crate::MemoryGraph;
use crate::terms::phrase_matcher;
use std::collections::BTreeMap;

pub(crate) fn millis(seconds: &[u64], n: usize) -> Vec<u64> {
    (0..n)
        .map(|i| {
            seconds
                .get(i)
                .copied()
                .unwrap_or_default()
                .saturating_mul(1000)
        })
        .collect()
}

// IDs follow RowKey, not the clock. Keep that tie-breaker even when a
// temporal algorithm needs to walk in a different order.
pub(crate) fn chronology(times: &[u64], active: &[bool]) -> Vec<usize> {
    let mut order: Vec<_> = (0..times.len()).filter(|&i| active[i]).collect();
    order.sort_unstable_by_key(|&i| (times[i], i));
    order
}

fn query_intent_flags(question: &str) -> (bool, bool) {
    let q = question.to_lowercase();
    let asks = phrase_matcher(&q);
    let order = asks(&[
        "order in which",
        "in order",
        "chronolog",
        "walk me through",
        "brought up different",
        "sequence of",
        "timeline",
        "progression",
    ]);
    let summary = !order
        && asks(&[
            "summary",
            "summarize",
            "over time",
            "past few months",
            "throughout our",
            "progressed",
        ]);
    (order, summary)
}

pub(crate) const MONTHS: &[&str] = &[
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

pub(crate) const SHORT_USER_CHARS: usize = 420;

pub(crate) fn directive_flags(lower: &str) -> (bool, bool) {
    let mentions = phrase_matcher(lower);
    let directive = lower.starts_with("always ")
        || lower.starts_with("never ")
        || mentions(&[
            "always use ",
            "always format ",
            "always maintain ",
            "when i ask about ",
            "from now on",
            "make sure to always",
        ]);
    let preference = mentions(&[
        "i prefer",
        "my preference",
        "rather than",
        "prefer using",
        "prefer editing",
    ]);
    (directive, preference)
}

/// Return indicators for short text, long text, directives, preferences and dates or quantities,
/// followed by the normalized position in the visible corpus.
pub fn doc_structural_features(text: &str, idx: usize, n_docs: usize) -> [f64; 6] {
    let char_len = text.chars().count();
    let lower = text.to_lowercase();
    let mentions = phrase_matcher(&lower);
    let (directive, preference) = directive_flags(&lower);
    let has_date_or_metric = text.bytes().any(|b| b.is_ascii_digit())
        && (mentions(&["202", "%", "$"]) || mentions(MONTHS));
    let epoch_pos = if n_docs > 1 {
        (idx as f64) / ((n_docs - 1) as f64)
    } else {
        0.5
    };
    [
        f64::from(char_len <= SHORT_USER_CHARS),
        f64::from(char_len >= 900),
        f64::from(directive),
        f64::from(preference),
        f64::from(has_date_or_metric),
        epoch_pos,
    ]
}

/// Spread positive evidence across the timeline so a dense conversation cannot crowd out earlier
/// milestones.
pub fn run_temporal_strata_ppr(
    question: &str,
    texts: &[String],
    base_scores: &[(usize, f32)],
    ppr_scores: &[(usize, f32)],
    mem_graph: &MemoryGraph,
    rows: usize,
) -> Vec<(usize, f32)> {
    run_temporal_strata_ppr_excluding(
        question,
        texts,
        base_scores,
        ppr_scores,
        mem_graph,
        &[],
        rows,
    )
}

pub(crate) fn run_temporal_strata_ppr_excluding(
    question: &str,
    texts: &[String],
    base_scores: &[(usize, f32)],
    ppr_scores: &[(usize, f32)],
    mem_graph: &MemoryGraph,
    excluded: &[usize],
    rows: usize,
) -> Vec<(usize, f32)> {
    let n = texts.len().min(mem_graph.n);
    if rows == 0 || n == 0 {
        return Vec::new();
    }
    let order = chronology(&mem_graph.timestamps[..n], &mem_graph.active);
    let mut position = vec![0; n];
    for (pos, &id) in order.iter().enumerate() {
        position[id] = pos;
    }
    if order.is_empty() || !mem_graph.has_time_spread {
        return Vec::new();
    }
    let mut is_excluded = vec![false; n];
    for &id in excluded {
        if id < n {
            is_excluded[id] = true;
        }
    }
    let (asks_order, asks_summary) = query_intent_flags(question);

    let mut score_map: BTreeMap<usize, f64> = BTreeMap::new();
    let max_b = base_scores
        .iter()
        .filter(|&&(i, s)| {
            i < n && mem_graph.active[i] && !is_excluded[i] && s.is_finite() && s > 0.0
        })
        .fold(0.0_f64, |m, &(_, s)| m.max(f64::from(s)))
        .max(1e-6);
    let max_p = ppr_scores
        .iter()
        .filter(|&&(i, s)| {
            i < n && mem_graph.active[i] && !is_excluded[i] && s.is_finite() && s > 0.0
        })
        .fold(0.0_f64, |m, &(_, s)| m.max(f64::from(s)))
        .max(1e-6);
    for &(id, s) in base_scores {
        if id < n && mem_graph.active[id] && !is_excluded[id] && s.is_finite() && s > 0.0 {
            *score_map.entry(id).or_insert(0.0) += 0.58 * (f64::from(s) / max_b);
        }
    }
    for &(id, s) in ppr_scores {
        if id < n && mem_graph.active[id] && !is_excluded[id] && s.is_finite() && s > 0.0 {
            *score_map.entry(id).or_insert(0.0) += 0.42 * (f64::from(s) / max_p);
        }
    }

    // Only positive, active, non-excluded evidence entered the map. Metadata
    // can adjust that evidence, but cannot supply a candidate of its own.
    let all_scored = score_map
        .into_iter()
        .map(|(i, mut s)| {
            let sf = doc_structural_features(&texts[i], position[i], order.len());
            if asks_order {
                s *= if sf[0] > 0.5 { 1.85 } else { 0.30 };
                s += 0.22 * sf[4] * sf[0];
            } else if asks_summary {
                s *= if sf[1] > 0.5 { 1.55 } else { 0.72 };
            } else {
                s += 0.08 * sf[4];
            }
            (i, s)
        })
        .filter(|&(_, s)| s.is_finite() && s > 1e-6);

    let n_buckets = 8usize.min(order.len());
    let mut buckets: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n_buckets];
    let bucket = |id: usize| position[id] * n_buckets / order.len();
    for (id, sc) in all_scored {
        buckets[bucket(id)].push((id, sc));
    }
    for b in &mut buckets {
        b.sort_unstable_by(|a, c| c.1.total_cmp(&a.1).then_with(|| a.0.cmp(&c.0)));
    }

    // The first two passes require a gap of at least four positions between turns.
    let mut chosen = Vec::with_capacity(rows.min(n));
    let mut picked_mask = vec![false; n];
    let mut picked_positions = Vec::new();
    let spaced =
        |id: usize, picked: &[usize]| picked.iter().all(|&p| p.abs_diff(position[id]) >= 4);
    let mut covered = vec![false; n_buckets];
    let mut cursors = vec![0usize; n_buckets];
    let mut pass = 0usize;
    while chosen.len() < rows {
        let mut pass_cands: Vec<(usize, f64)> = Vec::new();
        if pass < 2 {
            for b in &buckets {
                for &(id, sc) in b {
                    if !picked_mask[id] && spaced(id, &picked_positions) {
                        pass_cands.push((id, sc));
                        break;
                    }
                }
            }
        } else {
            for (bi, b) in buckets.iter().enumerate() {
                while cursors[bi] < b.len() && picked_mask[b[cursors[bi]].0] {
                    cursors[bi] += 1;
                }
                if let Some(&(id, sc)) = b.get(cursors[bi]) {
                    pass_cands.push((id, sc));
                    cursors[bi] += 1;
                }
            }
        }
        if pass_cands.is_empty() {
            if pass == 0 || pass >= 2 {
                break;
            }
            pass += 1;
            continue;
        }
        pass_cands.sort_unstable_by(|a, c| c.1.total_cmp(&a.1).then_with(|| a.0.cmp(&c.0)));
        if pass == 2 {
            // Backfill strata skipped for spacing before repeating a covered stratum.
            pass_cands.sort_by_key(|&(id, _)| covered[bucket(id)]);
        }
        for (id, sc) in pass_cands {
            if chosen.len() >= rows {
                break;
            }
            if pass < 2 {
                if !spaced(id, &picked_positions) {
                    continue;
                }
                picked_positions.push(position[id]);
                covered[bucket(id)] = true;
            }
            picked_mask[id] = true;
            chosen.push((id, sc as f32));
        }
        pass += 1;
    }

    // Preserve strata order without replacing evidence gaps by rank gaps.
    let mut next = 0.0_f32;
    for (_, score) in chosen.iter_mut().rev() {
        *score = score.max(next.next_up());
        next = *score;
    }
    chosen
}
