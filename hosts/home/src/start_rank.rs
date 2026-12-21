//! The host supplies Recall's pure words-only policy, not its pack body or a model.
use host_node::hook::stream::Evidence;
use host_node::hook::stream::Profile as Value;
use pack_recall_ranking::{
    blend_signals::recency,
    evidence_floors::text_is_anomalous,
    linear_blend::{BlendWeights, candidates_from_ranked_lists, linear_log_blend},
};

pub fn blend(
    query: &str,
    rows: &[Evidence],
    profile: &Value,
    now: u64,
) -> Result<Option<Vec<f32>>, &'static str> {
    let int = |v: &Value| v["Int"].as_u64().ok_or("invalid ranking profile");
    let positive = |v: &Value| {
        int(v).and_then(|n| {
            if n > 0 {
                Ok(n)
            } else {
                Err("zero ranking parameter")
            }
        })
    };
    if text_is_anomalous(query, positive(&profile["anomalous_repeat_run"])? as usize) {
        return Ok(None);
    }
    let depth = positive(&profile["recall.fusion.list_depth"])? as usize;
    let half = &profile["recall.decay.half_life"]["Map"];
    let weights = &profile["recall.blend.w"]["Map"];
    let weight = |key: &str| int(&weights[key]).map(|n| n as f32 / 1000.0);
    let weights = BlendWeights {
        relevance: weight("relevance")?,
        recency: weight("recency")?,
        salience: weight("salience")?,
        confidence: weight("confidence")?,
        gravity: weight("gravity")?,
    };
    let words = rows
        .iter()
        .enumerate()
        .map(|(i, row)| (i, row.raw as f32))
        .collect();
    let mut inputs = candidates_from_ranked_lists(&[words], &[], depth);
    for input in &mut inputs {
        let row = &rows[input.id];
        let kind = if row.turn {
            "talk.turn"
        } else {
            "memory.record"
        };
        let days = positive(half.get(kind).unwrap_or(&half["default"]))?;
        input.recency = recency(now, row.at / 1000, days as f64);
    }
    let mut out = vec![0.; rows.len()];
    for (index, score) in linear_log_blend(&inputs, weights) {
        out[index] = score;
    }
    Ok(Some(out))
}
