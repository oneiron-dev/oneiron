// COPIED FROM crates/oneiron/src/dreamer_prefilter/score.rs @ fc850abbb26
//! The pure five-axis scorer: no storage, no clock, no model.
//!
//! Imports changed: the turn's role (`SpeakerRole`, the old `DreamerTurnRole`), the weights and the threshold
//! (`PrefilterWeights`, `PrefilterConfig`, with their check, from `crates/oneiron-records/src/dreamer_prefilter/
//! config.rs`), the five feature names and the two decision words are defined here, spelled as they were.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

// ---------------------------------------------------------------------------
// Feature axes
// ---------------------------------------------------------------------------

/// Token count at which the LENGTH axis saturates. A turn longer than this is
/// not "more extractable" for being longer; it is simply long enough.
const LEN_SATURATION_TOKENS: f32 = 40.0;

/// Entity mentions per token at which the DENSITY axis saturates. One named
/// span every four tokens is already dense prose about specific things.
const ENTITY_DENSITY_SATURATION: f32 = 0.25;

/// Floor on the density DENOMINATOR. Without it a two-word turn whose first
/// word happens to be capitalized (`"Got it."`) claims maximal entity density
/// off one token, which is the one way a rate with a tiny denominator lies.
/// The floor costs genuinely dense short turns nothing: two names in four
/// words still saturates.
const ENTITY_DENSITY_MIN_TOKENS: usize = 8;

/// Word n-gram width for the novelty overlap.
const NOVELTY_SHINGLE_LEN: usize = 3;

/// How many preceding turns of the SAME batch the novelty window remembers.
pub const NOVELTY_WINDOW_TURNS: usize = 8;

/// Coarse prompt-cost proxy: four characters per model token.
const CHARS_PER_ESTIMATED_TOKEN: usize = 4;

/// Scratch budgets the scorer measures before it allocates anything for a
/// turn (SCAN C035). A turn past any one passes unscored, as an unreadable
/// one does: its work is kept whole, never skipped or cut, and only its
/// statistics are not computed. Each bounds this screen's memory, never
/// the owner's turn.
///
/// The most turn text one scoring tokenizes.
const PREFILTER_SCRATCH_MAX_TEXT_BYTES: usize = 1 << 20;

/// The most tokens one scoring holds (its token list, lowered copies and
/// type set).
const PREFILTER_SCRATCH_MAX_TOKENS: usize = 1 << 16;

/// The longest single token the scorer lowercases.
const PREFILTER_SCRATCH_MAX_TOKEN_BYTES: usize = 1 << 12;

/// The most joined shingle bytes one turn's novelty set holds, measured on
/// the tokens as written.
const PREFILTER_SCRATCH_MAX_SHINGLE_BYTES: usize = 1 << 21;

/// Capitalized tokens that are sentence openers rather than named things.
/// Pinned and tiny on purpose: the density axis needs to not reward every
/// sentence for starting, and a real stopword list would be a dictionary this
/// screen has no business carrying. The contractions are here because they are
/// the capitalized first words the trim keeps intact (`I'm`, `It's`).
const SENTENCE_OPENERS: [&str; 34] = [
    "a", "an", "and", "but", "he", "how", "i", "i'll", "i'm", "i've", "if", "it", "it's", "my",
    "no", "ok", "she", "so", "that", "that's", "the", "then", "there", "there's", "they", "this",
    "we", "we'll", "we've", "what", "when", "why", "you'll", "you're",
];

/// Feature name: normalized token count.
pub const PREFILTER_FEATURE_LEN: &str = "len";
/// Feature name: type/token ratio (lexical variety).
pub const PREFILTER_FEATURE_TTR: &str = "ttr";
/// Feature name: entity-mention density.
pub const PREFILTER_FEATURE_ENTITY_DENSITY: &str = "entity_density";
/// Feature name: novelty against the recent-turn window.
pub const PREFILTER_FEATURE_NOVELTY: &str = "novelty";
/// Feature name: speaker-role weight.
pub const PREFILTER_FEATURE_ROLE: &str = "role";

/// The verdict word of a turn the screen keeps.
pub const PREFILTER_DECISION_PASS: &str = "pass";
/// The verdict word of a turn the screen ranks below the floor.
pub const PREFILTER_DECISION_SKIP: &str = "skip";

/// Who spoke a turn (the old `DreamerTurnRole`, its seven roles).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum SpeakerRole {
    User,
    Assistant,
    System,
    Tool,
    Injected,
    Unknown,
    Counterparty,
}

// ---------------------------------------------------------------------------
// The weights and the threshold (the value of the Settings `extract.screen.w` and `extract.screen.floor`)
// ---------------------------------------------------------------------------

/// Relative pull of each screening axis. Every weight is finite and
/// non-negative and the total mass is positive; the score is the weighted mean
/// of the axes, so it stays in `[0, 1]` whatever the weights are.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PrefilterWeights {
    /// How much sheer length is worth.
    pub len: f32,
    /// How much lexical variety is worth.
    pub ttr: f32,
    /// How much naming specific things is worth.
    pub entity_density: f32,
    /// How much saying something not just said is worth.
    pub novelty: f32,
    /// How much the speaker's role is worth.
    pub role: f32,
}

impl Default for PrefilterWeights {
    /// Entity density and novelty carry the most weight because they are the
    /// two axes that separate "a fact was stated" from "words were emitted";
    /// length and variety are supporting evidence; role is a small tilt toward
    /// the owner's own turns.
    fn default() -> Self {
        Self {
            len: 0.20,
            ttr: 0.15,
            entity_density: 0.30,
            novelty: 0.25,
            role: 0.10,
        }
    }
}

impl PrefilterWeights {
    /// The axes in receipt/feature order, for validation and scoring.
    #[must_use]
    pub fn axes(&self) -> [(&'static str, f32); 5] {
        [
            (PREFILTER_FEATURE_LEN, self.len),
            (PREFILTER_FEATURE_TTR, self.ttr),
            (PREFILTER_FEATURE_ENTITY_DENSITY, self.entity_density),
            (PREFILTER_FEATURE_NOVELTY, self.novelty),
            (PREFILTER_FEATURE_ROLE, self.role),
        ]
    }

    /// Total weight mass. Validation requires this to be finite and positive.
    #[must_use]
    pub fn total(&self) -> f32 {
        self.len + self.ttr + self.entity_density + self.novelty + self.role
    }
}

/// The screening policy: the threshold and the weights. `0.0` keeps everything, the shipped default.
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct PrefilterConfig {
    /// Score at or above which a turn is kept, in `[0, 1]`.
    pub threshold: f32,
    /// Relative pull of each axis.
    pub weights: PrefilterWeights,
}

/// Refuses a config that cannot produce a meaningful score.
///
/// Non-finite (NaN/±Inf) and out-of-`[0, 1]` thresholds, negative or
/// non-finite weights, an overflowing total, and an all-zero vector are rejected —
/// BEFORE the value is kept, so a refused config is never persisted.
///
/// # Errors
///
/// The reason, naming the offending field.
pub fn validate_prefilter_config(config: &PrefilterConfig) -> Result<(), String> {
    if !config.threshold.is_finite() {
        return Err("dreamer prefilter threshold must be finite".to_owned());
    }
    if !(0.0..=1.0).contains(&config.threshold) {
        return Err(format!(
            "dreamer prefilter threshold must be within [0, 1], got {}",
            config.threshold
        ));
    }
    for (name, weight) in config.weights.axes() {
        if !weight.is_finite() {
            return Err(format!("dreamer prefilter {name} weight must be finite"));
        }
        if weight < 0.0 {
            return Err(format!(
                "dreamer prefilter {name} weight must be non-negative, got {weight}"
            ));
        }
    }
    let total = config.weights.total();
    if !total.is_finite() || total <= 0.0 {
        return Err("dreamer prefilter weights must have finite positive total mass".to_owned());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// The pure scorer
// ---------------------------------------------------------------------------

/// One turn's screening verdict: the decision, the score behind it, and every
/// feature that produced the score. Nothing here is derived later — a receipt
/// reader sees exactly the arithmetic the planner ran.
#[derive(Debug, Clone, PartialEq)]
pub struct PrefilterVerdict {
    /// `true` = keep the turn in the planner input.
    pub pass: bool,
    /// Weighted mean of the axes, in `[0, 1]`.
    pub score: f32,
    /// Every axis by name, in `[0, 1]`. Empty on an unscored pass.
    pub features: BTreeMap<&'static str, f32>,
    /// Coarse prompt-cost proxy for this turn's text.
    pub estimated_tokens: u64,
}

impl PrefilterVerdict {
    /// The verdict for a turn the screen could not read.
    ///
    /// A value estimate that could not be made is not a licence to discard
    /// work, so an unreadable body PASSES, unscored and with no features. It
    /// is deliberately distinguishable in a receipt from a scored pass: an
    /// empty feature map means "not screened", never "screened at zero".
    #[must_use]
    pub fn unscored_pass() -> Self {
        Self {
            pass: true,
            score: 0.0,
            features: BTreeMap::new(),
            estimated_tokens: 0,
        }
    }

    /// This verdict in the receipt family's `decision` vocabulary — the ONE
    /// spelling, so a renderer and a receipt can never disagree about what a
    /// ruling was called.
    #[must_use]
    pub const fn decision(&self) -> &'static str {
        if self.pass {
            PREFILTER_DECISION_PASS
        } else {
            PREFILTER_DECISION_SKIP
        }
    }
}

/// A rolling window over the shingles of the preceding turns in ONE batch —
/// the basis of the novelty axis.
///
/// The window is built from every preceding turn of the input batch, kept or
/// skipped: novelty means "not just said", and what was said does not stop
/// having been said because the screen declined to extract it.
#[derive(Debug, Clone, Default)]
pub struct NoveltyWindow {
    recent: VecDeque<BTreeSet<String>>,
}

impl NoveltyWindow {
    /// An empty window: the first turn of a batch is wholly novel.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Admits one turn's text, evicting the oldest beyond
    /// `NOVELTY_WINDOW_TURNS`. A turn past the scratch budgets holds its
    /// place with no shingles, so it makes no later turn less novel.
    pub fn observe(&mut self, text: &str) {
        let observed = if within_scratch_budget(text) {
            shingles(&normalized_tokens(text))
        } else {
            BTreeSet::new()
        };
        self.recent.push_back(observed);
        while self.recent.len() > NOVELTY_WINDOW_TURNS {
            self.recent.pop_front();
        }
    }

    fn contains(&self, shingle: &str) -> bool {
        self.recent.iter().any(|set| set.contains(shingle))
    }

    fn is_empty(&self) -> bool {
        self.recent.iter().all(BTreeSet::is_empty)
    }
}

/// Whitespace tokens with leading/trailing non-alphanumerics stripped, as
/// they come: the one tokenization the axes and the scratch budgets share.
fn trimmed_tokens(text: &str) -> impl Iterator<Item = &str> {
    text.split_whitespace()
        .map(|token| token.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|token| !token.is_empty())
}

/// Whitespace tokens with leading/trailing non-alphanumerics stripped.
fn raw_tokens(text: &str) -> Vec<&str> {
    trimmed_tokens(text).collect()
}

/// Whether scoring `text` stays within every scratch budget, measured on
/// the text itself before any token, lowered copy or shingle is allocated.
fn within_scratch_budget(text: &str) -> bool {
    if text.len() > PREFILTER_SCRATCH_MAX_TEXT_BYTES {
        return false;
    }
    let mut tokens = 0_usize;
    let mut shingle_bytes = 0_usize;
    let mut window = [0_usize; NOVELTY_SHINGLE_LEN];
    for token in trimmed_tokens(text) {
        tokens += 1;
        if tokens > PREFILTER_SCRATCH_MAX_TOKENS || token.len() > PREFILTER_SCRATCH_MAX_TOKEN_BYTES
        {
            return false;
        }
        window.rotate_left(1);
        window[NOVELTY_SHINGLE_LEN - 1] = token.len();
        if tokens >= NOVELTY_SHINGLE_LEN {
            // One shingle: its tokens and the spaces that join them.
            shingle_bytes = shingle_bytes
                .saturating_add(window.iter().sum::<usize>() + NOVELTY_SHINGLE_LEN - 1);
            if shingle_bytes > PREFILTER_SCRATCH_MAX_SHINGLE_BYTES {
                return false;
            }
        }
    }
    true
}

/// [`raw_tokens`] lowercased — the form every set-valued axis compares on.
fn normalized_tokens(text: &str) -> Vec<String> {
    raw_tokens(text)
        .into_iter()
        .map(str::to_lowercase)
        .collect()
}

/// Word n-grams of width [`NOVELTY_SHINGLE_LEN`]. A text too short to shingle
/// falls back to its own token set, so a three-word turn still has a novelty
/// answer instead of a division by zero.
fn shingles(tokens: &[String]) -> BTreeSet<String> {
    if tokens.len() < NOVELTY_SHINGLE_LEN {
        return tokens.iter().cloned().collect();
    }
    tokens
        .windows(NOVELTY_SHINGLE_LEN)
        .map(|window| window.join(" "))
        .collect()
}

/// Coarse prompt-cost proxy: four characters per model token, rounded up.
/// Deliberately NOT the statistical token count — this one answers "what would
/// this turn have cost", and character count is the tokenizer-independent
/// approximation every budget estimate in the trade uses.
#[must_use]
pub fn estimated_prompt_tokens(text: &str) -> u64 {
    text.chars().count().div_ceil(CHARS_PER_ESTIMATED_TOKEN) as u64
}

/// Count of maximal CAPITALIZED SPANS plus known-name hits outside them.
///
/// A run of adjacent capitalized tokens is ONE mention ("Kyoto Station" names
/// one thing, not two). Sentence openers are excluded by
/// [`SENTENCE_OPENERS`]: a sentence is not an entity for starting.
#[must_use]
pub fn entity_mentions(tokens: &[&str], known_names: &BTreeSet<String>) -> usize {
    let mut mentions = 0;
    let mut in_span = false;
    for token in tokens {
        let lowered = token.to_lowercase();
        let capitalized = token
            .chars()
            .next()
            .is_some_and(|c| c.is_uppercase() && c.is_alphabetic())
            && token.chars().count() > 1
            && !SENTENCE_OPENERS.contains(&lowered.as_str());
        if capitalized {
            if !in_span {
                mentions += 1;
                in_span = true;
            }
        } else {
            in_span = false;
            if known_names.contains(&lowered) {
                mentions += 1;
            }
        }
    }
    mentions
}

/// The speaker-role axis. The role gate has already refused everything but
/// User, Assistant and Counterparty; the owner's own words are the stronger
/// first-party claim source, so they carry the higher weight. A
/// Counterparty turn (received mail) screens with the same human-speech
/// weight; the weight is screening, not first-party trust, which stays
/// Imported.
const fn role_weight(role: SpeakerRole) -> f32 {
    match role {
        SpeakerRole::User | SpeakerRole::Counterparty => 1.0,
        SpeakerRole::Assistant => 0.6,
        _ => 0.0,
    }
}

/// Scores ONE turn and rules on it. Pure: same inputs, same verdict, no
/// storage, no clock, no model.
///
/// Five axes, each landing in `[0, 1]`:
///
/// * `len` — token count against `LEN_SATURATION_TOKENS`.
/// * `ttr` — type/token ratio, SCALED BY `len`. The raw ratio is degenerate
///   at the short end: `"ok"` has perfect lexical variety and no information,
///   and an unscaled ratio would score it above a repetitive paragraph.
/// * `entity_density` — mentions per token against
///   `ENTITY_DENSITY_SATURATION`, over a denominator floored at
///   `ENTITY_DENSITY_MIN_TOKENS`. Deliberately NOT scaled by length: naming a
///   specific thing is evidence at any length.
/// * `novelty` — one minus the recent-window shingle containment, scaled by
///   `len` for the reason `ttr` is: a one-word turn is trivially unlike
///   everything before it.
/// * `role` — the speaker weight.
///
/// The score is their weighted mean, so it lands in `[0, 1]` too, and
/// `pass = score >= threshold` is a genuine cut on a bounded scale.
#[must_use]
pub fn prefilter_turn(
    config: &PrefilterConfig,
    text: &str,
    role: SpeakerRole,
    known_names: &BTreeSet<String>,
    novelty_window: &NoveltyWindow,
) -> PrefilterVerdict {
    // Past a scratch budget the turn is kept, unscored (SCAN C035).
    if !within_scratch_budget(text) {
        return PrefilterVerdict::unscored_pass();
    }
    let raw = raw_tokens(text);
    let token_count = raw.len();
    let lowered: Vec<String> = raw.iter().copied().map(str::to_lowercase).collect();

    let len = if token_count == 0 {
        0.0
    } else {
        (token_count as f32 / LEN_SATURATION_TOKENS).min(1.0)
    };
    // `len` doubles as the LENGTH CONFIDENCE of the two rate axes that are
    // degenerate at the short end (see the axis notes above).
    let ttr = if token_count == 0 {
        0.0
    } else {
        len * (lowered.iter().collect::<BTreeSet<_>>().len() as f32 / token_count as f32)
    };
    let entity_density = if token_count == 0 {
        0.0
    } else {
        let denominator = token_count.max(ENTITY_DENSITY_MIN_TOKENS) as f32;
        let density = entity_mentions(&raw, known_names) as f32 / denominator;
        (density / ENTITY_DENSITY_SATURATION).min(1.0)
    };
    let novelty = len * novelty_of(&lowered, novelty_window);
    let role_score = role_weight(role);

    let features = BTreeMap::from([
        (PREFILTER_FEATURE_LEN, len),
        (PREFILTER_FEATURE_TTR, ttr),
        (PREFILTER_FEATURE_ENTITY_DENSITY, entity_density),
        (PREFILTER_FEATURE_NOVELTY, novelty),
        (PREFILTER_FEATURE_ROLE, role_score),
    ]);

    let weights = &config.weights;
    let total = weights.total();
    let score = if total > 0.0 {
        (weights.len * len
            + weights.ttr * ttr
            + weights.entity_density * entity_density
            + weights.novelty * novelty
            + weights.role * role_score)
            / total
    } else {
        // Unreachable through a validated config; a zero-mass vector scores
        // zero rather than dividing by it.
        0.0
    };

    PrefilterVerdict {
        pass: score >= config.threshold,
        score,
        features,
        estimated_tokens: estimated_prompt_tokens(text),
    }
}

/// `1 - containment`: the share of this turn's shingles the window has NOT
/// already seen. An empty window makes everything novel; an empty turn has
/// nothing new to say.
fn novelty_of(tokens: &[String], window: &NoveltyWindow) -> f32 {
    let mine = shingles(tokens);
    if mine.is_empty() {
        return 0.0;
    }
    if window.is_empty() {
        return 1.0;
    }
    let seen = mine
        .iter()
        .filter(|shingle| window.contains(shingle.as_str()))
        .count();
    1.0 - (seen as f32 / mine.len() as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Entity-dense, high-value turns beside filler, in one fixture corpus (copied from
    /// `crates/oneiron/src/dreamer_prefilter/tests.rs`, its names replaced by made-up ones).
    /// `true` = the turn a human would want extracted.
    const CORPUS: [(SpeakerRole, &str, bool); 10] = [
        (
            SpeakerRole::User,
            "Aster moved to Lakeport last March and started at Examplesoft as a localization lead.",
            true,
        ),
        (SpeakerRole::User, "ok", false),
        (
            SpeakerRole::User,
            "My cardiologist Dr. Brightwater scheduled the stress test for the fourteenth at Mercy General.",
            true,
        ),
        (SpeakerRole::Assistant, "Got it.", false),
        (
            SpeakerRole::User,
            "We signed the lease on the Riverside apartment; rent is 148000 yen and Corin co-signed it.",
            true,
        ),
        (SpeakerRole::User, "yeah sure", false),
        (
            SpeakerRole::Assistant,
            "I switched the deploy pipeline from Jenkins to GitHub Actions after the Tuesday outage.",
            true,
        ),
        (SpeakerRole::User, "lol ok ok ok", false),
        (
            SpeakerRole::User,
            "I keep putting off packing for the move because doing it makes the whole thing feel real.",
            true,
        ),
        (SpeakerRole::Assistant, "thanks!", false),
    ];

    /// The batch as the old screen ran it: each turn scored against the window, then observed.
    fn screened(config: &PrefilterConfig) -> Vec<PrefilterVerdict> {
        let mut window = NoveltyWindow::new();
        CORPUS
            .iter()
            .map(|(role, text, _)| {
                let verdict = prefilter_turn(config, text, *role, &BTreeSet::new(), &window);
                window.observe(text);
                verdict
            })
            .collect()
    }

    #[test]
    fn the_corpus_separates_and_the_default_floor_keeps_every_turn() {
        let verdicts = screened(&PrefilterConfig::default());
        assert!(
            verdicts.iter().all(|v| v.pass),
            "threshold 0.0 keeps everything"
        );
        let lowest_valuable = CORPUS
            .iter()
            .zip(&verdicts)
            .filter(|(c, _)| c.2)
            .map(|(_, v)| v.score)
            .fold(f32::MAX, f32::min);
        let highest_filler = CORPUS
            .iter()
            .zip(&verdicts)
            .filter(|(c, _)| !c.2)
            .map(|(_, v)| v.score)
            .fold(f32::MIN, f32::max);
        assert!(
            lowest_valuable > highest_filler,
            "{lowest_valuable} vs {highest_filler}"
        );
        let config = PrefilterConfig {
            threshold: f32::midpoint(lowest_valuable, highest_filler),
            ..Default::default()
        };
        for ((_, text, valuable), verdict) in CORPUS.iter().zip(screened(&config)) {
            assert_eq!(verdict.pass, *valuable, "{text}");
            assert_eq!(
                verdict.decision(),
                if *valuable {
                    PREFILTER_DECISION_PASS
                } else {
                    PREFILTER_DECISION_SKIP
                }
            );
            assert!((0.0..=1.0).contains(&verdict.score));
            assert_eq!(verdict.features.len(), 5);
        }
    }

    /// SCAN C035: a turn past a scratch budget passes unscored, with no features, and holds its window place empty.
    #[test]
    fn a_turn_past_a_scratch_budget_passes_unscored_and_makes_nothing_less_novel() {
        let config = PrefilterConfig {
            threshold: 1.0,
            ..Default::default()
        };
        let over_text = "a ".repeat(PREFILTER_SCRATCH_MAX_TEXT_BYTES / 2 + 1);
        let over_token = "x".repeat(PREFILTER_SCRATCH_MAX_TOKEN_BYTES + 1);
        let over_count = "a ".repeat(PREFILTER_SCRATCH_MAX_TOKENS + 1);
        for text in [&over_text, &over_token, &over_count] {
            let verdict = prefilter_turn(
                &config,
                text,
                SpeakerRole::User,
                &BTreeSet::new(),
                &NoveltyWindow::new(),
            );
            assert_eq!(verdict, PrefilterVerdict::unscored_pass());
        }
        let mut window = NoveltyWindow::new();
        window.observe(&over_token);
        assert!(window.is_empty());
    }

    #[test]
    fn a_short_capitalized_turn_does_not_claim_full_density_and_a_run_is_one_mention() {
        assert_eq!(entity_mentions(&["Got", "it"], &BTreeSet::new()), 1);
        let verdict = prefilter_turn(
            &PrefilterConfig::default(),
            "Got it.",
            SpeakerRole::User,
            &BTreeSet::new(),
            &NoveltyWindow::new(),
        );
        assert!(verdict.features[PREFILTER_FEATURE_ENTITY_DENSITY] < 1.0);
        assert_eq!(
            entity_mentions(
                &["met", "Kai", "Lane", "at", "Port", "Station"],
                &BTreeSet::new()
            ),
            2
        );
        assert_eq!(
            entity_mentions(&["The", "It's", "we"], &BTreeSet::from(["we".to_owned()])),
            1
        );
    }

    #[test]
    fn what_was_just_said_is_not_novel_and_the_window_forgets_after_eight_turns() {
        let text = "the quarterly report goes to the board on friday";
        let mut window = NoveltyWindow::new();
        window.observe(text);
        let config = PrefilterConfig::default();
        let again = prefilter_turn(&config, text, SpeakerRole::User, &BTreeSet::new(), &window);
        assert_eq!(again.features[PREFILTER_FEATURE_NOVELTY], 0.0);
        for filler in 0..NOVELTY_WINDOW_TURNS {
            window.observe(&format!("unrelated words number {filler}"));
        }
        let later = prefilter_turn(&config, text, SpeakerRole::User, &BTreeSet::new(), &window);
        assert!(later.features[PREFILTER_FEATURE_NOVELTY] > 0.0);
    }

    #[test]
    fn a_config_that_cannot_score_is_refused() {
        assert!(validate_prefilter_config(&PrefilterConfig::default()).is_ok());
        let weights = PrefilterWeights::default();
        for bad in [
            PrefilterConfig {
                threshold: f32::NAN,
                weights,
            },
            PrefilterConfig {
                threshold: 1.5,
                weights,
            },
            PrefilterConfig {
                threshold: 0.5,
                weights: PrefilterWeights {
                    role: -0.1,
                    ..weights
                },
            },
            PrefilterConfig {
                threshold: 0.5,
                weights: PrefilterWeights {
                    len: f32::INFINITY,
                    ..weights
                },
            },
            PrefilterConfig {
                threshold: 0.5,
                weights: PrefilterWeights {
                    len: 0.0,
                    ttr: 0.0,
                    entity_density: 0.0,
                    novelty: 0.0,
                    role: 0.0,
                },
            },
            PrefilterConfig {
                threshold: 0.5,
                weights: PrefilterWeights {
                    len: f32::MAX,
                    ttr: f32::MAX,
                    ..weights
                },
            },
        ] {
            assert!(validate_prefilter_config(&bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_role_axis_weighs_the_owner_and_a_counterparty_alike_and_tool_text_at_zero() {
        assert_eq!(
            role_weight(SpeakerRole::User),
            role_weight(SpeakerRole::Counterparty)
        );
        assert!(role_weight(SpeakerRole::Assistant) < 1.0);
        for other in [
            SpeakerRole::System,
            SpeakerRole::Tool,
            SpeakerRole::Injected,
            SpeakerRole::Unknown,
        ] {
            assert_eq!(role_weight(other), 0.0);
        }
        assert_eq!(estimated_prompt_tokens("abcde"), 2);
    }
}
