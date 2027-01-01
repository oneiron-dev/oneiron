use crate::temporal::{MONTHS, chronology, millis};
use crate::terms::phrase_matcher;
use std::collections::{BTreeMap, BTreeSet};

/// Speaker of a turn in a visible transcript.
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

fn session_markers(text: &str) -> (bool, bool) {
    let currency = text.contains(['$', '%', '€', '£']);
    if !text.bytes().any(|b| b.is_ascii_digit()) {
        return (currency, false);
    }
    let lower = text.to_lowercase();
    let mentions = phrase_matcher(&lower);
    let metric = currency
        || mentions(&[
            "/month",
            "per month",
            "per week",
            "per year",
            "annually",
            "dollar",
            "cost",
            "price",
            "words",
            "hours",
            "minutes",
            "score",
        ]);
    let date = mentions(MONTHS) || mentions(&["202", "201"]);
    (metric, date)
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
        let (has_currency_metric, has_date_anchor) =
            texts.iter().map(|t| session_markers(t)).unzip();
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
            has_currency_metric,
            has_date_anchor,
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

    /// The six scores indicate user voice, assistant voice, quantity or cost, progression across
    /// sessions, order, and summary, respectively.
    pub fn query_conv_intent(query: &str) -> [f64; 6] {
        Self::intent_flags(query).map(f64::from)
    }

    fn intent_flags(query: &str) -> [bool; 6] {
        let q = query.to_lowercase();
        let asks = phrase_matcher(&q);
        let assistant = asks(&[
            "did you recommend",
            "did you suggest",
            "you recommended",
            "you suggested",
            "you advise",
            "your advice",
            "what approach did you",
            "what tips did you",
            "did you propose",
        ]);
        let user = asks(&[
            "in which i ",
            "did i say",
            "did i mention",
            "did i tell",
            "i brought up",
            "did i increase",
            "did i start",
            "did i decide",
            "does my ",
            "do i ",
        ]);
        let quantity = asks(&[
            "how much", "how many", "cost", "price", "salary", "amount", "increase", "percent",
            "total",
        ]);
        let order = asks(&[
            "order in which",
            "chronolog",
            "sequence of",
            "list the order",
            "in order",
            "timeline of",
        ]);
        let summary = asks(&[
            "summarize",
            "summary of",
            "overview of",
            "progressed over",
            "developed through",
            "over time",
            "over the past",
        ]);
        let multi = order
            || summary
            || asks(&[
                "across",
                "throughout",
                "considering my",
                "considering the",
                "from the start",
            ]);
        [user, assistant, quantity, multi, order, summary]
    }

    /// Rerank with evidence from the other half of each exchange. For timeline and summary queries,
    /// each selection reduces the gain of later turns from the same session.
    pub fn run_exchange_session_arm(
        &self,
        query: &str,
        base_scores: &[(usize, f64)],
        top_k: usize,
    ) -> (Vec<(usize, f32)>, BTreeMap<usize, [f64; 6]>) {
        if base_scores.is_empty() || self.n_docs == 0 {
            return (Vec::new(), BTreeMap::new());
        }
        let [user, assistant, quantity, multi, order, summary] = Self::intent_flags(query);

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
            let is_user = f64::from(self.roles[id] == SpeakerRole::User);
            let is_asst = f64::from(self.roles[id] == SpeakerRole::Assistant);
            let has_qty = f64::from(self.has_currency_metric[id]);
            let has_dt = f64::from(self.has_date_anchor[id]);
            let sess_norm = (self.session_ids[id] as f64) / denom_sess;

            let mut sc = 0.72 * self_s + 0.34 * part_s;

            if assistant {
                sc += 0.38 * is_asst - 0.14 * is_user;
            } else if user {
                sc += 0.32 * is_user - 0.12 * is_asst;
            }
            if order {
                sc += 0.36 * is_user + 0.14 * has_dt;
            } else if summary {
                sc += 0.30 * is_asst + 0.12 * part_s;
            }
            if quantity {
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

        if multi && self.n_sessions >= 2 {
            let lambda = if order {
                1.35
            } else if summary {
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
