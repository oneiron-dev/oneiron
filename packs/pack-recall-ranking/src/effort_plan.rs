// PORTED FROM crates/oneiron/src/pipeline/builder_effort.rs @ fc850abbb26
// lines 59 to 98 (the reads each effort adds), with the effort's numbers of
// crates/oneiron-verb-wire/src/memory/recall/mod.rs (lines 20 to 83) as the default of the Setting
// `recall.effort.profiles`, and the half-lives by kind of crates/oneiron/src/pipeline/types.rs (lines 46 to 86).
//! The effort ladder: which reads a question gets at each effort, in plain values. The body takes each effort's
//! reads from its plan, which is data (`crate::plan`, `plans/*.json`); the table here is what a test holds those five
//! plans against. A deadline's share of each stage is not here: it is the body's, from `cx`.

/// How hard a ranked search works.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Effort {
    /// Words, vectors and a read by time of now.
    Light,
    /// Light plus a graph walk from the caller's seeds, or from the word read's best rows when the caller names none.
    #[default]
    Medium,
    /// Medium with a deeper walk, plus a rerank of the top block.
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

/// The numbers of one effort, as the old engine's table had them. The body reads the walk's and the rerank's from the
/// effort's plan; the other two wait for what will read them, each beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffortProfile {
    /// How many links the graph walk goes from its seeds; 0 is no walk.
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
        let (walk_depth, rerank_block) = match effort {
            Effort::Light => (0, 30),
            Effort::Medium => (1, 30),
            Effort::High => (2, 30),
            Effort::Xhigh => (4, 50),
            Effort::Max => (10, 50),
        };
        let policy_steps = crate::next_read_policy::POLICY_STEPS[effort as usize];
        Self { walk_depth, rerank_block, time_rounds: crate::time_score::TIME_ROUNDS, policy_steps }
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

impl NowAnchor {
    /// The anchor of now, with room for `rows`: a row's either clock may meet it, or both must.
    pub const fn of(both_clocks: bool, at: u64, rows: usize) -> NowAnchor {
        let sigma_secs = crate::time_score::DEFAULT_SIGMA_SECS;
        if both_clocks {
            NowAnchor::BothClocks { at, learned: (0, at), sigma_secs, rows }
        } else {
            NowAnchor::EitherClock { at, sigma_secs, rows }
        }
    }
}

/// The reads one question gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadPlan {
    /// Present when the caller named no window by time. It finds rows near now; it is marked so its rows
    /// take no room a matched row needs (see `budget_cut`).
    pub now_anchor: Option<NowAnchor>,
    /// How many links the walk goes from its seeds, by the profile: the one depth the body walks to. `None` at light.
    pub seed_walk_depth: Option<u32>,
    /// The boosts every effort applies: recency, salience, confidence.
    pub boost_recency_salience_confidence: bool,
    /// Present from high up, where the walk goes past medium's one link: the profile's depth, as `seed_walk_depth`
    /// gives it (one walk makes both).
    pub expand_walk_depth: Option<u32>,
    /// The block the rerank reorders, from high up.
    pub rerank_block: Option<usize>,
}

/// The reads of one question at `effort`. A window the caller named is respected; with none, an anchor of
/// exactly now adds no historical scan, so the effort never turns a question into "the whole vault since
/// its birth".
pub fn plan_reads(effort: Effort, profile: EffortProfile, caller_named_window: bool, now: u64, rows: usize) -> ReadPlan {
    let anchor = NowAnchor::of(effort == Effort::Max, now, rows);
    ReadPlan {
        now_anchor: (!caller_named_window).then_some(anchor),
        seed_walk_depth: (profile.walk_depth > 0).then_some(profile.walk_depth),
        boost_recency_salience_confidence: true,
        expand_walk_depth: effort.reranks().then_some(profile.walk_depth),
        rerank_block: effort.reranks().then_some(profile.rerank_block),
    }
}

/// The half-life of recency in days for a kind no row of the Setting `recall.decay.half_life` names.
pub const DEFAULT_HALF_LIFE_DAYS: f32 = 28.0;

/// Today's half-lives in days by kind: the default of the Setting `recall.decay.half_life`, keyed by THIS
/// engine's kinds, the old values carried to them (old `pipeline/types.rs` 49 to 85): a claim as the old claim, a
/// contact as the old person, a turn and a message as the old ones (NAMES[talk]). An old kind with no kind here yet
/// is named in `NOTES.md` with its value; a kind not listed takes `default` (28 days, as `memory.record` does).
pub const HALF_LIFE_DAYS_BY_KIND: &[(&str, f32)] = &[("memory.claim", 28.0), ("memory.contact", 365.0), ("talk.turn", 28.0), ("talk.message", 28.0)];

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
    fn effort_names_read_back_and_an_unknown_word_is_none() {
        for effort in Effort::ALL {
            assert_eq!(Effort::from_name(effort.name()), Some(effort));
        }
        assert_eq!(Effort::from_name("medium "), None);
        assert_eq!(Effort::default(), Effort::Medium);
        assert_eq!(EffortProfile::today(Effort::Max).policy_steps, 12);
    }
}
