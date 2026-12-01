// PORTED FROM crates/oneiron/src/self_heal/tiered.rs @ fc850abbb26
//! The typed question (tier 2): one typed question for each class where `heal.question.on` is on; an answer inside
//! the unsure band passes the finding up; a positive finding files an issue. The question itself is asked through
//! `checkin.decide`; what is here shapes it and reads its answers. The old text room (16,384 and 256 bytes) is the
//! typed path's own bound and is not carried.

use crate::diagnostic::{
    ActorClass, Criticality, DiagnosticClass, DiagnosticDraft, Invariant, Refused,
    ReplayCoordinate, SourceKind, check_token,
};
use core_pack_api::base::fingerprint::{Fingerprinter, Id, Purpose};

/// The purpose of a recipe's revision.
pub const RECIPE_PURPOSE: Purpose = Purpose::new("heal.question.recipe");
/// The purpose of a window's replay hash.
pub const WINDOW_EVIDENCE_PURPOSE: Purpose = Purpose::new("heal.question.window");

/// The tier of a finding no fixed rule made: proposed, never signed as tier 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProposedTier {
    Centroid,
    PromptClassifier,
    Judge,
    SessionJudge,
}

impl ProposedTier {
    pub const fn token(self) -> &'static str {
        match self {
            Self::Centroid => "t2a",
            Self::PromptClassifier => "t2b",
            Self::Judge => "t3",
            Self::SessionJudge => "session_judge",
        }
    }
}

/// What a detector asks: its family, the class it files, its prompt and rubric (whole, at any length), and how many
/// raised runs in a row a classifier needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetectorPolicy {
    pub family: String,
    pub class: DiagnosticClass,
    pub prompt: String,
    pub rubric: String,
    pub consecutive: u64,
}

impl DetectorPolicy {
    /// The family is a token short enough that `session_judge.<family>` is one; prompt and rubric are not empty;
    /// `consecutive` is positive.
    pub fn check(&self) -> Result<(), Refused> {
        check_token(&self.family, "detector family is not a token")?;
        check_token(
            &format!("session_judge.{}", self.family),
            "detector id is too long",
        )?;
        if self.prompt.is_empty() || self.rubric.is_empty() || self.consecutive == 0 {
            return Err(Refused("invalid detector policy"));
        }
        Ok(())
    }

    /// The question's text: the prompt, the rubric, and when reviewed examples follow the runs, a line that counts
    /// them (positive, negative).
    pub fn question_text(&self, examples: (u64, u64)) -> String {
        let evidence = if examples == (0, 0) {
            String::new()
        } else {
            format!(
                "\n\nEvidence: the runs, then {} positive and {} negative reviewed findings.",
                examples.0, examples.1
            )
        };
        format!("{}\n\nRubric:\n{}{evidence}", self.prompt, self.rubric)
    }

    /// The revision of the recipe a finding runs under: tier, family, class, whole prompt and rubric, the count in a
    /// row, the reviewed positive and negative examples, and a centroid corpus's revision. A changed recipe is a new
    /// revision, never an equivalent.
    pub fn recipe_revision(
        &self,
        tier: ProposedTier,
        examples: (&[Id], &[Id]),
        corpus: Option<&Id>,
    ) -> Id {
        let mut hash = Fingerprinter::new(RECIPE_PURPOSE);
        for part in [
            tier.token(),
            &self.family,
            self.class.word(),
            &self.prompt,
            &self.rubric,
        ] {
            hash.part(part.as_bytes());
        }
        hash.u64(self.consecutive);
        for ids in [examples.0, examples.1] {
            hash.u64(ids.len() as u64);
            ids.iter().for_each(|id| {
                hash.part(&id.to_stored());
            });
        }
        match corpus {
            Some(revision) => hash.flag(true).part(&revision.to_stored()),
            None => hash.flag(false),
        };
        hash.finish()
    }
}

/// A window is graded whole: at least `consecutive` runs, strictly ascending by (start, run id).
pub fn check_window_order(runs: &[(u64, Id)], consecutive: u64) -> Result<(), Refused> {
    let too_short = (runs.len() as u64) < consecutive;
    if too_short || runs.windows(2).any(|w| w[0] >= w[1]) {
        return Err(Refused("invalid ordered telemetry window"));
    }
    Ok(())
}

/// A model finding's replay hash over each run's stored bytes, in window order, and its evidence: the runs' ids,
/// sorted, without repeats.
pub fn window_evidence(runs: &[(Id, &[u8])]) -> (Id, Vec<Id>) {
    let mut hash = Fingerprinter::new(WINDOW_EVIDENCE_PURPOSE);
    runs.iter().for_each(|(_, bytes)| {
        hash.part(bytes);
    });
    let mut evidence: Vec<Id> = runs.iter().map(|(id, _)| *id).collect();
    evidence.sort_unstable();
    evidence.dedup();
    (hash.finish(), evidence)
}

/// The finding a positive answer files: detector `<tier>.<family>`, the policy's class, reported by the system from
/// search telemetry, expected false, actual true, delta 1, valid from the window's first start, its last run the
/// coordinate. A centroid finding hands its snapshot's hash and evidence in place of the window's.
pub fn model_finding(
    tier: ProposedTier,
    policy: &DetectorPolicy,
    window_start: u64,
    last_run: Id,
    replay_hash: [u8; 32],
    evidence: Vec<Id>,
) -> DiagnosticDraft {
    DiagnosticDraft {
        detector: format!("{}.{}", tier.token(), policy.family),
        class: policy.class,
        signal: None,
        actor_class: ActorClass::System,
        actor: None,
        source: SourceKind::RetrievalTelemetry,
        criticality: Criticality::Normal,
        expected: Invariant::Bool(false),
        actual: Invariant::Bool(true),
        delta: Invariant::Count(1),
        replay: ReplayCoordinate {
            content_hash: replay_hash,
            run_ref: Some(last_run.to_hex()),
            checkpoint_ref: None,
        },
        evidence,
        valid_from: window_start,
        valid_to: None,
    }
}

/// How a typed answer reads against the unsure band.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BandVerdict {
    Yes,
    No,
    /// Inside the band: the finding passes up to a reader of traces.
    Unsure,
}

/// The answer's probability in per mille against `heal.question.unsure_low` and `heal.question.unsure_high`
/// (defaults 350 and 650): above the high end yes, below the low end no, else unsure. Refused when the band is not
/// `0 <= low <= high <= 1000` or the answer is outside 0 to 1000.
pub fn band_verdict(per_mille: i64, low: i64, high: i64) -> Result<BandVerdict, Refused> {
    if !(0..=1000).contains(&low) || !(low..=1000).contains(&high) {
        return Err(Refused("invalid unsure band"));
    }
    if !(0..=1000).contains(&per_mille) {
        return Err(Refused("answer probability outside 0 to 1000 per mille"));
    }
    Ok(if per_mille > high {
        BandVerdict::Yes
    } else if per_mille < low {
        BandVerdict::No
    } else {
        BandVerdict::Unsure
    })
}

/// A classifier's verdict over a window's answers in order (one per run): it raises when the raised answers that end
/// the window, in a row and across any part boundary, number at least `consecutive`; the finding names exactly those
/// runs, from the returned index to the end. `None` is a clean window.
pub fn classifier_streak(raised: &[bool], consecutive: u64) -> Option<usize> {
    let streak = raised.iter().rev().take_while(|r| **r).count();
    (consecutive > 0 && streak as u64 >= consecutive).then(|| raised.len() - streak)
}

/// A judge's verdict over a window asked in parts: it raises when any part raised, and names the whole window.
pub fn judge_raised(parts_raised: &[bool]) -> bool {
    parts_raised.iter().any(|r| *r)
}

/// How a detector groups runs into windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowCut {
    /// Fixed spans of time: a run belongs to the span its start falls in.
    Time,
    /// One conversation: runs that served no turn belong to no window.
    Session,
}

/// One run as the cut reads it: its start and, for a turn of a conversation, the conversation's id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunAt {
    pub started_at: u64,
    pub conversation: Option<u128>,
}

/// Cuts runs (in their stored order) into the windows ready to grade at `now`, as lists of indices into `runs`, by
/// window. A span of time is ready once it has ended (`(n + 1) * span <= now`); a conversation once `span` seconds
/// passed since its last run. A window with fewer than `consecutive` runs is not graded. Refused when `span` is 0.
pub fn cut_windows(
    runs: &[RunAt],
    cut: WindowCut,
    span: u64,
    now: u64,
    consecutive: u64,
) -> Result<Vec<Vec<usize>>, Refused> {
    if span == 0 {
        return Err(Refused("a detector window must span at least one second"));
    }
    let mut groups: std::collections::BTreeMap<u128, Vec<usize>> =
        std::collections::BTreeMap::new();
    for (i, run) in runs.iter().enumerate() {
        let group = match cut {
            WindowCut::Session => match run.conversation {
                Some(conversation) => conversation,
                None => continue,
            },
            WindowCut::Time => u128::from(run.started_at / span),
        };
        groups.entry(group).or_default().push(i);
    }
    let ready = |group: u128, window: &[usize]| match cut {
        WindowCut::Session => window
            .last()
            .is_some_and(|last| runs[*last].started_at.saturating_add(span) <= now),
        WindowCut::Time => (group as u64).saturating_add(1).saturating_mul(span) <= now,
    };
    Ok(groups
        .into_iter()
        .filter(|(group, window)| ready(*group, window) && window.len() as u64 >= consecutive)
        .map(|(_, window)| window)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostic::{canonical_draft, diagnostic_id};
    use proptest::prelude::*;

    const P: Purpose = Purpose::new("heal.test.question");

    fn id(n: u64) -> Id {
        Id::of(P, &[&n.to_le_bytes()])
    }

    fn policy() -> DetectorPolicy {
        DetectorPolicy {
            family: "empty_answers".into(),
            class: DiagnosticClass::RetrievalMiss,
            prompt: "Did the search miss?".into(),
            rubric: "Yes when a known row was not returned.".into(),
            consecutive: 2,
        }
    }

    #[test]
    fn a_policy_keeps_the_old_checks() {
        assert!(policy().check().is_ok());
        let long = DetectorPolicy {
            family: "f".repeat(51),
            ..policy()
        };
        assert_eq!(long.check(), Err(Refused("detector id is too long")));
        let upper = DetectorPolicy {
            family: "Empty".into(),
            ..policy()
        };
        assert_eq!(
            upper.check(),
            Err(Refused("detector family is not a token"))
        );
        for broken in [
            DetectorPolicy {
                prompt: String::new(),
                ..policy()
            },
            DetectorPolicy {
                rubric: String::new(),
                ..policy()
            },
            DetectorPolicy {
                consecutive: 0,
                ..policy()
            },
        ] {
            assert_eq!(broken.check(), Err(Refused("invalid detector policy")));
        }
    }

    #[test]
    fn the_question_counts_its_examples_only_when_there_are_some() {
        assert_eq!(
            policy().question_text((0, 0)),
            "Did the search miss?\n\nRubric:\nYes when a known row was not returned."
        );
        assert!(
            policy()
                .question_text((2, 1))
                .ends_with("then 2 positive and 1 negative reviewed findings.")
        );
    }

    #[test]
    fn a_changed_recipe_is_a_new_revision() {
        let base = policy().recipe_revision(ProposedTier::PromptClassifier, (&[id(1)], &[]), None);
        assert_eq!(
            base,
            policy().recipe_revision(ProposedTier::PromptClassifier, (&[id(1)], &[]), None)
        );
        assert_ne!(
            base,
            policy().recipe_revision(ProposedTier::Judge, (&[id(1)], &[]), None)
        );
        assert_ne!(
            base,
            policy().recipe_revision(ProposedTier::PromptClassifier, (&[], &[id(1)]), None)
        );
        assert_ne!(
            base,
            policy().recipe_revision(
                ProposedTier::PromptClassifier,
                (&[id(1)], &[]),
                Some(&id(9))
            )
        );
        let reworded = DetectorPolicy {
            rubric: "Yes when anything was missed.".into(),
            ..policy()
        };
        assert_ne!(
            base,
            reworded.recipe_revision(ProposedTier::PromptClassifier, (&[id(1)], &[]), None)
        );
    }

    #[test]
    fn a_window_out_of_order_or_too_short_is_refused() {
        assert!(check_window_order(&[(1, id(1)), (2, id(1))], 2).is_ok());
        assert_eq!(
            check_window_order(&[(1, id(1))], 2),
            Err(Refused("invalid ordered telemetry window"))
        );
        assert_eq!(
            check_window_order(&[(2, id(1)), (1, id(2))], 1),
            Err(Refused("invalid ordered telemetry window"))
        );
        assert_eq!(
            check_window_order(&[(1, id(1)), (1, id(1))], 1),
            Err(Refused("invalid ordered telemetry window"))
        );
    }

    #[test]
    fn a_positive_answer_files_a_valid_finding_over_its_window() {
        let (hash, evidence) = window_evidence(&[
            (id(2), b"run two"),
            (id(1), b"run one"),
            (id(2), b"run two"),
        ]);
        assert_eq!(evidence.len(), 2);
        let finding = model_finding(
            ProposedTier::PromptClassifier,
            &policy(),
            5,
            id(2),
            *hash.as_bytes(),
            evidence,
        );
        let canonical = canonical_draft(finding).unwrap();
        assert_eq!(canonical.detector, "t2b.empty_answers");
        assert!(diagnostic_id(&canonical).is_ok());
    }

    #[test]
    fn the_band_passes_up_what_lies_inside_it() {
        assert_eq!(band_verdict(651, 350, 650), Ok(BandVerdict::Yes));
        assert_eq!(band_verdict(650, 350, 650), Ok(BandVerdict::Unsure));
        assert_eq!(band_verdict(350, 350, 650), Ok(BandVerdict::Unsure));
        assert_eq!(band_verdict(349, 350, 650), Ok(BandVerdict::No));
        assert_eq!(
            band_verdict(500, 700, 600),
            Err(Refused("invalid unsure band"))
        );
        assert_eq!(
            band_verdict(1001, 350, 650),
            Err(Refused("answer probability outside 0 to 1000 per mille"))
        );
    }

    #[test]
    fn only_ended_windows_with_enough_runs_are_cut() {
        let at = |t: u64, c: Option<u128>| RunAt {
            started_at: t,
            conversation: c,
        };
        let runs = [
            at(5, Some(1)),
            at(12, None),
            at(15, Some(1)),
            at(25, Some(2)),
            at(31, Some(2)),
        ];
        assert_eq!(
            cut_windows(&runs, WindowCut::Time, 10, 30, 1).unwrap(),
            vec![vec![0], vec![1, 2], vec![3]]
        );
        assert_eq!(
            cut_windows(&runs, WindowCut::Time, 10, 30, 2).unwrap(),
            vec![vec![1, 2]]
        );
        assert_eq!(
            cut_windows(&runs, WindowCut::Session, 10, 25, 1).unwrap(),
            vec![vec![0, 2]]
        );
        assert_eq!(
            cut_windows(&runs, WindowCut::Session, 10, 41, 2).unwrap(),
            vec![vec![0, 2], vec![3, 4]]
        );
        assert_eq!(
            cut_windows(&runs, WindowCut::Time, 0, 30, 1),
            Err(Refused("a detector window must span at least one second"))
        );
    }

    #[test]
    fn a_judge_raises_on_any_part() {
        assert!(judge_raised(&[false, true, false]));
        assert!(!judge_raised(&[false, false]));
    }

    proptest! {
        #[test]
        fn the_classifier_names_exactly_the_raised_runs_that_end_the_window(
            raised in proptest::collection::vec(any::<bool>(), 0..30), consecutive in 1u64..6
        ) {
            let trailing = raised.iter().rev().take_while(|r| **r).count();
            match classifier_streak(&raised, consecutive) {
                Some(start) => {
                    prop_assert!(trailing as u64 >= consecutive);
                    prop_assert!(raised[start..].iter().all(|r| *r));
                    prop_assert!(start == 0 || !raised[start - 1]);
                }
                None => prop_assert!((trailing as u64) < consecutive),
            }
        }
    }
}
