//! The pure rules of the pack, values in, values out (PORT of the old `wire_health.rs` and
//! `wire_health/evidence.rs`): what a crossing is, how it folds into its subject's question, when an answer covers
//! a later crossing, which rung answers an open question, what the ask to a person says, what a settlement of that
//! ask makes of the question, and which open questions one sweep takes. No clock (the moment is handed in), no
//! row, no view.

use crate::crossing;
use crate::forms::tasks::{AskOption, AskSpec, Asked, DefaultBranch, Settled};
use crate::forms::{AnsweredBy, Earlier, Label, Named, QuestionRow, QuestionState, ReportArgs, Subject, Verdict};
use core_pack_api::InnerCall;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;

/// A ceiling in code on the questions one read answers: it keeps the process alive, it is no policy.
pub const QUESTIONS_AT_MOST: usize = 1_024;

/// The typed question's text, as the old worker worded it (`wire_health.rs` `WORDING`).
pub const WORDING: &str = "Is everything okay past this threshold: a bot, or a valid burst?";

/// The thresholds and windows in force, as the Settings give them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thresholds {
    pub window_seconds: u64,
    pub per_verb: u64,
    pub per_caller: u64,
    pub covers_seconds: u64,
    pub max_names: usize,
}

/// A threshold as it is read: a value of 0 or below reads as the key's default (the old verb refused such a
/// value; a key with a range is need G207), so that no setting makes every report cross.
pub fn threshold_or_default(value: i64, default: i64) -> u64 {
    u64::try_from(if value <= 0 { default } else { value }).unwrap_or(0)
}

/// Whether a reported tally crosses. For the kind `crossing::CALLS` (the core's tally) the threshold is the
/// subject's own: a tally AT it crosses (the old check counted "past" from the threshold itself).
// CHOICE[vol-sources]: a crossing of another kind (a spend, an own rate, a limit, a scan, an e-sign ceremony) was
// judged by its owner against its own threshold before it was reported: it opens its question at any tally.
pub fn crosses(subject: &Subject, kind: &Name, tally: u64, t: &Thresholds) -> bool {
    if kind != &crossing::CALLS {
        return true;
    }
    let threshold = match subject {
        Subject::Caller(_) => t.per_caller,
        Subject::Verb(_) => t.per_verb,
    };
    tally >= threshold
}

/// The names a question keeps: the largest counts first, then by name (the same names give the same list,
/// whatever their order of arrival), each name once (its largest count), at most `max`: the rest is cut, never
/// refused. Old `evidence.rs` `named` and `MAX_NAMED` (16).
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
/// its subject and kind; an answered one covers until `covers_seconds` after the later of its answer and its last
/// crossing. Old `HealthCheck::covers` (`COVER_SECS`).
pub fn covers(row: &QuestionRow, at: Moment, covers_seconds: u64) -> bool {
    match row.state {
        QuestionState::Answered { at: answered, .. } => {
            let from = answered.0.max(row.last_raised.0);
            at.0 <= from.saturating_add(covers_seconds.saturating_mul(1_000))
        }
        _ => true,
    }
}

/// Folds one crossing into the question of its subject and kind (old `evidence.rs` `fold`): a question that is
/// open, or answered and still covering the crossing, counts it (one more crossing, the later of the two moments,
/// no new row); otherwise the crossing is a new open question in its place, and the answer, the answerer and the
/// label of the question it replaces are kept on it (`earlier`). Answers the row and whether it is new.
pub fn fold(existing: Option<QuestionRow>, report: &ReportArgs, at: Moment, t: &Thresholds) -> (QuestionRow, bool) {
    let earlier = match existing {
        Some(mut row) if covers(&row, at, t.covers_seconds) => {
            row.crossings = row.crossings.saturating_add(1);
            row.last_raised = Moment(row.last_raised.0.max(at.0));
            return (row, false);
        }
        Some(QuestionRow { state: QuestionState::Answered { verdict, by, at }, label, .. }) => Some(Earlier { verdict, by, at, label }),
        Some(row) => row.earlier,
        None => None,
    };
    (
        QuestionRow {
            subject: report.subject.clone(),
            kind: report.kind.clone(),
            tally: report.tally,
            window_seconds: t.window_seconds,
            machine: report.machine,
            names: kept_names(&report.names, t.max_names),
            crossings: 1,
            first_raised: at,
            last_raised: at,
            state: QuestionState::Open,
            label: None,
            earlier,
        },
        true,
    )
}

/// The rung that answers an open question. The typed question (`checkin.decide`, need G9) is not built and has
/// no rung here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rung {
    /// A known caller under a Grant that covers the verb: a valid burst, with no model call and no person asked.
    Rule,
    /// A question to the role that may answer.
    Person,
}

/// Which rung answers (old `wire_health.rs` `ask` and `GrantRule`): the rule for a crossing of the kind
/// `crossing::CALLS` alone (a spend or an own-rate crossing is not cleared by a Grant: old `evidence.rs`), and
/// then only when `known_under_grant`: for a caller's question, the caller; for a verb's, EVERY caller the crossing
/// names (not only the busiest: FIX 9531) is known to the vault under a Grant that covers the verb. Else a person.
pub fn rung(kind: &Name, known_under_grant: bool) -> Rung {
    if kind == &crossing::CALLS && known_under_grant { Rung::Rule } else { Rung::Person }
}

/// The ask of the last rung: about whom it is (the subject's id), of which kind, the tally, the window and the
/// kept names, each as an id with its count. Ids, counts and names of kinds: no content of any call.
pub fn ask_spec(row: &QuestionRow, who: Vec<Id>) -> AskSpec {
    let option = |v: Verdict| AskOption { id: v.option().to_string(), then: String::from("the question is answered; nothing else changes") };
    let names: Vec<String> = row.names.iter().map(|n| format!("{} ({})", n.name.id().to_hex(), n.count)).collect();
    let about = match row.subject {
        Subject::Caller(_) => "caller",
        Subject::Verb(_) => "verb",
    };
    let what = format!(
        "{WORDING} About the {about} {}: a crossing of the kind {}, first at {} ms, {} counted in {} seconds; it names: {}.",
        row.subject.id().to_hex(),
        row.kind,
        row.first_raised.0,
        row.tally,
        row.window_seconds,
        if names.is_empty() { String::from("nothing") } else { names.join(", ") },
    );
    AskSpec {
        what,
        options: vec![option(Verdict::ValidBurst), option(Verdict::ABot)],
        rec: None,
        who,
        need: 1,
        decide: None,
        until: None,
        default: DefaultBranch::AskMe,
        consult: false,
    }
}

/// What an ask that was MADE makes of its question, in the act that made it: asked, with the ask's id when the
/// answer of `tasks.ask` reads back, and asked with no id when it does not (unreadable bytes, or done and not at
/// hand). Never open again: a question left open after its ask left would be asked a second time by the next sweep.
pub fn asked(made: &InnerCall) -> QuestionState {
    let ask = match made {
        InnerCall::Done(bytes) => postcard::from_bytes::<Asked>(bytes).ok().map(|asked| asked.ask),
        _ => None,
    };
    QuestionState::Asked { ask }
}

/// What the settlement of its ask makes of an asked question: one of the two answers, given by a person, answers
/// it at the settlement's own moment (the old code kept the person's moment, not the sweep's); every other
/// settlement (decided otherwise, a third option, no answer, a default, a conflict) puts it back to open, so that
/// the next sweep asks again and no unanswered question covers later crossings for good.
pub fn after_settlement(how: &Settled, settled_at: Moment) -> QuestionState {
    let word = match how {
        Settled::Collected { words } => words.first().and_then(|(by, option)| Some((Verdict::from_option(option)?, *by))),
        _ => None,
    };
    match word {
        Some((verdict, by)) => QuestionState::Answered { verdict, by: AnsweredBy::Person(by), at: settled_at },
        None => QuestionState::Open,
    }
}

/// Whether a label may still be written at `at`: until `horizon_seconds` after the answer's moment, and after the
/// first crossing while the question is not answered. Old `OUTCOME_HORIZON_SECS`, counted from the decision.
pub fn label_in_horizon(row: &QuestionRow, at: Moment, horizon_seconds: u64) -> bool {
    let from = match row.state {
        QuestionState::Answered { at: answered, .. } => answered,
        _ => row.first_raised,
    };
    at.0 <= from.0.saturating_add(horizon_seconds.saturating_mul(1_000))
}

/// The open questions one sweep takes: at most `page`, in key order, starting AFTER the last key the sweep before
/// took and going round to the first, so that a full page of questions that wait on people starves no other (the
/// old worker read every check, a page at a time: FIX 10866). Answers the positions taken, in the order taken.
/// `keys` are in ascending order.
pub fn page_after(keys: &[&[u8]], last: &[u8], page: usize) -> Vec<usize> {
    let start = keys.partition_point(|k| *k <= last);
    (0..keys.len()).map(|i| (start + i) % keys.len()).take(page).collect()
}

/// A question without the ids of erased people and agents (old FIX 3520: a crossing "folds without" an actor an
/// erase took): a name of such a caller is dropped with its count (the subject's own tally stays); an answer or a
/// label such a person gave stands, without the id.
pub fn without(mut row: QuestionRow, gone: &[Id]) -> QuestionRow {
    let by = |by: AnsweredBy| match by {
        AnsweredBy::Person(id) if gone.contains(&id) => AnsweredBy::ErasedPerson,
        other => other,
    };
    let label = |label: Option<Label>| label.map(|l| Label { by: l.by.filter(|id| !gone.contains(id)), ..l });
    row.names.retain(|n| !matches!(&n.name, Subject::Caller(id) if gone.contains(id)));
    if let QuestionState::Answered { verdict, by: answerer, at } = row.state {
        row.state = QuestionState::Answered { verdict, by: by(answerer), at };
    }
    row.label = label(row.label);
    row.earlier = row.earlier.map(|e| Earlier { by: by(e.by), label: label(e.label), ..e });
    row
}
