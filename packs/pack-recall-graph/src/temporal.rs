use crate::MemoryGraph;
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

/// Detects general timeline / event-order / progression / summary / multi-session spread intents.
fn query_intent_flags(question: &str) -> [f64; 2] {
    let ql = question.to_lowercase();
    let asks_order = (ql.contains("order in which")
        || ql.contains("in order")
        || ql.contains("chronolog")
        || ql.contains("walk me through")
        || ql.contains("brought up different")
        || ql.contains("sequence of")
        || ql.contains("timeline")
        || ql.contains("progression")) as u8 as f64;
    let asks_summary = (ql.contains("summary")
        || ql.contains("summarize")
        || ql.contains("over time")
        || ql.contains("past few months")
        || ql.contains("throughout our")
        || ql.contains("progressed")) as u8 as f64;
    [asks_order, asks_summary]
}

/// General document structural cues (pure text/timestamp metadata, zero corpus leakage).
pub fn doc_structural_features(text: &str, idx: usize, n_docs: usize) -> [f64; 6] {
    let char_len = text.chars().count();
    let is_short_user = if char_len <= 420 { 1.0 } else { 0.0 };
    let is_long_reply = if char_len >= 900 { 1.0 } else { 0.0 };
    let tl = text.to_lowercase();
    let has_directive = (tl.starts_with("always ")
        || tl.starts_with("never ")
        || tl.contains("always use ")
        || tl.contains("always format ")
        || tl.contains("always maintain ")
        || tl.contains("when i ask about ")
        || tl.contains("from now on")
        || tl.contains("make sure to always")) as u8 as f64;
    let has_preference = (tl.contains("i prefer")
        || tl.contains("like i prefer")
        || tl.contains("my preference")
        || tl.contains("rather than")
        || tl.contains("prefer using")
        || tl.contains("prefer editing")) as u8 as f64;
    let has_date_or_metric = (text.chars().any(|c| c.is_ascii_digit())
        && (tl.contains("202")
            || tl.contains('%')
            || tl.contains('$')
            || tl.contains("jan")
            || tl.contains("feb")
            || tl.contains("mar")
            || tl.contains("apr")
            || tl.contains("may")
            || tl.contains("jun")
            || tl.contains("jul")
            || tl.contains("aug")
            || tl.contains("sep")
            || tl.contains("oct")
            || tl.contains("nov")
            || tl.contains("dec"))) as u8 as f64;
    let epoch_pos = if n_docs > 1 {
        (idx as f64) / ((n_docs - 1) as f64)
    } else {
        0.5
    };
    [
        is_short_user,
        is_long_reply,
        has_directive,
        has_preference,
        has_date_or_metric,
        epoch_pos,
    ]
}

/// ARM: `recall_graph.arm.temporal_strata_ppr` — Chronologically Stratified Epoch-Coverage PPR
/// Prevents a single dense conversation cluster (or 4,000-char assistant monologue) from monopolizing
/// top-10 when retrieving chronological milestones or multi-session timelines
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
    let qf = query_intent_flags(question);
    let asks_order = qf[0] > 0.5;
    let asks_summary = qf[1] > 0.5 && !asks_order;

    // Combine base relevance + PPR scores across all active non-excluded docs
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

    // Apply role-length & milestone-date alignment (short user milestones for ordering, rich expositions for summaries)
    let mut all_scored: Vec<(usize, f64)> = (0..n)
        .filter(|&i| mem_graph.active[i] && !is_excluded[i])
        .map(|i| {
            let sf = doc_structural_features(&texts[i], position[i], order.len());
            let mut s = score_map.get(&i).copied().unwrap_or(0.0);
            if asks_order {
                // User milestones are concise self-reports with dates/numbers/events across sessions
                s *= if sf[0] > 0.5 { 1.85 } else { 0.30 };
                s += 0.22 * sf[4] * sf[0];
            } else if asks_summary {
                // Summaries aggregate substantive multi-point session recaps/strategies
                s *= if sf[1] > 0.5 { 1.55 } else { 0.72 };
            } else {
                // General multi-session balance: reward concrete dated/quantified facts slightly
                s += 0.08 * sf[4];
            }
            (i, s)
        })
        .filter(|&(_, s)| s.is_finite() && s > 1e-6)
        .collect();

    // Partition timeline into B = 8 chronological strata and select round-robin highest-scoring distinct milestones
    let n_buckets = 8usize.min(order.len());
    let mut buckets: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n_buckets];
    for (id, sc) in all_scored.drain(..) {
        let b = ((position[id] * n_buckets) / order.len()).min(n_buckets - 1);
        buckets[b].push((id, sc));
    }
    for b in &mut buckets {
        b.sort_unstable_by(|a, c| c.1.total_cmp(&a.1).then_with(|| a.0.cmp(&c.0)));
    }

    // Round-robin pick across chronological strata (minimum spacing of 4 turns for the first two passes)
    let mut chosen: Vec<(usize, f64)> = Vec::with_capacity(rows.min(n));
    let mut picked_mask = vec![false; n];
    let mut picked_positions: Vec<usize> = Vec::new();
    let mut cursors = vec![0usize; n_buckets];
    let mut pass = 0usize;
    while chosen.len() < rows {
        let mut pass_cands: Vec<(usize, f64)> = Vec::new();
        if pass < 2 {
            for b in &buckets {
                for &(id, sc) in b {
                    if !picked_mask[id]
                        && picked_positions
                            .iter()
                            .all(|&p_pos| p_pos.abs_diff(position[id]) >= 4)
                    {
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
        for (id, sc) in pass_cands {
            if chosen.len() >= rows {
                break;
            }
            picked_mask[id] = true;
            if pass < 2 {
                picked_positions.push(position[id]);
            }
            chosen.push((id, sc));
        }
        pass += 1;
    }

    // Preserve stratified selection order with monotonic margin-carrying scores
    let k = chosen.len();
    let mut out_scores = vec![0.0_f64; k];
    for pos in 0..k {
        out_scores[pos] = 10.0 * (-0.045 * (pos as f64)).exp() + 0.30 * chosen[pos].1;
    }
    for pos in (0..k.saturating_sub(1)).rev() {
        let min_prev = out_scores[pos + 1] + 1e-4;
        if out_scores[pos] <= min_prev {
            out_scores[pos] = min_prev;
        }
        if (out_scores[pos] as f32) <= (out_scores[pos + 1] as f32) {
            out_scores[pos] = f64::from((out_scores[pos + 1] as f32).next_up());
        }
    }
    chosen
        .into_iter()
        .zip(out_scores)
        .map(|((id, _), sc)| (id, sc as f32))
        .collect()
}
