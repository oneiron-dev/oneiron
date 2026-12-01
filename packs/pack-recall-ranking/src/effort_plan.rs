// PORTED FROM crates/oneiron/src/pipeline/builder_effort.rs @ fc850abbb26
// lines 59 to 98 (the reads each effort adds), with the effort's numbers of
// crates/oneiron-verb-wire/src/memory/recall/mod.rs (lines 20 to 83) as the default of the Setting
// `recall.effort.profiles`, and the half-lives by kind of crates/oneiron/src/pipeline/types.rs (lines 46 to 86).
//! The effort ladder: which reads a question gets at each effort, in plain values. The plan names the reads;
//! the body runs them. A deadline's share of each stage is not here: it is the body's, from `cx`.

/// How hard a ranked search works.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Effort {
    /// Words, vectors and a read by time of now.
    Light,
    /// Light plus a graph walk from the caller's seeds.
    #[default]
    Medium,
    /// Medium plus a wider walk and a rerank of the top block.
    High,
    Xhigh,
    Max,
}

impl Effort {
    pub const ALL: [Effort; 5] = [Effort::Light, Effort::Medium, Effort::High, Effort::Xhigh, Effort::Max];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Xhigh => "xhigh",
            Self::Max => "max",
        }
    }

    /// The effort a name stands for; `None` for any other word (the error word `recall.unknown_effort`).
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|effort| effort.name() == name)
    }

    /// High and above rerank with a model; a stage that cannot is skipped and the reply says so.
    pub const fn reranks(self) -> bool {
        matches!(self, Self::High | Self::Xhigh | Self::Max)
    }
}

/// The numbers of one effort (an entry of the Setting `recall.effort.profiles`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffortProfile {
    /// How many steps the graph walk takes from its seeds.
    pub walk_depth: u32,
    /// How many of the best rows the rerank reorders.
    pub rerank_block: usize,
    /// How many rounds a window by time widens.
    pub time_rounds: usize,
    /// How many steps the learned choice of the next read may take.
    pub policy_steps: usize,
}

impl EffortProfile {
    /// Today's table: walk depth 0, 1, 2, 4, 10; rerank block 30, and 50 at xhigh and max; three rounds of
    /// time; policy steps 1, 2, 3, 5, 12.
    pub const fn today(effort: Effort) -> Self {
        let (walk_depth, rerank_block, policy_steps) = match effort {
            Effort::Light => (0, 30, 1),
            Effort::Medium => (1, 30, 2),
            Effort::High => (2, 30, 3),
            Effort::Xhigh => (4, 50, 5),
            Effort::Max => (10, 50, 12),
        };
        Self { walk_depth, rerank_block, time_rounds: 3, policy_steps }
    }
}

/// The read by time an effort adds when the caller named no window: a window of exactly now that either
/// clock may meet, or at max effort one both clocks must meet, the learned clock from the start of time to
/// now. The sigma is one day in both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NowAnchor {
    EitherClock { at: u64, sigma_secs: u64, rows: usize },
    BothClocks { at: u64, learned: (u64, u64), sigma_secs: u64, rows: usize },
}

/// The reads one question gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadPlan {
    /// Present when the caller named no window by time. It finds rows near now; it is marked so its rows
    /// take no room a matched row needs (see `budget_cut`).
    pub now_anchor: Option<NowAnchor>,
    /// The depth of the walk from the caller's seeds that ranks them: one step from medium up.
    pub seed_walk_depth: Option<u32>,
    /// The boosts every effort applies: recency, salience, confidence.
    pub boost_recency_salience_confidence: bool,
    /// The wider walk that adds rows, from high up, at the profile's depth.
    pub expand_walk_depth: Option<u32>,
    /// The block the rerank reorders, from high up.
    pub rerank_block: Option<usize>,
}

/// The reads of one question at `effort`. A window the caller named is respected; with none, an anchor of
/// exactly now adds no historical scan, so the effort never turns a question into "the whole vault since
/// its birth".
pub fn plan_reads(effort: Effort, profile: EffortProfile, caller_named_window: bool, now: u64, rows: usize) -> ReadPlan {
    let now_anchor = (!caller_named_window).then_some(if effort == Effort::Max {
        NowAnchor::BothClocks {
            at: now,
            learned: (0, now),
            sigma_secs: crate::time_score::DEFAULT_SIGMA_SECS,
            rows,
        }
    } else {
        NowAnchor::EitherClock {
            at: now,
            sigma_secs: crate::time_score::DEFAULT_SIGMA_SECS,
            rows,
        }
    });
    ReadPlan {
        now_anchor,
        seed_walk_depth: (effort != Effort::Light).then_some(1),
        boost_recency_salience_confidence: true,
        expand_walk_depth: effort.reranks().then_some(profile.walk_depth),
        rerank_block: effort.reranks().then_some(profile.rerank_block),
    }
}

/// The half-life of recency in days for a kind no row of the Setting `recall.decay.half_life` names.
pub const DEFAULT_HALF_LIFE_DAYS: f32 = 28.0;

/// Today's half-lives in days by kind: the default of the Setting `recall.decay.half_life`. The kinds are
/// the old engine's; the spine maps them to Memory's names.
// NAMES[memory]: the kind names are written as the old engine's types until Memory's names are published.
pub const HALF_LIFE_DAYS_BY_KIND: &[(&str, f32)] = &[
    ("claim", 28.0),
    ("turn", 28.0),
    ("session", 28.0),
    ("message", 28.0),
    ("person", 365.0),
    ("relationship", 180.0),
    ("event", 30.0),
    ("skill", 90.0),
    ("summary", 90.0),
    ("place", 180.0),
    ("asset_text", 90.0),
    ("conversation", 30.0),
    ("org", 180.0),
    ("facet", 180.0),
    ("world", 180.0),
    ("asset", 90.0),
    ("notification", 7.0),
    ("task_list", 30.0),
    ("task", 30.0),
    ("machine", 180.0),
    ("code_artifact", 90.0),
    ("redaction_audit", 365.0),
    ("model", 180.0),
    ("policy_manifest", 365.0),
    ("federation_grant", 365.0),
    ("access_grant", 365.0),
    ("counterparty_contact", 365.0),
    ("outbound_grant", 365.0),
    ("psych_profile", 365.0),
];

/// The half-life of `kind` in `table` (the Setting's value), `DEFAULT_HALF_LIFE_DAYS` when it names none.
pub fn half_life_days(table: &[(&str, f32)], kind: &str) -> f32 {
    table
        .iter()
        .find_map(|&(named, days)| (named == kind).then_some(days))
        .unwrap_or(DEFAULT_HALF_LIFE_DAYS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_effort_adds_its_reads_in_order() {
        let plan = |effort| plan_reads(effort, EffortProfile::today(effort), false, 1_000, 20);
        let light = plan(Effort::Light);
        assert_eq!(light.now_anchor, Some(NowAnchor::EitherClock { at: 1_000, sigma_secs: 86_400, rows: 20 }));
        assert_eq!((light.seed_walk_depth, light.expand_walk_depth, light.rerank_block), (None, None, None));
        let medium = plan(Effort::Medium);
        assert_eq!((medium.seed_walk_depth, medium.expand_walk_depth, medium.rerank_block), (Some(1), None, None));
        let high = plan(Effort::High);
        assert_eq!((high.expand_walk_depth, high.rerank_block), (Some(2), Some(30)));
        let xhigh = plan(Effort::Xhigh);
        assert_eq!((xhigh.expand_walk_depth, xhigh.rerank_block), (Some(4), Some(50)));
        let max = plan(Effort::Max);
        assert_eq!((max.expand_walk_depth, max.rerank_block), (Some(10), Some(50)));
        assert_eq!(max.now_anchor, Some(NowAnchor::BothClocks { at: 1_000, learned: (0, 1_000), sigma_secs: 86_400, rows: 20 }));
        assert!(Effort::ALL.iter().all(|&effort| plan(effort).boost_recency_salience_confidence));
    }

    #[test]
    fn a_window_the_caller_named_is_kept_and_no_now_anchor_is_added() {
        assert_eq!(plan_reads(Effort::Max, EffortProfile::today(Effort::Max), true, 1_000, 20).now_anchor, None);
    }

    #[test]
    fn effort_names_read_back_and_an_unknown_word_is_none() {
        for effort in Effort::ALL {
            assert_eq!(Effort::from_name(effort.name()), Some(effort));
        }
        assert_eq!(Effort::from_name("medium "), None);
        assert_eq!(Effort::default(), Effort::Medium);
        assert_eq!(EffortProfile::today(Effort::Max).policy_steps, 12);
    }

    #[test]
    fn a_kind_no_row_names_decays_with_the_default_half_life() {
        assert_eq!(half_life_days(HALF_LIFE_DAYS_BY_KIND, "person"), 365.0);
        assert_eq!(half_life_days(HALF_LIFE_DAYS_BY_KIND, "notification"), 7.0);
        assert_eq!(half_life_days(HALF_LIFE_DAYS_BY_KIND, "a-kind-of-a-new-pack"), DEFAULT_HALF_LIFE_DAYS);
    }
}
