// PORTED FROM crates/oneiron/src/skill_reliability/posterior.rs @ fc850abbb26
// floor_decision, pick_head: PORTED FROM crates/oneiron/src/skill_reliability/floor.rs @ fc850abbb26
// origin_of, scan_cleared_the_bytes: PORTED FROM crates/oneiron/src/skill_reliability/provenance.rs @ fc850abbb26
// charging_share, latest_amended_verdicts: PORTED FROM crates/oneiron/src/skill_reliability/amended.rs @ fc850abbb26
// combine_person_observation: PORTED FROM crates/oneiron/src/skill_reliability/projector.rs @ fc850abbb26
// OutcomeTally, tally_outcomes: PORTED FROM crates/oneiron/src/skill_reliability/ledger.rs @ fc850abbb26
// beta_mean, beta_std_dev, lower bound: PORTED FROM crates/oneiron-contracts/src/posterior.rs @ fc850abbb26
//! One estimate for each skill, executor and type of task: a Beta(alpha, beta) over the skill's success rate. Own
//! runs are evidence; everything else is the prior, which starts by the skill's origin. A low estimate asks for an
//! archive and archives nothing (that is the spine's question, under `attribution.retire.under` and `.after`).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// The z of the one-sided 95% lower bound.
const LOWER_BOUND_Z: f64 = 1.645;

/// Where a skill came from; its estimate's prior is keyed by it (Settings `attribution.prior.*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillOrigin {
    /// Imported, and a scan cleared its content hash.
    Vetted,
    /// Written by a person here (a conversion, a fork, by hand).
    Human,
    /// Imported with no clean scan of its bytes, or with no content hash to check.
    Unvetted,
    /// Made by a model (distilled, converted from a conversation).
    Generated,
}

impl SkillOrigin {
    /// The Setting key holding this origin's prior.
    #[must_use]
    pub const fn prior_key(self) -> &'static str {
        match self {
            Self::Vetted => "attribution.prior.vetted",
            Self::Human => "attribution.prior.human",
            Self::Unvetted => "attribution.prior.unvetted",
            Self::Generated => "attribution.prior.generated",
        }
    }

    /// Today's prior for this origin as `[successes, failures]`, the key's default. The order is the point: bytes a
    /// scan cleared start optimistic, a person's own skill trusted but unproven, an unvetted import even, and a
    /// model's distillate weak: it has to earn its place against skills someone vouched for.
    #[must_use]
    pub const fn default_prior(self) -> [i64; 2] {
        match self {
            Self::Vetted => [3, 1],
            Self::Human => [2, 1],
            Self::Unvetted => [1, 1],
            Self::Generated => [1, 2],
        }
    }
}

/// What is known of where a skill's bytes came from, as the spine reads it from `skills` and `hubs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OriginFacts {
    /// A model made it.
    pub generated: bool,
    /// It was imported (else a person wrote it here).
    pub imported: bool,
    /// It carries a content hash to check.
    pub has_content_hash: bool,
    /// A hub vouches for exactly these bytes.
    pub hub_vouches: bool,
    /// A scan verdict on these bytes cleared them ([`scan_cleared_the_bytes`]) and stands with its owner's answer.
    pub scan_cleared: bool,
}

/// The origin a skill's prior is keyed by. The top prior needs BOTH halves: a hub carried these bytes AND a scan
/// cleared them; a clean scan of bytes no hub vouches for, or a hub over bytes nobody scanned, is unvetted.
#[must_use]
pub const fn origin_of(facts: OriginFacts) -> SkillOrigin {
    if facts.generated {
        SkillOrigin::Generated
    } else if !facts.imported {
        SkillOrigin::Human
    } else if facts.has_content_hash && facts.hub_vouches && facts.scan_cleared {
        SkillOrigin::Vetted
    } else {
        SkillOrigin::Unvetted
    }
}

/// Whether a scan verdict cleared the bytes it names: `clean`, and a governance that is not `prohibited` (the one
/// axis on the verdict that is not the scanner's own opinion; risk and completeness are already in `verdict`).
#[must_use]
pub fn scan_cleared_the_bytes(verdict: Option<&str>, governance: Option<&str>) -> bool {
    verdict == Some("clean") && governance != Some("prohibited")
}

/// Why an estimate is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstimateRefusal {
    /// Alpha or beta is not a finite number above zero.
    NotPositive,
}

/// One outcome as the estimate folds it: a win, or a loss with its weight (a share of blame).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AttributedOutcome {
    pub win: bool,
    pub loss: f32,
}

/// A Beta(alpha, beta) over one skill's success rate. Both stay above zero: the prior is positive and outcomes add.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ReliabilityEstimate {
    pub alpha: f32,
    pub beta: f32,
}

impl ReliabilityEstimate {
    /// The estimate a prior `[successes, failures]` gives. A value under one (or a malformed list) falls back to the
    /// origin's default: a prior is never zero.
    #[must_use]
    pub fn from_prior(origin: SkillOrigin, prior: Option<[i64; 2]>) -> Self {
        let [alpha, beta] = match prior {
            Some([s, f]) if s >= 1 && f >= 1 => [s, f],
            _ => origin.default_prior(),
        };
        Self { alpha: count_weight(alpha), beta: count_weight(beta) }
    }

    /// A stored estimate, refused unless both parameters are finite and above zero.
    ///
    /// # Errors
    ///
    /// [`EstimateRefusal::NotPositive`].
    pub fn checked(alpha: f32, beta: f32) -> Result<Self, EstimateRefusal> {
        if !alpha.is_finite() || !beta.is_finite() || alpha <= 0.0 || beta <= 0.0 {
            return Err(EstimateRefusal::NotPositive);
        }
        Ok(Self { alpha, beta })
    }

    /// Folds one plain outcome in: a win adds one to alpha, a loss one to beta.
    pub fn apply(&mut self, win: bool) {
        if win {
            self.alpha += 1.0;
        } else {
            self.beta += 1.0;
        }
    }

    /// Folds one attributed outcome in, as the projection does: a win adds one to alpha, a loss its weight to beta.
    /// A weight that is not a finite number at or above zero adds nothing, so beta stays above zero.
    pub fn apply_attributed(&mut self, outcome: AttributedOutcome) {
        if outcome.win {
            self.apply(true);
        } else if outcome.loss.is_finite() && outcome.loss > 0.0 {
            self.beta += outcome.loss;
        }
    }

    /// Prior weight plus attributed outcomes.
    #[must_use]
    pub fn observations(&self) -> f32 {
        self.alpha + self.beta
    }

    /// The mean.
    #[must_use]
    pub fn mean(&self) -> f32 {
        narrow(beta_mean(f64::from(self.alpha), f64::from(self.beta)))
    }

    /// The one-sided 95% lower bound, `mean - 1.645 sigma`, clamped to `0..=1`, with the normal approximation on
    /// purpose: it is the same sigma the selection bonus rides, so the two ends never disagree about how uncertain
    /// an estimate is. Beta(3, 1) gives about 0.43; Beta(91, 11) about 0.84.
    #[must_use]
    pub fn lower_bound(&self) -> f32 {
        let (alpha, beta) = (f64::from(self.alpha), f64::from(self.beta));
        narrow((beta_mean(alpha, beta) - LOWER_BOUND_Z * beta_std_dev(alpha, beta)).clamp(0.0, 1.0))
    }

    /// The ranking key when skills are picked: the mean plus `c sigma sqrt(2 ln(N + 1))` over `total_pulls` across
    /// the candidates, with `c` the Setting `attribution.pick.explore` (per mille; 250 today). Not clamped to one: a
    /// cap would flatten exactly the estimates exploring is meant to tell apart. No quota anywhere in this path:
    /// shadowing is prevented by the bonus. With 250, two lucky pulls never outrank a hundred observed ones, while an
    /// equal mean with a wider estimate still ranks above the well-pulled one.
    #[must_use]
    pub fn pick_score(&self, total_pulls: u32, explore_per_mille: i64) -> f32 {
        #[expect(clippy::cast_precision_loss, reason = "a per-mille value in 0..=1_000_000 is exact in f64")]
        let explore = explore_per_mille.clamp(0, 1_000_000) as f64 / 1000.0;
        let horizon = (2.0 * (f64::from(total_pulls.max(1)) + 1.0).ln()).sqrt();
        let (alpha, beta) = (f64::from(self.alpha), f64::from(self.beta));
        narrow(f64::from(self.mean()) + explore * beta_std_dev(alpha, beta) * horizon)
    }
}

/// One estimate cell's outcomes, counted: wins, whole losses, the summed `skill_defect` shares of amended pieces of
/// work, and every counted piece in order (each one is cited, FIX 8987).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OutcomeTally {
    pub wins: u32,
    pub losses: u32,
    pub shares: f32,
    pub cited: Vec<String>,
}

impl OutcomeTally {
    /// The estimate this tally makes from `prior`: alpha plus the wins, beta plus the losses and the shares.
    #[must_use]
    pub fn estimate(&self, prior: ReliabilityEstimate) -> ReliabilityEstimate {
        #[expect(clippy::cast_precision_loss, reason = "counts weight an f32 estimate; the ratio is what is read")]
        let (wins, losses) = (self.wins as f32, self.losses as f32);
        ReliabilityEstimate { alpha: prior.alpha + wins, beta: prior.beta + losses + self.shares }
    }
}

/// Counts one cell's outcomes, one record for each piece of work: an amended piece counts as its `skill_defect`
/// share alone, in place of what its try recorded, and still counts when its try recorded nothing; a displaced
/// try counts nothing; the rest count as a win or a whole loss. In the order of the pieces' ids, so the same rows
/// give the same tally. A share that is not a finite fraction counts nothing.
#[must_use]
pub fn tally_outcomes(
    tries: impl IntoIterator<Item = (String, bool)>,
    mut amended_shares: BTreeMap<String, f32>,
    displaced: &BTreeSet<String>,
) -> OutcomeTally {
    let mut records: Vec<(String, Option<bool>, f32)> = Vec::new();
    for (receipt, win) in tries {
        if let Some(share) = amended_shares.remove(&receipt) {
            records.push((receipt, None, share));
        } else if !displaced.contains(&receipt) {
            records.push((receipt, Some(win), 0.0));
        }
    }
    records.extend(amended_shares.into_iter().map(|(receipt, share)| (receipt, None, share)));
    records.sort_by(|left, right| left.0.cmp(&right.0));
    let mut tally = OutcomeTally::default();
    for (receipt, counted, share) in records {
        match counted {
            Some(true) => tally.wins = tally.wins.saturating_add(1),
            Some(false) => tally.losses = tally.losses.saturating_add(1),
            None if share.is_finite() => tally.shares += share.clamp(0.0, 1.0),
            None => {}
        }
        tally.cited.push(receipt);
    }
    tally
}

/// A `skill_defect` share of an amended piece of work that charges: finite and in `(0, 1]`. Zero is a withdrawn
/// verdict, which keeps the try's place and charges nothing.
#[must_use]
pub fn charging_share(share: f32) -> bool {
    share > 0.0 && share <= 1.0
}

/// One verdict on an amended piece of work: the skill, the try it came from, the amendment, when, and the share.
#[derive(Debug, Clone, PartialEq)]
pub struct AmendedVerdict<Skill> {
    pub skill: Skill,
    pub try_receipt: String,
    pub amendment_receipt: String,
    pub at: u64,
    pub share: f32,
}

/// The later verdict for each skill and try: by moment, then by the amendment's id. The same rows give the same
/// answer whatever their order.
#[must_use]
pub fn latest_amended_verdicts<Skill: Ord + Copy>(verdicts: &[AmendedVerdict<Skill>]) -> Vec<&AmendedVerdict<Skill>> {
    let mut latest: BTreeMap<(Skill, &str), &AmendedVerdict<Skill>> = BTreeMap::new();
    for verdict in verdicts {
        let held = latest.entry((verdict.skill, verdict.try_receipt.as_str())).or_insert(verdict);
        if (verdict.at, &verdict.amendment_receipt) > (held.at, &held.amendment_receipt) {
            *held = verdict;
        }
    }
    latest.into_values().collect()
}

/// Two candidates for the observation a credited person's row stands on, combined: any standing loss wins over a
/// win; otherwise the heavier weight stands. Order does not matter, so passes that restate concurrently agree.
#[must_use]
pub fn combine_person_observation(a: Option<(bool, f64)>, b: Option<(bool, f64)>) -> Option<(bool, f64)> {
    match (a, b) {
        (None, c) | (c, None) => c,
        (Some((false, w1)), Some((false, w2))) => Some((false, w1.max(w2))),
        (Some((true, w1)), Some((true, w2))) => Some((true, w1.max(w2))),
        (Some((false, w)), _) | (_, Some((false, w))) => Some((false, w)),
    }
}

/// What the floor says of one estimate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloorDecision {
    /// Too few outcomes, or a lower bound at or above the floor: no question, and an open one is closed.
    Clear,
    /// Enough evidence says the skill is weak: one question to the holders of the archive (none if one is open).
    Ask,
}

/// The floor over one estimate: `runs` own outcomes, the floor `attribution.retire.under` (per mille) and the count
/// `attribution.retire.after`, which is at least one (a lower count only brings the question earlier). A lower
/// bound on a bare prior measures ignorance, not weakness: every prior sits under the floor, so without the count
/// every new skill would be asked about.
#[must_use]
pub fn floor_decision(estimate: &ReliabilityEstimate, runs: f64, under_per_mille: i64, after: i64) -> FloorDecision {
    #[expect(clippy::cast_precision_loss, reason = "a count clamped to 1..=2^31 is exact in f64")]
    let after = after.clamp(1, 1 << 31) as f64;
    if runs < after || estimate.lower_bound() >= crate::split::floor_from_per_mille(under_per_mille) {
        FloorDecision::Clear
    } else {
        FloorDecision::Ask
    }
}

/// Of several stored estimates of one cell, the one the floor reads: the most runs, then the smallest id. The same
/// rows give the same head, whatever their order.
#[must_use]
pub fn pick_head<Id: Ord + Copy>(heads: &[(Id, f64)]) -> Option<Id> {
    heads
        .iter()
        .copied()
        .reduce(|held, next| {
            if next.1 > held.1 || (next.1.total_cmp(&held.1).is_eq() && next.0 < held.0) { next } else { held }
        })
        .map(|(id, _)| id)
}

/// The Beta mean, computed by ratio so that neither parameter overflows.
#[must_use]
pub fn beta_mean(alpha: f64, beta: f64) -> f64 {
    if alpha <= beta {
        let ratio = alpha / beta;
        ratio / (1.0 + ratio)
    } else {
        1.0 / (1.0 + beta / alpha)
    }
}

/// The Beta standard deviation; a sum past `f64::MAX` reads as no spread.
#[must_use]
pub fn beta_std_dev(alpha: f64, beta: f64) -> f64 {
    let mean = beta_mean(alpha, beta);
    (mean * (1.0 - mean) / (alpha + beta + 1.0)).sqrt()
}

#[expect(clippy::cast_possible_truncation, reason = "f64 arithmetic narrowed to the f32 the estimate stores")]
fn narrow(value: f64) -> f32 {
    value as f32
}

/// A count as estimate weight. Past 2^24 an f32 stops holding every integer; the ratio is what is read.
#[expect(clippy::cast_precision_loss, reason = "counts weight an f32 estimate; the ratio is what is read")]
fn count_weight(count: i64) -> f32 {
    count as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn priors_by_origin_keep_their_order_and_a_bad_setting_falls_back() {
        let means: Vec<f32> = [SkillOrigin::Vetted, SkillOrigin::Human, SkillOrigin::Unvetted, SkillOrigin::Generated]
            .map(|o| ReliabilityEstimate::from_prior(o, None).mean())
            .to_vec();
        assert!(means.windows(2).all(|w| w[0] > w[1]), "{means:?}");
        assert_eq!(
            ReliabilityEstimate::from_prior(SkillOrigin::Human, Some([0, 5])),
            ReliabilityEstimate { alpha: 2.0, beta: 1.0 }
        );
        assert_eq!(ReliabilityEstimate::checked(0.0, 1.0), Err(EstimateRefusal::NotPositive));
        assert_eq!(ReliabilityEstimate::checked(f32::NAN, 1.0), Err(EstimateRefusal::NotPositive));
    }

    #[test]
    fn two_lucky_pulls_never_outrank_a_hundred_observed_and_an_equal_mean_wider_estimate_ranks_above() {
        let lucky = ReliabilityEstimate { alpha: 3.0, beta: 1.0 };
        let proven = ReliabilityEstimate { alpha: 91.0, beta: 11.0 };
        assert!((lucky.lower_bound() - 0.43).abs() < 0.01, "{}", lucky.lower_bound());
        assert!((proven.lower_bound() - 0.84).abs() < 0.01, "{}", proven.lower_bound());
        assert!(lucky.pick_score(102, 250) < proven.pick_score(102, 250));
        let wide = ReliabilityEstimate { alpha: 3.0, beta: 1.0 };
        let narrow_one = ReliabilityEstimate { alpha: 75.0, beta: 25.0 };
        assert!(wide.pick_score(104, 250) > narrow_one.pick_score(104, 250));
    }

    #[test]
    fn a_weighted_loss_adds_its_weight_and_a_bad_weight_adds_nothing() {
        let mut e = ReliabilityEstimate { alpha: 1.0, beta: 1.0 };
        e.apply_attributed(AttributedOutcome { win: false, loss: 0.5 });
        e.apply_attributed(AttributedOutcome { win: false, loss: f32::NAN });
        e.apply_attributed(AttributedOutcome { win: false, loss: -3.0 });
        e.apply_attributed(AttributedOutcome { win: true, loss: 9.0 });
        assert_eq!(e, ReliabilityEstimate { alpha: 2.0, beta: 1.5 });
        assert!((e.observations() - 3.5).abs() < f32::EPSILON);
    }

    #[test]
    fn the_top_prior_needs_a_hub_and_a_clean_scan_and_a_prohibited_scan_clears_nothing() {
        let imported = OriginFacts { imported: true, has_content_hash: true, ..OriginFacts::default() };
        assert_eq!(origin_of(OriginFacts { hub_vouches: true, scan_cleared: true, ..imported }), SkillOrigin::Vetted);
        assert_eq!(origin_of(OriginFacts { scan_cleared: true, ..imported }), SkillOrigin::Unvetted);
        assert_eq!(origin_of(OriginFacts { hub_vouches: true, ..imported }), SkillOrigin::Unvetted);
        assert_eq!(origin_of(OriginFacts::default()), SkillOrigin::Human);
        assert_eq!(origin_of(OriginFacts { generated: true, ..imported }), SkillOrigin::Generated);
        assert!(scan_cleared_the_bytes(Some("clean"), None));
        assert!(!scan_cleared_the_bytes(Some("clean"), Some("prohibited")));
        assert!(!scan_cleared_the_bytes(Some("suspicious"), None));
    }

    #[test]
    fn the_later_verdict_on_an_amended_piece_stands_whatever_the_order() {
        let v = |at, amendment: &str, share| AmendedVerdict {
            skill: 1u8,
            try_receipt: "t".into(),
            amendment_receipt: amendment.into(),
            at,
            share,
        };
        let a = [v(5, "a2", 0.5), v(5, "a1", 0.2), v(3, "a9", 0.9)];
        let b = [v(3, "a9", 0.9), v(5, "a1", 0.2), v(5, "a2", 0.5)];
        assert_eq!(latest_amended_verdicts(&a), latest_amended_verdicts(&b));
        assert_eq!(latest_amended_verdicts(&a)[0].amendment_receipt, "a2");
        assert!(charging_share(1.0) && !charging_share(0.0) && !charging_share(f32::NAN) && !charging_share(1.5));
    }

    #[test]
    fn a_standing_loss_wins_the_person_row_and_the_heavier_weight_stands() {
        let cases = [(Some((true, 0.9)), Some((false, 0.1))), (Some((true, 0.2)), Some((true, 0.7))), (None, Some((false, 0.3)))];
        for (a, b) in cases {
            assert_eq!(combine_person_observation(a, b), combine_person_observation(b, a));
        }
        assert_eq!(combine_person_observation(Some((true, 0.9)), Some((false, 0.1))), Some((false, 0.1)));
        assert_eq!(combine_person_observation(Some((true, 0.2)), Some((true, 0.7))), Some((true, 0.7)));
        assert_eq!(combine_person_observation(None, None), None);
    }

    #[test]
    fn an_amended_piece_counts_its_share_alone_and_a_displaced_try_counts_nothing() {
        let tries = vec![("r3".to_owned(), true), ("r1".to_owned(), false), ("r2".to_owned(), true), ("r4".to_owned(), false)];
        let amended = BTreeMap::from([("r2".to_owned(), 0.25_f32), ("r9".to_owned(), 0.5)]);
        let displaced = BTreeSet::from(["r4".to_owned()]);
        let tally = tally_outcomes(tries, amended, &displaced);
        assert_eq!((tally.wins, tally.losses), (1, 1));
        assert!((tally.shares - 0.75).abs() < f32::EPSILON);
        assert_eq!(tally.cited, vec!["r1", "r2", "r3", "r9"]);
        let e = tally.estimate(ReliabilityEstimate { alpha: 1.0, beta: 1.0 });
        assert_eq!(e, ReliabilityEstimate { alpha: 2.0, beta: 2.75 });
    }

    #[test]
    fn the_floor_needs_evidence_and_asks_only_under_it() {
        let weak = ReliabilityEstimate { alpha: 1.0, beta: 9.0 };
        assert_eq!(floor_decision(&weak, 4.0, 250, 5), FloorDecision::Clear, "too few outcomes");
        assert_eq!(floor_decision(&weak, 8.0, 250, 5), FloorDecision::Ask);
        assert_eq!(floor_decision(&weak, 1.0, 250, 0), FloorDecision::Ask, "the count is at least one");
        assert_eq!(floor_decision(&weak, 0.0, 250, 0), FloorDecision::Clear);
        let strong = ReliabilityEstimate { alpha: 91.0, beta: 11.0 };
        assert_eq!(floor_decision(&strong, 100.0, 250, 5), FloorDecision::Clear);
        assert_eq!(pick_head(&[(7u64, 3.0), (2, 9.0), (1, 9.0)]), Some(1));
        assert_eq!(pick_head::<u64>(&[]), None);
    }
}
