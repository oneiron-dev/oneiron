//! The pure rules of the pack, values in, values out (PORT of the old `wire_health.rs` and
//! `wire_health/evidence.rs`): what a crossing is, how it folds into its subject's question, when an answer covers
//! a later crossing, and which rung answers an open question. No clock (the moment is handed in), no row, no view.

use crate::forms::{AnsweredBy, Named, QuestionRow, QuestionState, ReportArgs, Subject, Verdict};
use core_pack_api::rows::scope::Moment;

/// A ceiling in code on the names one report may carry: it keeps the process alive, it is no policy (the key
/// `volume.question.max_names` is the policy and keeps fewer).
pub const MAX_NAMES_TAKEN_IN: usize = 4_096;

/// The thresholds and windows in force, as the Settings give them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thresholds {
    pub window_seconds: u64,
    pub per_verb: u64,
    pub per_caller: u64,
    pub covers_seconds: u64,
    pub max_names: usize,
}

/// Whether a reported tally crosses the threshold of its subject's kind. A threshold is a point at which to ask:
/// a tally AT it crosses (the old check counted "past" from the threshold itself: `count >= threshold`).
pub fn crosses(subject: &Subject, tally: u64, t: &Thresholds) -> bool {
    let threshold = match subject {
        Subject::Caller(_) => t.per_caller,
        Subject::Verb(_) => t.per_verb,
    };
    tally >= threshold
}

/// The names a question keeps: the largest counts first, then by name (the same names give the same list,
/// whatever their order of arrival), each name once (its largest count), at most `max`.
/// Old `evidence.rs` `named` and `MAX_NAMED` (16).
pub fn kept_names(names: &[Named], max: usize) -> Vec<Named> {
    let mut by_name: std::collections::BTreeMap<&Subject, u64> = std::collections::BTreeMap::new();
    for n in names {
        let c = by_name.entry(&n.name).or_insert(0);
        *c = (*c).max(n.count);
    }
    let mut kept: Vec<Named> = by_name.into_iter().map(|(name, count)| Named { name: name.clone(), count }).collect();
    kept.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
    kept.truncate(max);
    kept
}

/// Whether a question is still open (not answered).
pub fn is_open(state: &QuestionState) -> bool {
    matches!(state, QuestionState::Open | QuestionState::Asked { .. })
}

/// Whether a question's answer still covers a crossing raised at `at`: an open question covers every crossing of
/// its subject; an answered one covers until `covers_seconds` after the later of its answer and its last crossing.
/// Old `HealthCheck::covers` (`COVER_SECS`).
pub fn covers(row: &QuestionRow, at: Moment, covers_seconds: u64) -> bool {
    match row.state {
        QuestionState::Answered { at: answered, .. } => {
            let from = answered.0.max(row.last_raised.0);
            at.0 <= from.saturating_add(covers_seconds.saturating_mul(1_000))
        }
        _ => true,
    }
}

/// Folds one crossing into its subject's question (old `evidence.rs` `fold`): a question that is open, or answered
/// and still covering the crossing, counts it (one more crossing, the later of the two moments, no new row);
/// otherwise the crossing is a new open question in its place. Answers the row and whether it is new.
pub fn fold(existing: Option<QuestionRow>, report: &ReportArgs, at: Moment, t: &Thresholds) -> (QuestionRow, bool) {
    match existing {
        Some(mut row) if covers(&row, at, t.covers_seconds) => {
            row.crossings = row.crossings.saturating_add(1);
            row.last_raised = Moment(row.last_raised.0.max(at.0));
            (row, false)
        }
        _ => (
            QuestionRow {
                subject: report.subject.clone(),
                tally: report.tally,
                window_seconds: t.window_seconds,
                machine: report.machine,
                names: kept_names(&report.names, t.max_names),
                crossings: 1,
                first_raised: at,
                last_raised: at,
                state: QuestionState::Open,
                label: None,
            },
            true,
        ),
    }
}

/// The rung that answers an open question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rung {
    /// A known caller under a Grant that covers the verb: a valid burst, with no model call and no person asked.
    Rule,
    /// The typed question (`checkin.decide`, need G9). Never chosen while G9 is not built.
    Typed,
    /// A question to the role that may answer.
    Person,
}

/// Which rung answers (old `wire_health.rs` `ask`): the rule first; then the typed path when there is one; then a
/// person. `known_under_grant`: the subject is a caller the vault knows and whose Grant covers the verbs it called.
/// A verb's subject never passes by the rule (the old rule read only an actor's grants).
pub fn rung(subject: &Subject, known_under_grant: bool, typed_path: bool) -> Rung {
    match subject {
        Subject::Caller(_) if known_under_grant => Rung::Rule,
        _ if typed_path => Rung::Typed,
        _ => Rung::Person,
    }
}

/// The state a rung's answer writes.
pub fn answered(verdict: Verdict, by: AnsweredBy, at: Moment) -> QuestionState {
    QuestionState::Answered { verdict, by, at }
}

/// Whether a label may still be written at `at`: until `horizon_seconds` after the question's first crossing.
/// Old `OUTCOME_HORIZON_SECS`.
pub fn label_in_horizon(row: &QuestionRow, at: Moment, horizon_seconds: u64) -> bool {
    at.0 <= row.first_raised.0.saturating_add(horizon_seconds.saturating_mul(1_000))
}
