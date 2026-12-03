//! The sources the fixed rules read, as facts (the Gate's receipts, the search records, the record of a run) and
//! the pure centroid match. PORTED, NOT CALLED: the facts come from the core's read of receipts and of a run's
//! record, which a pack cannot make yet (G15); `heal.detect` calls none of this until then (PORTED.md).
// PORTED FROM crates/oneiron/src/self_heal/tripwires.rs, served_signals.rs and centroid_evidence.rs @ fc850abbb26

use super::*;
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

pub(super) fn observed(source: Id, kind: &str, at: u64, digest: [u8; 32]) -> Observation {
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

pub(super) fn centroid_of(labeled: &[(Id, Vec<f32>)]) -> Option<Vec<f64>> {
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

pub(super) fn cosine(centroid: &[f64], candidate: &[f32]) -> Option<f64> {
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
