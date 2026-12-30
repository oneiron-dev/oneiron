use crate::temporal::{chronology, millis};
use std::collections::{BTreeMap, BTreeSet};

/// Speaker role in conversational memory (standard Oneiron turn metadata).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeakerRole {
    Unknown = 0,
    User = 1,
    Assistant = 2,
}

impl SpeakerRole {
    fn infer(text: &str, writer: Self) -> Self {
        // Transcripts can have one importer but several original speakers.
        if let Some((label, _)) = text.split_once(':') {
            if label.trim().eq_ignore_ascii_case("user") {
                return Self::User;
            }
            if label.trim().eq_ignore_ascii_case("assistant") {
                return Self::Assistant;
            }
        }
        writer
    }
}

/// Chronological dialogue exchanges within one visible corpus.
pub struct SessionExchangeIndex {
    pub n_docs: usize,
    pub active: Vec<bool>,
    pub roles: Vec<SpeakerRole>,
    pub session_ids: Vec<usize>,
    pub n_sessions: usize,
    pub partner: Vec<Option<usize>>,
    pub has_currency_metric: Vec<bool>,
    pub has_date_anchor: Vec<bool>,
    timestamps: Vec<u64>,
    explicit: Option<Vec<usize>>,
}

fn detect_currency_or_metric(text: &str) -> bool {
    let bytes = text.as_bytes();
    if text.contains('$') || text.contains('%') || text.contains("€") || text.contains("£") {
        return true;
    }
    let tl = text.to_lowercase();
    let has_digit = bytes.iter().any(|b| b.is_ascii_digit());
    has_digit
        && (tl.contains("/month")
            || tl.contains("per month")
            || tl.contains("per week")
            || tl.contains("per year")
            || tl.contains("annually")
            || tl.contains("dollar")
            || tl.contains("cost")
            || tl.contains("price")
            || tl.contains("words")
            || tl.contains("hours")
            || tl.contains("minutes")
            || tl.contains("score"))
}

fn detect_date_anchor(text: &str) -> bool {
    let tl = text.to_lowercase();
    let has_digit = text.bytes().any(|b| b.is_ascii_digit());
    has_digit
        && (tl.contains("jan")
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
            || tl.contains("dec")
            || tl.contains("202")
            || tl.contains("201"))
}

impl SessionExchangeIndex {
    pub fn build(
        texts: &[String],
        timestamps: &[u64],
        roles: &[SpeakerRole],
        explicit_sessions: Option<&[usize]>,
    ) -> Self {
        Self::from_millis(
            texts,
            millis(timestamps, texts.len()),
            roles,
            explicit_sessions,
        )
    }

    pub(crate) fn from_millis(
        texts: &[String],
        timestamps: Vec<u64>,
        roles: &[SpeakerRole],
        explicit_sessions: Option<&[usize]>,
    ) -> Self {
        let n_docs = texts.len();
        let mut index = Self {
            n_docs,
            active: vec![true; n_docs],
            timestamps,
            explicit: explicit_sessions
                .filter(|ids| ids.len() == n_docs)
                .map(<[usize]>::to_vec),
            roles: texts
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    SpeakerRole::infer(t, roles.get(i).copied().unwrap_or(SpeakerRole::Unknown))
                })
                .collect(),
            session_ids: vec![0; n_docs],
            n_sessions: 0,
            partner: vec![None; n_docs],
            has_currency_metric: texts.iter().map(|t| detect_currency_or_metric(t)).collect(),
            has_date_anchor: texts.iter().map(|t| detect_date_anchor(t)).collect(),
        };
        index.cluster();
        index
    }

    fn cluster(&mut self) {
        let order = chronology(&self.timestamps, &self.active);
        self.partner.fill(None);
        self.session_ids.fill(0);
        if let Some(ids) = &self.explicit {
            let mut remap = BTreeMap::new();
            for &id in &order {
                let next = remap.len();
                self.session_ids[id] = *remap.entry(ids[id]).or_insert(next);
            }
            self.n_sessions = remap.len();
        } else {
            self.n_sessions = usize::from(!order.is_empty());
            for pair in order.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                if self.timestamps[b] - self.timestamps[a] > 1_800_000 {
                    self.n_sessions += 1;
                }
                self.session_ids[b] = self.n_sessions - 1;
            }
        }
        for pair in order.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if self.session_ids[a] == self.session_ids[b]
                && self.roles[a] == SpeakerRole::User
                && self.roles[b] == SpeakerRole::Assistant
            {
                self.partner[a] = Some(b);
                self.partner[b] = Some(a);
            }
        }
    }

    /// Deletion may open a new gap or bring two exchange partners together.
    pub fn erase_doc(&mut self, doc_id: usize) {
        if doc_id < self.n_docs && self.active[doc_id] {
            self.active[doc_id] = false;
            self.cluster();
        }
    }

    /// General English conversational query-intent cues (0 domain words!):
    /// returns `[asks_user_voice, asks_assistant_voice, asks_quantity_cost, asks_progression_multi, asks_order, asks_summary]`.
    pub fn query_conv_intent(query: &str) -> [f64; 6] {
        let ql = query.to_lowercase();
        let asks_assistant = ql.contains("did you recommend")
            || ql.contains("did you suggest")
            || ql.contains("you recommended")
            || ql.contains("you suggested")
            || ql.contains("you advise")
            || ql.contains("your advice")
            || ql.contains("what approach did you")
            || ql.contains("how did you recommend")
            || ql.contains("what tips did you")
            || ql.contains("did you propose");
        let asks_user = ql.contains("in which i ")
            || ql.contains("did i say")
            || ql.contains("did i mention")
            || ql.contains("did i tell")
            || ql.contains("i brought up")
            || ql.contains("did i increase")
            || ql.contains("did i start")
            || ql.contains("did i decide")
            || ql.contains("does my ")
            || ql.contains("do i ");
        let asks_qty = ql.contains("how much")
            || ql.contains("how many")
            || ql.contains("cost")
            || ql.contains("price")
            || ql.contains("salary")
            || ql.contains("amount")
            || ql.contains("increase")
            || ql.contains("percent")
            || ql.contains("total");
        let asks_order = ql.contains("order in which")
            || ql.contains("chronolog")
            || ql.contains("sequence of")
            || ql.contains("list the order")
            || ql.contains("in order")
            || ql.contains("timeline of");
        let asks_summary = ql.contains("summarize")
            || ql.contains("summary of")
            || ql.contains("overview of")
            || ql.contains("progressed over")
            || ql.contains("developed through")
            || ql.contains("over time")
            || ql.contains("over the past");
        let asks_multi = asks_order
            || asks_summary
            || ql.contains("across")
            || ql.contains("throughout")
            || ql.contains("considering my")
            || ql.contains("considering the")
            || ql.contains("from the start");
        [
            if asks_user { 1.0 } else { 0.0 },
            if asks_assistant { 1.0 } else { 0.0 },
            if asks_qty { 1.0 } else { 0.0 },
            if asks_multi { 1.0 } else { 0.0 },
            if asks_order { 1.0 } else { 0.0 },
            if asks_summary { 1.0 } else { 0.0 },
        ]
    }

    /// Runs `recall_graph.arm.exchange_session_ppr`:
    ///   1. Combines base relevance `base_scores` with dialogue exchange-pair coherence `partner(d)`,
    ///   2. Applies general speaker-voice & answer-slot alignment,
    ///   3. When the query asks for progression/order/summary/multi-session synthesis, applies
    ///      submodular diminishing-returns session coverage (`gain(d) = s(d) / (1 + lambda * cnt_s)`)
    ///      so every relevant session across the timeline is represented
    pub fn run_exchange_session_arm(
        &self,
        query: &str,
        base_scores: &[(usize, f64)],
        top_k: usize,
    ) -> (Vec<(usize, f32)>, BTreeMap<usize, [f64; 6]>) {
        if base_scores.is_empty() || self.n_docs == 0 {
            return (Vec::new(), BTreeMap::new());
        }
        let intent = Self::query_conv_intent(query);
        let (asks_user, asks_asst, asks_qty, asks_multi, asks_order, asks_summary) = (
            intent[0], intent[1], intent[2], intent[3], intent[4], intent[5],
        );

        let visible = base_scores
            .iter()
            .filter(|&&(id, s)| id < self.n_docs && self.active[id] && s > 0.0);
        let top_s = visible
            .clone()
            .map(|x| x.1)
            .fold(0.0_f64, f64::max)
            .max(1e-6);
        let s_norm: BTreeMap<_, _> = visible
            .clone()
            .map(|&(id, s)| (id, (s / top_s).clamp(0.0, 1.2)))
            .collect();
        let mut cands: BTreeSet<_> = s_norm.keys().copied().collect();
        cands.extend(visible.take(45).filter_map(|&(id, _)| self.partner[id]));

        let mut raw_scores: Vec<(usize, f64)> = Vec::with_capacity(cands.len());
        let mut conv_feats: BTreeMap<usize, [f64; 6]> = BTreeMap::new();
        let denom_sess = (self.n_sessions.saturating_sub(1).max(1)) as f64;

        for id in cands {
            if !self.active[id] {
                continue;
            }
            let self_s = s_norm.get(&id).copied().unwrap_or(0.0);
            let part_s = self.partner[id]
                .filter(|&p| self.active[p])
                .and_then(|p| s_norm.get(&p).copied())
                .unwrap_or(0.0);
            let is_user = if self.roles[id] == SpeakerRole::User {
                1.0
            } else {
                0.0
            };
            let is_asst = if self.roles[id] == SpeakerRole::Assistant {
                1.0
            } else {
                0.0
            };
            let has_qty = if self.has_currency_metric[id] {
                1.0
            } else {
                0.0
            };
            let has_dt = if self.has_date_anchor[id] { 1.0 } else { 0.0 };
            let sess_norm = (self.session_ids[id] as f64) / denom_sess;

            // Exchange-pair coherence: own score + calibrated dialogue-partner bridge
            let mut sc = 0.72 * self_s + 0.34 * part_s;

            // General speaker-voice alignment (when query explicitly addresses "did you recommend" vs "I brought up")
            if asks_asst > 0.5 {
                sc += 0.38 * is_asst - 0.14 * is_user;
            }
            if asks_user > 0.5 && asks_asst < 0.5 {
                sc += 0.32 * is_user - 0.12 * is_asst;
            }
            if asks_order > 0.5 {
                // Event timelines live in concise event turns (usually user statements with dates/events)
                sc += 0.36 * is_user + 0.14 * has_dt;
            } else if asks_summary > 0.5 {
                // Progress summaries live in rich strategy/synthesis turns (assistant explanations + partner exchanges)
                sc += 0.30 * is_asst + 0.12 * part_s;
            }
            if asks_qty > 0.5 {
                sc += 0.24 * has_qty;
            }

            conv_feats.insert(
                id,
                [
                    is_user,
                    is_asst,
                    sess_norm,
                    part_s,
                    has_qty,
                    self.session_ids[id] as f64,
                ],
            );
            raw_scores.push((id, sc.max(0.0)));
        }

        // Submodular diminishing-returns session coverage when query spans multiple sessions/timeline
        if asks_multi > 0.5 && self.n_sessions >= 2 {
            let lambda = if asks_order > 0.5 {
                1.35
            } else if asks_summary > 0.5 {
                0.70
            } else {
                0.55
            };
            let mut rem = raw_scores;
            let mut sess_cnt: BTreeMap<usize, usize> = BTreeMap::new();
            let mut picked: Vec<(usize, f32)> = Vec::with_capacity(top_k.min(rem.len()));
            let mut prev_score = f64::INFINITY;
            while picked.len() < top_k && !rem.is_empty() {
                let mut best_i = 0usize;
                let mut best_val = f64::NEG_INFINITY;
                for (i, &(id, base)) in rem.iter().enumerate() {
                    let c = sess_cnt.get(&self.session_ids[id]).copied().unwrap_or(0) as f64;
                    let marginal = base / (1.0 + lambda * c);
                    if marginal > best_val + 1e-12
                        || ((marginal - best_val).abs() <= 1e-12 && id < rem[best_i].0)
                    {
                        best_val = marginal;
                        best_i = i;
                    }
                }
                let (chosen_id, _) = rem.swap_remove(best_i);
                *sess_cnt.entry(self.session_ids[chosen_id]).or_insert(0) += 1;
                let monotonic_val = if best_val >= prev_score {
                    (prev_score - 1e-4).max(1e-5)
                } else {
                    best_val.max(1e-5)
                };
                prev_score = monotonic_val;
                picked.push((chosen_id, monotonic_val as f32));
            }
            (picked, conv_feats)
        } else {
            raw_scores.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            raw_scores.truncate(top_k);
            let out = raw_scores
                .into_iter()
                .map(|(id, s)| (id, s as f32))
                .collect();
            (out, conv_feats)
        }
    }
}
