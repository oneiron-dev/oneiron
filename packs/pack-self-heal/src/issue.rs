// PORTED FROM crates/oneiron/src/self_heal/issue_work.rs @ fc850abbb26
// Also: crates/oneiron/src/self_heal/blocked_reports.rs, crates/oneiron/src/code_run/blocked.rs,
// crates/oneiron/src/feedback/report.rs and report/store.rs (their pure rules).
//! Issues and the blocked report. A report is a row of the vault whether or not anything is sent; a later finding
//! of the same fault is a new issue linked to the old one by its recurrence key; filing an issue fails no task; a
//! blocked report names the try and what blocks it, and its detail is the issue's document, never the diagnostic's.

use crate::diagnostic::{
    ActorClass, Criticality, DiagnosticClass, DiagnosticDraft, Invariant, Refused,
    ReplayCoordinate, SourceKind,
};
use core_pack_api::base::fingerprint::{Fingerprinter, Id, Purpose};
use serde::{Deserialize, Serialize};

/// The purpose of a report's issue id (actor, subject, category).
pub const REPORT_ISSUE_PURPOSE: Purpose = Purpose::new("heal.issue.report");
/// The purpose of a model finding's issue id (diagnostic, recipe).
pub const FINDING_ISSUE_PURPOSE: Purpose = Purpose::new("heal.issue.finding");
/// The purpose of a recurrence key.
pub const RECURRENCE_PURPOSE: Purpose = Purpose::new("heal.issue.recurrence");
/// Longest reference in a report (the old `FEEDBACK_REF_MAX_BYTES`).
pub const MAX_REPORT_REF_BYTES: usize = 256;
/// Ceiling in code on the evidence references of one report. The old code measured the count and never refused
/// it (FIX 8746); this ceiling only keeps the process alive and is set far above any real report.
pub const MAX_REPORT_REFS: usize = 1_000_000;

/// What blocks an agent (the old `BlockedCategory`), and the design's `other` for a filed issue.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueCategory {
    Tool,
    Permission,
    Context,
    Environment,
    /// New in the design (the brief's section 2); the old blocked report had four.
    Other,
}

impl IssueCategory {
    pub const ALL: [IssueCategory; 5] = [
        Self::Tool,
        Self::Permission,
        Self::Context,
        Self::Environment,
        Self::Other,
    ];

    pub const fn word(self) -> &'static str {
        match self {
            Self::Tool => "tool",
            Self::Permission => "permission",
            Self::Context => "context",
            Self::Environment => "environment",
            Self::Other => "other",
        }
    }

    pub fn from_word(word: &str) -> Option<IssueCategory> {
        Self::ALL.into_iter().find(|c| c.word() == word)
    }
}

/// A reference in a report: 1 to 256 bytes with no white space and no control character.
pub fn check_report_ref(reference: &str) -> Result<(), Refused> {
    let bad = reference.is_empty()
        || reference.len() > MAX_REPORT_REF_BYTES
        || reference
            .chars()
            .any(|c| c.is_whitespace() || c.is_control());
    if bad {
        Err(Refused("invalid report reference"))
    } else {
        Ok(())
    }
}

/// A text the reporter wrote: of any length (measured, never refused), not blank, no control character but a
/// newline (the old `checked_note`).
pub fn check_report_text(text: &str) -> Result<(), Refused> {
    if text.trim().is_empty() {
        return Err(Refused("invalid report text"));
    }
    if text.chars().any(|c| c.is_control() && c != '\n') {
        return Err(Refused(
            "report text must not contain control characters other than newline",
        ));
    }
    Ok(())
}

/// A proposed fix: a problem and a fix, each a report text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedFix {
    pub problem: String,
    pub fix: String,
}

/// Checks a report in the old order: the subject, every evidence reference (all kept, in order), each text, and a
/// proposal report carries its problem and fix while a problem report carries none.
pub fn check_report(
    subject: &str,
    evidence: &[String],
    texts: &[&str],
    is_proposal: bool,
    proposal: Option<&ProposedFix>,
) -> Result<(), Refused> {
    check_report_ref(subject)?;
    if evidence.len() > MAX_REPORT_REFS {
        return Err(Refused("report references exceed the ceiling of 1,000,000"));
    }
    evidence.iter().try_for_each(|r| check_report_ref(r))?;
    texts.iter().try_for_each(|t| check_report_text(t))?;
    if is_proposal != proposal.is_some() {
        return Err(Refused("a proposal report must carry its problem and fix"));
    }
    if let Some(fix) = proposal {
        check_report_text(&fix.problem)
            .and_then(|()| check_report_text(&fix.fix))
            .map_err(|_| Refused("invalid report proposal"))?;
    }
    Ok(())
}

/// A report's issue: only the actor, the subject and the category make its identity, so the same report again is
/// the same issue.
pub fn report_issue_id(actor: Id, subject: &str, category: IssueCategory) -> Id {
    Id::of(
        REPORT_ISSUE_PURPOSE,
        &[
            &actor.to_stored(),
            subject.as_bytes(),
            category.word().as_bytes(),
        ],
    )
}

/// A model finding's issue: one per exact finding and recipe, so a replay of the same finding under the same recipe
/// coalesces and distinct windows or findings never fold into a count.
pub fn finding_issue_id(diagnostic: Id, recipe: &[u8; 32]) -> Id {
    Id::of(FINDING_ISSUE_PURPOSE, &[&diagnostic.to_stored(), recipe])
}

/// The key two issues recur under: the family, the recipe and the proved producer's identity (whatever its
/// revision), or the finding's exact source coordinate when no producer is proved: two causes are never guessed to
/// be one.
pub fn recurrence_key(
    family: &str,
    recipe: &[u8; 32],
    producer: Option<&[u8]>,
    coordinate: &ReplayCoordinate,
) -> Id {
    let mut key = Fingerprinter::new(RECURRENCE_PURPOSE);
    key.part(family.as_bytes()).part(recipe);
    match producer {
        Some(identity) => key.part(b"producer").part(identity),
        None => key
            .part(b"source")
            .part(&coordinate.content_hash)
            .part(coordinate.run_ref.as_deref().unwrap_or_default().as_bytes()),
    };
    key.finish()
}

/// The finding a blocked report files: the agent reports itself, of class `agent_blocked`, from its own report;
/// expected false, actual true, delta 1; the replay hash is the report's content hash (handed in), the run is its
/// coordinate, the report's receipt its one evidence id. No word of the detail enters it.
pub fn blocked_finding(
    category: IssueCategory,
    reporter: Id,
    run: Option<Id>,
    receipt: Id,
    reported_at: u64,
    content_hash: [u8; 32],
) -> DiagnosticDraft {
    DiagnosticDraft {
        detector: format!("self_report.blocked.{}", category.word()),
        class: DiagnosticClass::AgentBlocked,
        signal: None,
        actor_class: ActorClass::Agent,
        actor: Some(reporter),
        source: SourceKind::SelfReport,
        criticality: Criticality::Normal,
        expected: Invariant::Bool(false),
        actual: Invariant::Bool(true),
        delta: Invariant::Count(1),
        replay: ReplayCoordinate {
            content_hash,
            run_ref: run.map(|r| r.to_hex()),
            checkpoint_ref: None,
        },
        evidence: vec![receipt],
        valid_from: reported_at,
        valid_to: None,
    }
}

/// Whether a blocked report speaks for `attempt`: a report bound to an attempt for its own attempt only, an unbound
/// one for any.
pub fn speaks_for(bound: Option<Id>, attempt: Option<Id>) -> bool {
    match (bound, attempt) {
        (Some(bound), Some(attempt)) => bound == attempt,
        _ => true,
    }
}

/// A review that marks an issue a duplicate names another issue, never itself, and only a duplicate names one (the
/// old report review's rule).
pub fn check_duplicate_of(
    issue: Id,
    is_duplicate: bool,
    duplicate_of: Option<Id>,
) -> Result<(), Refused> {
    if is_duplicate != duplicate_of.is_some() || duplicate_of == Some(issue) {
        return Err(Refused("duplicate review must name another issue"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostic::{canonical_draft, diagnostic_id};

    const P: Purpose = Purpose::new("heal.test.issue");

    fn id(n: u64) -> Id {
        Id::of(P, &[&n.to_le_bytes()])
    }

    #[test]
    fn a_report_reference_is_one_word_of_at_most_256_bytes() {
        assert!(check_report_ref("skill:diagnose-case").is_ok());
        assert_eq!(
            check_report_ref(""),
            Err(Refused("invalid report reference"))
        );
        assert_eq!(
            check_report_ref("two words"),
            Err(Refused("invalid report reference"))
        );
        assert_eq!(
            check_report_ref(&"r".repeat(257)),
            Err(Refused("invalid report reference"))
        );
    }

    #[test]
    fn a_report_text_of_any_length_is_kept_but_blank_or_controls_are_refused_fix_8746() {
        assert!(check_report_text(&"long ".repeat(100_000)).is_ok());
        assert!(check_report_text("line one\nline two").is_ok());
        assert_eq!(
            check_report_text(" \n "),
            Err(Refused("invalid report text"))
        );
        assert!(check_report_text("bell\u{7}").is_err());
    }

    #[test]
    fn every_evidence_reference_is_kept_and_a_proposal_carries_its_fix_fix_8746() {
        let many: Vec<String> = (0..5_000).map(|n| format!("receipt:{n}")).collect();
        assert!(check_report("pack:mail", &many, &["it failed"], false, None).is_ok());
        let fix = ProposedFix {
            problem: "the tool times out".into(),
            fix: "raise its wait".into(),
        };
        assert_eq!(
            check_report("pack:mail", &[], &[], true, None),
            Err(Refused("a proposal report must carry its problem and fix"))
        );
        assert_eq!(
            check_report("pack:mail", &[], &[], false, Some(&fix)),
            Err(Refused("a proposal report must carry its problem and fix"))
        );
        assert!(check_report("pack:mail", &[], &[], true, Some(&fix)).is_ok());
        let blank = ProposedFix {
            fix: " ".into(),
            ..fix
        };
        assert_eq!(
            check_report("pack:mail", &[], &[], true, Some(&blank)),
            Err(Refused("invalid report proposal"))
        );
    }

    #[test]
    fn the_same_report_is_the_same_issue_and_another_subject_or_actor_is_not() {
        let a = report_issue_id(id(1), "pack:mail", IssueCategory::Tool);
        assert_eq!(a, report_issue_id(id(1), "pack:mail", IssueCategory::Tool));
        assert_ne!(a, report_issue_id(id(2), "pack:mail", IssueCategory::Tool));
        assert_ne!(
            a,
            report_issue_id(id(1), "pack:mail", IssueCategory::Context)
        );
        assert_ne!(a, report_issue_id(id(1), "pack:notes", IssueCategory::Tool));
        assert_ne!(
            finding_issue_id(id(1), &[0; 32]),
            finding_issue_id(id(1), &[1; 32])
        );
    }

    #[test]
    fn a_recurrence_is_keyed_by_the_producer_or_else_by_the_exact_source() {
        let at = ReplayCoordinate {
            content_hash: [3; 32],
            run_ref: Some("run:1".into()),
            checkpoint_ref: None,
        };
        let other = ReplayCoordinate {
            content_hash: [4; 32],
            ..at.clone()
        };
        let producer = Some(&b"pack:mail"[..]);
        assert_eq!(
            recurrence_key("t2a", &[0; 32], producer, &at),
            recurrence_key("t2a", &[0; 32], producer, &other)
        );
        assert_ne!(
            recurrence_key("t2a", &[0; 32], None, &at),
            recurrence_key("t2a", &[0; 32], None, &other)
        );
        assert_ne!(
            recurrence_key("t2a", &[0; 32], producer, &at),
            recurrence_key("t2a", &[0; 32], None, &at)
        );
    }

    #[test]
    fn a_duplicate_names_another_issue_and_only_a_duplicate_names_one() {
        assert!(check_duplicate_of(id(1), true, Some(id(2))).is_ok());
        assert!(check_duplicate_of(id(1), false, None).is_ok());
        for (dup, of) in [(true, None), (false, Some(id(2))), (true, Some(id(1)))] {
            assert_eq!(
                check_duplicate_of(id(1), dup, of),
                Err(Refused("duplicate review must name another issue"))
            );
        }
    }

    #[test]
    fn a_blocked_report_files_a_valid_finding_with_no_word_of_its_detail() {
        let finding = blocked_finding(
            IssueCategory::Permission,
            id(1),
            Some(id(2)),
            id(3),
            40,
            [9; 32],
        );
        let canonical = canonical_draft(finding).unwrap();
        assert_eq!(canonical.detector, "self_report.blocked.permission");
        assert_eq!(canonical.evidence, vec![id(3)]);
        assert!(diagnostic_id(&canonical).is_ok());
        assert!(
            speaks_for(None, Some(id(5)))
                && speaks_for(Some(id(5)), None)
                && speaks_for(Some(id(5)), Some(id(5)))
        );
        assert!(!speaks_for(Some(id(5)), Some(id(6))));
    }
}
