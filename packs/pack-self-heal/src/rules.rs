// PORTED FROM crates/oneiron/src/self_heal/tripwires.rs @ fc850abbb26
// Also, in crates/oneiron/src/self_heal/: the queue-depth file and the refusal-detector file (both named for the old
// word for an ask, `..._depth.rs` and `..._detector.rs`) and centroid_evidence.rs (their pure rules).
//! The fixed rules (tier 1): each is closed-form over observations and calls no model. A source record that does not
//! read gives no observation. A rule opens a diagnostic and refuses, holds and slows nothing. Its four bounds are the
//! Settings `heal.rule.window`, `heal.rule.arrivals`, `heal.rule.drift` and `heal.rule.poor_searches`, handed in.

use crate::diagnostic::{
    ActorClass, Criticality, Detector, DiagnosticClass, DiagnosticDraft, Invariant, Observation,
    Refused, ReplayCoordinate, SourceKind,
};
use core_pack_api::base::fingerprint::{Fingerprinter, Id, Purpose};

/// The purpose of a window finding's replay hash.
pub const WINDOW_HASH_PURPOSE: Purpose = Purpose::new("heal.rule.window");
/// The purpose of a queue-depth finding's replay hash.
pub const QUEUE_DEPTH_HASH_PURPOSE: Purpose = Purpose::new("heal.rule.queue_depth");
/// The purpose of a centroid corpus's revision.
pub const CENTROID_CORPUS_PURPOSE: Purpose = Purpose::new("heal.rule.centroid_corpus");
/// Ceiling in code on the labels of one centroid corpus (new: a caller chooses the count).
pub const MAX_CENTROID_LABELS: usize = 1_000_000;
/// Ceiling in code on the length of one vector (new: the outside chooses it).
pub const MAX_VECTOR_LEN: usize = 65_536;

/// The four bounds of the fixed rules, read from their Settings (defaults 600 seconds, 1000, 100, 32).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuleBounds {
    /// `heal.rule.window`: seconds one window reaches back from its end.
    pub window_secs: u64,
    /// `heal.rule.arrivals`: asks waiting (in the window, or in the whole tray) that open a diagnostic.
    pub arrivals: u64,
    /// `heal.rule.drift`: writes of one actor in the window, above their recorded criticality.
    pub drift: u64,
    /// `heal.rule.poor_searches`: degraded searches in the window.
    pub poor_searches: u64,
}

impl RuleBounds {
    /// Today's defaults, the old `TripwireBounds::default`.
    pub const DEFAULTS: RuleBounds = RuleBounds {
        window_secs: 600,
        arrivals: 1_000,
        drift: 100,
        poor_searches: 32,
    };

    /// The bounds from the four Settings' values; `None` unless every one is positive (the old `valid`).
    pub fn from_settings(
        window_secs: i64,
        arrivals: i64,
        drift: i64,
        poor_searches: i64,
    ) -> Option<RuleBounds> {
        let positive = |v: i64| u64::try_from(v).ok().filter(|v| *v > 0);
        Some(RuleBounds {
            window_secs: positive(window_secs)?,
            arrivals: positive(arrivals)?,
            drift: positive(drift)?,
            poor_searches: positive(poor_searches)?,
        })
    }

    /// A positive window and positive thresholds.
    pub fn valid(self) -> bool {
        self.window_secs > 0 && self.arrivals > 0 && self.drift > 0 && self.poor_searches > 0
    }
}

/// A finding drawn from one observation: the system reports, normal, expected 1, actual 0, delta -1, the
/// observation's digest as replay hash, its source (the receipt's id, never a label a caller wrote) as run
/// coordinate and as the one evidence id, valid from when it was observed (the old `draft`).
pub fn finding_from(
    detector: &str,
    class: DiagnosticClass,
    source: SourceKind,
    observation: &Observation,
) -> DiagnosticDraft {
    DiagnosticDraft {
        detector: detector.into(),
        class,
        signal: None,
        actor_class: ActorClass::System,
        actor: None,
        source,
        criticality: Criticality::Normal,
        expected: Invariant::Count(1),
        actual: Invariant::Count(0),
        delta: Invariant::int(-1),
        replay: ReplayCoordinate {
            content_hash: observation.payload_digest,
            run_ref: Some(observation.source.to_hex()),
            checkpoint_ref: None,
        },
        evidence: vec![observation.source],
        valid_from: observation.observed_at,
        valid_to: None,
    }
}

/// A rule over one kind of observation: its detector id, the kind it reads, the class and source it files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KindRule {
    pub detector: &'static str,
    pub kind: &'static str,
    pub class: DiagnosticClass,
    pub source: SourceKind,
}

/// The point rules: one finding for each observation of the kind.
pub const POINT_RULES: [KindRule; 6] = [
    KindRule {
        detector: "retrieval.miss.v1",
        kind: KIND_RETRIEVAL_MISS,
        class: DiagnosticClass::RetrievalMiss,
        source: SourceKind::RetrievalTelemetry,
    },
    KindRule {
        detector: "consolidation.error.v1",
        kind: KIND_CONSOLIDATION_ERROR,
        class: DiagnosticClass::ConsolidationError,
        source: SourceKind::Receipt,
    },
    KindRule {
        detector: "dreamer.degenerate.v1",
        kind: KIND_DREAMER_DEGENERATE,
        class: DiagnosticClass::DreamerRunDegenerate,
        source: SourceKind::DreamerEventDag,
    },
    KindRule {
        detector: "conversation.silent.v1",
        kind: KIND_CONVERSATION_SILENT,
        class: DiagnosticClass::SilentConversationDegradation,
        source: SourceKind::DreamerEventDag,
    },
    KindRule {
        detector: "mcp.rejected.v1",
        kind: KIND_MCP_REJECTED,
        class: DiagnosticClass::McpActionRejected,
        source: SourceKind::Receipt,
    },
    // An explicit refusal of an ask by a person, not a guess whether it was justified (the old refusal detector).
    KindRule {
        detector: "ask.refused.v1",
        kind: KIND_ASK_REFUSED,
        class: DiagnosticClass::AskRefused,
        source: SourceKind::Receipt,
    },
];

/// The window rules: one finding when the count of the kind inside the window reaches its threshold.
pub const ASK_STORM: KindRule = KindRule {
    detector: "ask.storm.v1",
    kind: KIND_ASK_WAITING,
    class: DiagnosticClass::AskRefused,
    source: SourceKind::Receipt,
};
pub const PREDICATE_DRIFT: KindRule = KindRule {
    detector: "predicate.drift.v1",
    kind: KIND_PREDICATE_DRIFT,
    class: DiagnosticClass::ConsolidationError,
    source: SourceKind::Receipt,
};
pub const RETRIEVAL_REGRESSION: KindRule = KindRule {
    detector: "retrieval.regression.v1",
    kind: KIND_RETRIEVAL_DEGRADED,
    class: DiagnosticClass::RetrievalMiss,
    source: SourceKind::RetrievalTelemetry,
};
/// The whole-tray rule: every ask still waiting, however long ago it came.
pub const QUEUE_DEPTH: KindRule = KindRule {
    detector: "ask.queue_depth.v1",
    kind: KIND_ASK_QUEUED,
    class: DiagnosticClass::AskRefused,
    source: SourceKind::Receipt,
};

pub const KIND_RETRIEVAL_MISS: &str = "retrieval_miss";
pub const KIND_RETRIEVAL_DEGRADED: &str = "retrieval_degraded";
pub const KIND_CONSOLIDATION_ERROR: &str = "consolidation_error";
pub const KIND_DREAMER_DEGENERATE: &str = "dreamer_degenerate";
pub const KIND_CONVERSATION_SILENT: &str = "conversation_silent";
pub const KIND_MCP_REJECTED: &str = "mcp_rejected";
pub const KIND_ASK_REFUSED: &str = "ask_refused";
pub const KIND_ASK_WAITING: &str = "ask_waiting";
pub const KIND_ASK_QUEUED: &str = "ask_queued";
pub const KIND_PREDICATE_DRIFT: &str = "predicate_drift";

impl Detector for KindRule {
    fn detector_id(&self) -> &str {
        self.detector
    }
    fn detect(&self, observations: &[Observation]) -> Vec<DiagnosticDraft> {
        observations
            .iter()
            .filter(|o| o.kind == self.kind)
            .map(|o| finding_from(self.detector, self.class, self.source, o))
            .collect()
    }
}

/// A count rule's finding: the last observation counted is its evidence; expected the threshold, actual the count,
/// delta their difference.
fn count_finding(
    rule: KindRule,
    counted: &[&Observation],
    threshold: u64,
    hash: Id,
) -> Option<DiagnosticDraft> {
    let count = counted.len() as u64;
    if count < threshold {
        return None;
    }
    let mut finding = finding_from(rule.detector, rule.class, rule.source, counted.last()?);
    finding.expected = Invariant::Count(threshold);
    finding.actual = Invariant::Count(count);
    finding.delta = Invariant::Count(count - threshold);
    finding.replay.content_hash = *hash.as_bytes();
    Some(finding)
}

/// A window rule over a pinned working set: the observations of `rule.kind` in `(end - window, end]`; at least
/// `threshold` of them open one finding, its replay hash over each counted digest, then `end` and `threshold`.
/// Invalid bounds give nothing.
pub fn window_finding(
    rule: KindRule,
    observations: &[Observation],
    bounds: RuleBounds,
    end: u64,
    threshold: u64,
    actor: Option<Id>,
) -> Option<DiagnosticDraft> {
    if !bounds.valid() || threshold == 0 {
        return None;
    }
    let from = end.saturating_sub(bounds.window_secs);
    let counted: Vec<&Observation> = observations
        .iter()
        .filter(|o| o.kind == rule.kind && o.observed_at > from && o.observed_at <= end)
        .collect();
    let mut hash = Fingerprinter::new(WINDOW_HASH_PURPOSE);
    counted.iter().for_each(|o| {
        hash.part(&o.payload_digest);
    });
    hash.u64(end).u64(threshold);
    let mut finding = count_finding(rule, &counted, threshold, hash.finish())?;
    finding.actor = actor;
    Some(finding)
}

/// The whole-tray rule over one read of the tray at `snapshot_at`: every queued ask counts; at least
/// `bounds.arrivals` open one finding valid from the read, its replay hash over each digest in tray order, then
/// the read's moment and the threshold. Its evidence is the newest row in the pinned order.
pub fn queue_depth_finding(
    observations: &[Observation],
    bounds: RuleBounds,
    snapshot_at: u64,
) -> Option<DiagnosticDraft> {
    if !bounds.valid() {
        return None;
    }
    let queued: Vec<&Observation> = observations
        .iter()
        .filter(|o| o.kind == QUEUE_DEPTH.kind)
        .collect();
    let mut hash = Fingerprinter::new(QUEUE_DEPTH_HASH_PURPOSE);
    queued.iter().for_each(|o| {
        hash.part(&o.payload_digest);
    });
    hash.u64(snapshot_at).u64(bounds.arrivals);
    let mut finding = count_finding(QUEUE_DEPTH, &queued, bounds.arrivals, hash.finish())?;
    finding.valid_from = snapshot_at;
    Some(finding)
}

/// Which bound a window rule reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Threshold {
    Arrivals,
    Drift,
    PoorSearches,
}

/// A window rule as a [`Detector`]: the storm (`Arrivals`), the drift of one actor (`Drift`, with `actor`) and the
/// regression of searches (`PoorSearches`).
#[derive(Clone, Copy, Debug)]
pub struct WindowDetector {
    pub rule: KindRule,
    pub threshold: Threshold,
    pub bounds: RuleBounds,
    pub end: u64,
    pub actor: Option<Id>,
}

impl Detector for WindowDetector {
    fn detector_id(&self) -> &str {
        self.rule.detector
    }
    fn detect(&self, observations: &[Observation]) -> Vec<DiagnosticDraft> {
        let threshold = match self.threshold {
            Threshold::Arrivals => self.bounds.arrivals,
            Threshold::Drift => self.bounds.drift,
            Threshold::PoorSearches => self.bounds.poor_searches,
        };
        window_finding(
            self.rule,
            observations,
            self.bounds,
            self.end,
            threshold,
            self.actor,
        )
        .into_iter()
        .collect()
    }
}

/// How a search ran: its execution tier (the old `RetrievalQuality`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchQuality {
    Full,
    Degraded,
    Passthrough,
}

/// How an old Gate receipt ended: its closed list of outcomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GateOutcome {
    Allow,
    Pending,
    Deny,
    Approved,
    ApprovedAmended,
    Rejected,
    LetGo,
    Superseded,
    Retracted,
    Invalidated,
    Revoked,
    Noted,
}

/// The facts of one receipt the receipt rules read. `outcome` is `None` for a receipt of another family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReceiptFacts<'a> {
    pub receipt: Id,
    pub at: u64,
    /// The receipt is the Gate's.
    pub from_gate: bool,
    pub outcome: Option<GateOutcome>,
    /// The `content_kind` field the receipt recorded.
    pub content_kind: Option<&'a str>,
    /// The reasons the Gate recorded, in order.
    pub trace: &'a [String],
    /// The `criticality` field the receipt recorded.
    pub recorded_criticality: Option<&'a str>,
    /// The hash of the stored receipt's bytes.
    pub digest: [u8; 32],
}

/// The reason prefix of a refusal at the pre-commit of a dreamer's write.
pub const DREAMER_PRECOMMIT_REFUSAL: &str = "gate.deny.dreamer_precommit.";

impl ReceiptFacts<'_> {
    /// A refused consolidation: the Gate denied a claim at a dreamer's pre-commit.
    pub fn consolidation_refusal(&self) -> Option<Observation> {
        let refused = self.from_gate
            && self.outcome == Some(GateOutcome::Deny)
            && self.content_kind == Some("claim")
            && self
                .trace
                .iter()
                .any(|r| r.starts_with(DREAMER_PRECOMMIT_REFUSAL));
        refused.then(|| observed(self.receipt, KIND_CONSOLIDATION_ERROR, self.at, self.digest))
    }

    /// A drift write: allowed or waiting, recorded as normal, of a predicate the policy now marks critical (the
    /// caller reads that mark). The caller groups drift writes by their actor and runs the drift rule per actor; a
    /// receipt with no actor or no predicate is not one.
    pub fn drift_write(&self, predicate_now_critical: bool) -> Option<Observation> {
        let drift = self.from_gate
            && matches!(
                self.outcome,
                Some(GateOutcome::Allow | GateOutcome::Pending)
            )
            && self.recorded_criticality == Some("normal")
            && predicate_now_critical;
        drift.then(|| observed(self.receipt, KIND_PREDICATE_DRIFT, self.at, self.digest))
    }

    /// A waiting ask: a receipt still pending whose current tray row is for this same decision; observed at the
    /// moment the tray row was made. A row for another decision, or none, gives nothing.
    pub fn waiting_ask(
        &self,
        tray_decision: Option<Id>,
        tray_created_at: u64,
        tray_digest: [u8; 32],
    ) -> Option<Observation> {
        let waiting =
            self.outcome == Some(GateOutcome::Pending) && tray_decision == Some(self.receipt);
        waiting.then(|| observed(self.receipt, KIND_ASK_WAITING, tray_created_at, tray_digest))
    }
}

/// A tool call the boundary refused, from its lasting call receipt: only a call over the tool transport that ended
/// refused. The refusal's code stays in the cited receipt; the finding carries no text.
pub fn refused_tool_call(
    call: Id,
    at: u64,
    over_tool_transport: bool,
    refused: bool,
    digest: [u8; 32],
) -> Option<Observation> {
    (over_tool_transport && refused).then(|| observed(call, KIND_MCP_REJECTED, at, digest))
}

/// The facts of one stored search the rules read (the old `RetrievalRunRecord`, as values).
#[derive(Clone, Debug, PartialEq)]
pub struct SearchFacts {
    pub run: Id,
    pub record_version: u64,
    pub started_at: u64,
    pub total_in_scope: u64,
    pub claims_suppressed: u64,
    pub results: u64,
    /// A reason for an empty answer was recorded (and is not empty).
    pub empty_reason_given: bool,
    pub quality: Option<SearchQuality>,
    /// The engine recorded at least one degradation marker.
    pub degradation_marked: bool,
    /// The search served a conversation turn.
    pub conversation_turn: bool,
    /// The hash of the stored record's bytes.
    pub digest: [u8; 32],
}

fn observed(source: Id, kind: &str, at: u64, digest: [u8; 32]) -> Observation {
    Observation {
        source,
        kind: kind.into(),
        observed_at: at,
        payload_digest: digest,
    }
}

impl SearchFacts {
    fn reads(&self) -> bool {
        self.record_version == 0 && self.claims_suppressed <= self.total_in_scope
    }

    /// A miss: nothing returned though more was in scope than was suppressed, with a reason recorded.
    pub fn miss(&self) -> Option<Observation> {
        let miss = self.reads()
            && self.results == 0
            && self.total_in_scope > self.claims_suppressed
            && self.empty_reason_given;
        miss.then(|| observed(self.run, KIND_RETRIEVAL_MISS, self.started_at, self.digest))
    }

    /// A degraded search: a tier other than full, or any degradation marker. One alone is no finding; the window
    /// rule counts them.
    pub fn degraded(&self) -> Option<Observation> {
        let tier = matches!(
            self.quality,
            Some(SearchQuality::Degraded | SearchQuality::Passthrough)
        );
        (self.reads() && (tier || self.degradation_marked)).then(|| {
            observed(
                self.run,
                KIND_RETRIEVAL_DEGRADED,
                self.started_at,
                self.digest,
            )
        })
    }

    /// A served turn that returned nothing with no recorded reason and no degradation marker: the conversation went
    /// silent with nothing to explain it. An explained empty turn is a miss, never this.
    pub fn silent_turn(&self) -> Option<RunFacts> {
        let silent = self.record_version == 0
            && self.conversation_turn
            && self.results == 0
            && self.total_in_scope > self.claims_suppressed
            && !self.empty_reason_given
            && !self.degradation_marked;
        silent.then_some(RunFacts {
            run: self.run,
            completed_at: self.started_at,
            completed: true,
            output_expected: true,
            output_blank: true,
            error_count: 0,
            conversation: true,
            digest: self.digest,
        })
    }
}

/// An ended run's facts. No model's grade enters this shape (the old `DreamerRunFacts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunFacts {
    pub run: Id,
    pub completed_at: u64,
    pub completed: bool,
    pub output_expected: bool,
    /// The output was empty or only white space.
    pub output_blank: bool,
    pub error_count: u64,
    pub conversation: bool,
    pub digest: [u8; 32],
}

impl RunFacts {
    /// A completed run that owed output and gave none: a silent conversation when it was one and raised no error,
    /// else a degenerate run.
    pub fn observation(&self) -> Option<Observation> {
        if !self.completed || !self.output_expected || !self.output_blank {
            return None;
        }
        let kind = if self.conversation && self.error_count == 0 {
            KIND_CONVERSATION_SILENT
        } else {
            KIND_DREAMER_DEGENERATE
        };
        Some(observed(self.run, kind, self.completed_at, self.digest))
    }
}

/// The match of a candidate against the centroid of labelled examples (the old T2a): the cosine of the candidate
/// against the summed centroid of the labels sorted by id. Refused: no label, a threshold that is not finite or
/// outside -1 to 1, a candidate that is not among the run's results, a label twice, or past a ceiling. `None`:
/// vectors of unequal length or not finite, a zero vector, or a cosine below `min_similarity`.
pub fn centroid_match(
    candidate: Id,
    candidate_vector: &[f32],
    run_results: &[Id],
    labeled: &mut [(Id, Vec<f32>)],
    min_similarity: f32,
) -> Result<Option<f64>, Refused> {
    if labeled.is_empty() || !min_similarity.is_finite() || !(-1.0..=1.0).contains(&min_similarity)
    {
        return Err(Refused("invalid centroid detector"));
    }
    if labeled.len() > MAX_CENTROID_LABELS {
        return Err(Refused("centroid labels exceed the ceiling of 1,000,000"));
    }
    if candidate_vector.len() > MAX_VECTOR_LEN
        || labeled.iter().any(|(_, v)| v.len() > MAX_VECTOR_LEN)
    {
        return Err(Refused("a vector exceeds the ceiling of 65,536 values"));
    }
    if !run_results.contains(&candidate) {
        return Err(Refused("candidate is not in retrieval run"));
    }
    labeled.sort_by_key(|(id, _)| *id);
    if labeled.windows(2).any(|pair| pair[0].0 == pair[1].0) {
        return Err(Refused("duplicate centroid label"));
    }
    Ok(centroid_of(labeled)
        .and_then(|c| cosine(&c, candidate_vector))
        .filter(|s| *s >= f64::from(min_similarity)))
}

/// A corpus's revision: its threshold, then each label, by id, with its vector.
pub fn centroid_corpus_revision(labeled: &[(Id, Vec<f32>)], min_similarity: f32) -> Id {
    let mut hash = Fingerprinter::new(CENTROID_CORPUS_PURPOSE);
    hash.part(&min_similarity.to_bits().to_be_bytes())
        .u64(labeled.len() as u64);
    for (id, vector) in labeled {
        let bits: Vec<u8> = vector
            .iter()
            .flat_map(|v| v.to_bits().to_be_bytes())
            .collect();
        hash.part(&id.to_stored()).part(&bits);
    }
    hash.finish()
}

fn centroid_of(labeled: &[(Id, Vec<f32>)]) -> Option<Vec<f64>> {
    let mut centroid = vec![0_f64; labeled.first()?.1.len()];
    for (_, vector) in labeled {
        if vector.len() != centroid.len() || vector.iter().any(|x| !x.is_finite()) {
            return None;
        }
        centroid
            .iter_mut()
            .zip(vector)
            .for_each(|(sum, v)| *sum += f64::from(*v));
    }
    Some(centroid)
}

fn cosine(centroid: &[f64], candidate: &[f32]) -> Option<f64> {
    if candidate.is_empty()
        || candidate.len() != centroid.len()
        || candidate.iter().any(|x| !x.is_finite())
    {
        return None;
    }
    let dot: f64 = centroid
        .iter()
        .zip(candidate)
        .map(|(a, b)| a * f64::from(*b))
        .sum();
    let cn: f64 = centroid.iter().map(|x| x * x).sum();
    let vn: f64 = candidate
        .iter()
        .map(|x| f64::from(*x) * f64::from(*x))
        .sum();
    if cn <= 0.0 || vn <= 0.0 || !cn.is_finite() || !vn.is_finite() {
        return None;
    }
    let score = dot / (cn.sqrt() * vn.sqrt());
    score.is_finite().then_some(score)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostic::{pin_order, run_detectors};
    use proptest::prelude::*;

    const P: Purpose = Purpose::new("heal.test.rules");

    fn id(n: u64) -> Id {
        Id::of(P, &[&n.to_le_bytes()])
    }

    fn obs(kind: &str, at: u64, n: u64) -> Observation {
        observed(id(n), kind, at, [n as u8; 32])
    }

    fn search() -> SearchFacts {
        SearchFacts {
            run: id(1),
            record_version: 0,
            started_at: 5,
            total_in_scope: 3,
            claims_suppressed: 1,
            results: 0,
            empty_reason_given: true,
            quality: Some(SearchQuality::Full),
            degradation_marked: false,
            conversation_turn: false,
            digest: [1; 32],
        }
    }

    #[test]
    fn bounds_come_from_the_four_settings_and_none_may_be_zero_or_below() {
        assert_eq!(
            RuleBounds::from_settings(600, 1000, 100, 32),
            Some(RuleBounds::DEFAULTS)
        );
        assert_eq!(RuleBounds::from_settings(0, 1000, 100, 32), None);
        assert_eq!(RuleBounds::from_settings(600, -1, 100, 32), None);
        let zero = RuleBounds {
            poor_searches: 0,
            ..RuleBounds::DEFAULTS
        };
        assert!(
            window_finding(
                RETRIEVAL_REGRESSION,
                &[obs(KIND_RETRIEVAL_DEGRADED, 1, 1)],
                zero,
                10,
                1,
                None
            )
            .is_none()
        );
    }

    #[test]
    fn a_window_counts_only_its_kind_inside_end_minus_window_exclusive_to_end_inclusive() {
        let bounds = RuleBounds {
            window_secs: 10,
            arrivals: 2,
            ..RuleBounds::DEFAULTS
        };
        let set = pin_order(vec![
            obs(KIND_ASK_WAITING, 90, 1), // at end - window: outside
            obs(KIND_ASK_WAITING, 91, 2),
            obs(KIND_PREDICATE_DRIFT, 95, 3), // another kind
            obs(KIND_ASK_WAITING, 100, 4),    // at end: inside
            obs(KIND_ASK_WAITING, 101, 5),    // after end: outside
        ]);
        let storm = WindowDetector {
            rule: ASK_STORM,
            threshold: Threshold::Arrivals,
            bounds,
            end: 100,
            actor: None,
        };
        let found = storm.detect(&set);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].actual, Invariant::Count(2));
        assert_eq!(found[0].delta, Invariant::Count(0));
        assert_eq!(found[0].evidence, vec![id(4)]);
        let three = RuleBounds {
            arrivals: 3,
            ..bounds
        };
        assert!(
            WindowDetector {
                bounds: three,
                ..storm
            }
            .detect(&set)
            .is_empty()
        );
    }

    #[test]
    fn the_drift_finding_names_its_actor_and_the_same_window_gives_the_same_id() {
        let bounds = RuleBounds {
            drift: 1,
            ..RuleBounds::DEFAULTS
        };
        let set = vec![obs(KIND_PREDICATE_DRIFT, 50, 1)];
        let drift = WindowDetector {
            rule: PREDICATE_DRIFT,
            threshold: Threshold::Drift,
            bounds,
            end: 60,
            actor: Some(id(9)),
        };
        let first = run_detectors(&set, &[&drift]).unwrap();
        assert_eq!(first[0].1.actor, Some(id(9)));
        assert_eq!(first, run_detectors(&set, &[&drift]).unwrap());
        let later = WindowDetector { end: 61, ..drift };
        assert_ne!(first[0].0, run_detectors(&set, &[&later]).unwrap()[0].0);
    }

    #[test]
    fn the_tray_counts_every_queued_ask_whenever_it_came() {
        let bounds = RuleBounds {
            arrivals: 2,
            window_secs: 1,
            ..RuleBounds::DEFAULTS
        };
        let set = vec![obs(KIND_ASK_QUEUED, 1, 1), obs(KIND_ASK_QUEUED, 2, 2)];
        let found = queue_depth_finding(&set, bounds, 1_000).unwrap();
        assert_eq!(
            (
                found.valid_from,
                found.actual.clone(),
                found.evidence.clone()
            ),
            (1_000, Invariant::Count(2), vec![id(2)])
        );
        assert!(queue_depth_finding(&set[..1], bounds, 1_000).is_none());
    }

    #[test]
    fn a_point_rule_files_one_finding_per_observation_of_its_kind() {
        let set = vec![obs(KIND_ASK_REFUSED, 1, 1), obs(KIND_MCP_REJECTED, 2, 2)];
        let refused = POINT_RULES[5];
        let found = refused.detect(&set);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].replay.run_ref, Some(id(1).to_hex()));
        assert_eq!(found[0].delta, Invariant::Negative(-1));
    }

    #[test]
    fn receipt_facts_read_as_the_old_receipt_filters_did() {
        let trace = vec!["gate.deny.dreamer_precommit.contradiction".to_string()];
        let base = ReceiptFacts {
            receipt: id(1),
            at: 9,
            from_gate: true,
            outcome: Some(GateOutcome::Deny),
            content_kind: Some("claim"),
            trace: &trace,
            recorded_criticality: Some("normal"),
            digest: [1; 32],
        };
        assert_eq!(
            base.consolidation_refusal().unwrap().kind,
            KIND_CONSOLIDATION_ERROR
        );
        assert!(
            ReceiptFacts {
                outcome: Some(GateOutcome::Rejected),
                ..base
            }
            .consolidation_refusal()
            .is_none()
        );
        assert!(
            ReceiptFacts {
                content_kind: Some("edge"),
                ..base
            }
            .consolidation_refusal()
            .is_none()
        );
        assert!(
            ReceiptFacts { trace: &[], ..base }
                .consolidation_refusal()
                .is_none()
        );
        assert!(
            ReceiptFacts {
                from_gate: false,
                ..base
            }
            .consolidation_refusal()
            .is_none()
        );
        let allowed = ReceiptFacts {
            outcome: Some(GateOutcome::Allow),
            ..base
        };
        assert_eq!(
            allowed.drift_write(true).unwrap().kind,
            KIND_PREDICATE_DRIFT
        );
        assert!(allowed.drift_write(false).is_none());
        assert!(
            ReceiptFacts {
                recorded_criticality: Some("critical"),
                ..allowed
            }
            .drift_write(true)
            .is_none()
        );
        assert!(
            base.drift_write(true).is_none(),
            "a denied write is no drift"
        );
        let pending = ReceiptFacts {
            outcome: Some(GateOutcome::Pending),
            ..base
        };
        assert_eq!(
            pending
                .waiting_ask(Some(id(1)), 4, [2; 32])
                .unwrap()
                .observed_at,
            4
        );
        assert!(pending.waiting_ask(Some(id(2)), 4, [2; 32]).is_none());
        assert!(pending.waiting_ask(None, 4, [2; 32]).is_none());
        assert!(refused_tool_call(id(3), 1, true, true, [3; 32]).is_some());
        assert!(refused_tool_call(id(3), 1, false, true, [3; 32]).is_none());
        assert!(refused_tool_call(id(3), 1, true, false, [3; 32]).is_none());
    }

    #[test]
    fn search_facts_read_as_the_old_filters_did() {
        assert!(search().miss().is_some());
        assert!(
            SearchFacts {
                empty_reason_given: false,
                ..search()
            }
            .miss()
            .is_none()
        );
        assert!(
            SearchFacts {
                results: 1,
                ..search()
            }
            .miss()
            .is_none()
        );
        assert!(
            SearchFacts {
                record_version: 1,
                ..search()
            }
            .miss()
            .is_none()
        );
        assert!(
            SearchFacts {
                claims_suppressed: 4,
                ..search()
            }
            .miss()
            .is_none()
        );
        assert!(search().degraded().is_none());
        assert!(
            SearchFacts {
                quality: Some(SearchQuality::Passthrough),
                ..search()
            }
            .degraded()
            .is_some()
        );
        assert!(
            SearchFacts {
                quality: None,
                degradation_marked: true,
                ..search()
            }
            .degraded()
            .is_some()
        );
        // An explained empty turn is a miss, never a silent conversation.
        assert!(
            SearchFacts {
                conversation_turn: true,
                ..search()
            }
            .silent_turn()
            .is_none()
        );
        let silent = SearchFacts {
            conversation_turn: true,
            empty_reason_given: false,
            ..search()
        }
        .silent_turn()
        .unwrap();
        assert_eq!(silent.observation().unwrap().kind, KIND_CONVERSATION_SILENT);
        let erred = RunFacts {
            error_count: 1,
            ..silent.clone()
        };
        assert_eq!(erred.observation().unwrap().kind, KIND_DREAMER_DEGENERATE);
        assert!(
            RunFacts {
                output_blank: false,
                ..silent
            }
            .observation()
            .is_none()
        );
    }

    #[test]
    fn the_centroid_keeps_its_refusals_and_its_threshold() {
        let mut labels = vec![(id(2), vec![1.0, 0.0]), (id(1), vec![1.0, 0.1])];
        let results = [id(7)];
        assert_eq!(
            centroid_match(id(7), &[1.0, 0.0], &results, &mut [], 0.8),
            Err(Refused("invalid centroid detector"))
        );
        assert_eq!(
            centroid_match(id(7), &[1.0, 0.0], &results, &mut labels, 1.5),
            Err(Refused("invalid centroid detector"))
        );
        assert_eq!(
            centroid_match(id(8), &[1.0, 0.0], &results, &mut labels, 0.8),
            Err(Refused("candidate is not in retrieval run"))
        );
        let score = centroid_match(id(7), &[1.0, 0.0], &results, &mut labels, 0.8)
            .unwrap()
            .unwrap();
        assert!(score > 0.99);
        assert_eq!(
            labels[0].0.min(labels[1].0),
            labels[0].0,
            "labels are sorted by id"
        );
        assert_eq!(
            centroid_match(id(7), &[0.0, 1.0], &results, &mut labels, 0.8),
            Ok(None)
        );
        assert_eq!(
            centroid_match(id(7), &[1.0], &results, &mut labels, 0.8),
            Ok(None)
        );
        let mut twice = vec![(id(1), vec![1.0]), (id(1), vec![1.0])];
        assert_eq!(
            centroid_match(id(7), &[1.0], &results, &mut twice, 0.8),
            Err(Refused("duplicate centroid label"))
        );
    }

    proptest! {
        #[test]
        fn a_window_finding_fires_exactly_when_the_count_reaches_the_threshold(
            times in proptest::collection::vec(0u64..200, 0..40), threshold in 1u64..20, end in 50u64..200
        ) {
            let bounds = RuleBounds { window_secs: 50, ..RuleBounds::DEFAULTS };
            let set = pin_order(times.iter().enumerate().map(|(n, t)| obs(KIND_RETRIEVAL_DEGRADED, *t, n as u64)).collect());
            let inside = set.iter().filter(|o| o.observed_at > end - 50 && o.observed_at <= end).count() as u64;
            let found = window_finding(RETRIEVAL_REGRESSION, &set, bounds, end, threshold, None);
            prop_assert_eq!(found.is_some(), inside >= threshold);
        }
    }
}
