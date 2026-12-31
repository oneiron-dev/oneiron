//! Diminishing returns on another item from the same session. Only the leading
//! candidates compete; the rest keep their places.

use super::{Intent, ProgramSynthV4, Ranked, RowAsked};
use std::collections::BTreeMap;

const HALF_HOUR_MS: u64 = 30 * 60 * 1000;
const POOL: usize = 60;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Session<'a> {
    Named(&'a str),
    Gap(usize),
    Single(u32),
}

fn explicit(row: &RowAsked) -> Option<&str> {
    [
        "session_id",
        "session",
        "thread_id",
        "thread",
        "conversation_id",
        "conversation",
        "turn_id",
        "turn",
        "topic_id",
        "topic",
    ]
    .iter()
    .find_map(|&key| {
        row.fields
            .get(key)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
    })
}

fn sessions<'a>(scored: &[(&'a RowAsked, f64)]) -> BTreeMap<u32, Session<'a>> {
    let mut times: Vec<_> = scored
        .iter()
        .map(|&(row, _)| (row.occurred.unwrap_or(row.learned), row))
        .collect();
    times.sort_unstable_by_key(|(time, _)| *time);
    let mut previous = times[0].0;
    let spans_hour = times[times.len() - 1].0 - previous > 2 * HALF_HOUR_MS;
    let mut gap = 0;
    let mut sessions = BTreeMap::new();
    for (time, row) in times {
        if time - previous > HALF_HOUR_MS {
            gap += 1;
        }
        previous = time;
        let session = match explicit(row) {
            Some(id) => Session::Named(id),
            None if spans_hour => Session::Gap(gap),
            None => Session::Single(row.n),
        };
        sessions.insert(row.n, session);
    }
    sessions
}

impl ProgramSynthV4<'_> {
    pub(super) fn cover(
        &self,
        intent: &Intent,
        scored: &[(&RowAsked, f64)],
        ranked: &mut [Ranked],
    ) {
        let (lambda, tau) = if intent.order {
            (self.submodular_lambda_order, self.submodular_tau_order)
        } else if intent.summary {
            (self.submodular_lambda_summary, self.submodular_tau_default)
        } else {
            (self.submodular_lambda_multi, self.submodular_tau_default)
        };
        let sessions = sessions(scored);
        let mut left: Vec<_> = scored
            .iter()
            .take(POOL)
            .map(|&(row, score)| {
                let utility = ((score - scored[0].1) / tau).max(-12.0).exp();
                (row.n, sessions[&row.n], utility)
            })
            .collect();
        let mut counts = BTreeMap::new();
        let k = self.submodular_top_k.min(left.len());
        for slot in &mut ranked[..k] {
            let gain = |i: usize| {
                let (_, session, utility) = left[i];
                let count = counts.get(&session).copied().unwrap_or(0_u32);
                utility / (1.0 + lambda * f64::from(count))
            };
            // min_by returns the first maximum with this reversed comparison. Since
            // remove preserves order, ties still break by raw score, then row number.
            let best = (0..left.len())
                .min_by(|&a, &b| gain(b).total_cmp(&gain(a)))
                .unwrap();
            let (n, session, _) = left.remove(best);
            *counts.entry(session).or_default() += 1;
            slot.row = n;
        }
        for (slot, (n, _, _)) in ranked[k..].iter_mut().zip(left) {
            slot.row = n;
        }
    }
}
