//! The pure rules of the pack, values in, values out (PORT of the old `wire_health.rs` and
//! `wire_health/evidence.rs`): what a crossing is, how it folds into its subject's question, when an answer covers
//! a later crossing, which rung answers an open question, what the ask to a person says, what a settlement of that
//! ask makes of the question, and which open questions one sweep takes. No clock (the moment is handed in), no
//! row, no view.

use crate::crossing;
use crate::forms::tasks::{AskOption, AskSpec, Asked, DefaultBranch, Settled};
use crate::forms::{AnsweredBy, Earlier, Label, Named, PURPOSE_SWEEP_ORDER, QuestionRow, QuestionState, ReportArgs, Subject, Verdict};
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
    !matches!(state, QuestionState::Answered { .. })
}

/// How often a question is asked of a person at most: once, and once again `volume.answer.covers_seconds` after
/// that ask when its settlement gave neither answer; then it is left to a label.
pub const ASKS_AT_MOST: u32 = 2;

fn ms(seconds: u64) -> u64 {
    seconds.saturating_mul(1_000)
}

/// Whether nobody will be asked about the question again: asked with no id read back (ASK-NO-ID), or asked
/// `ASKS_AT_MOST` times with no answer. Such a question is left to a label and lapses like an answer.
pub fn waits_on_nobody(row: &QuestionRow) -> bool {
    matches!(row.state, QuestionState::Asked { ask: None }) || (row.state == QuestionState::Open && row.asks >= ASKS_AT_MOST)
}

/// Whether a question still covers a crossing raised at `at`: an open question that may still be asked covers
/// every crossing of its subject and kind; an answered one covers until `covers_seconds` after the later of its
/// answer and its last crossing; one that waits on nobody until `covers_seconds` after its last crossing, so that
/// the next crossing opens a new question. Old `HealthCheck::covers` (`COVER_SECS`).
pub fn covers(row: &QuestionRow, at: Moment, covers_seconds: u64) -> bool {
    let from = match row.state {
        QuestionState::Answered { at: answered, .. } => answered.0.max(row.last_raised.0),
        _ if waits_on_nobody(row) => row.last_raised.0,
        _ => return true,
    };
    at.0 <= from.saturating_add(ms(covers_seconds))
}

/// Whether the sweep has work on a question at `at`: an open one never asked, or asked once with no answer and
/// more than `covers_seconds` since that ask; an asked one whose ask's id is known (its settlement is read); one
/// whose ask is owed a withdrawal.
pub fn due(row: &QuestionRow, at: Moment, covers_seconds: u64) -> bool {
    match (&row.state, row.last_asked) {
        (QuestionState::Open, _) if row.asks == 0 => true,
        (QuestionState::Open, Some(_)) => row.asks < ASKS_AT_MOST && overdue(row, at, covers_seconds),
        (QuestionState::Asked { ask: Some(_) } | QuestionState::Withdrawing { .. }, _) => true,
        _ => false,
    }
}

/// Whether more than `covers_seconds` passed since the question's last ask: an open one may be asked again; an
/// asked one with no settlement has its ask read, to learn whether it still stands (the Owner may have cancelled it).
pub fn overdue(row: &QuestionRow, at: Moment, covers_seconds: u64) -> bool {
    row.last_asked.is_some_and(|asked| at.0 > asked.0.saturating_add(ms(covers_seconds)))
}

/// The question after the ask it was owed a withdrawal of no longer stands (`ended`: what the ask's end made of it,
/// `after_settlement`, or `Open` when it ended with no answer), or after a caller not named before reopened it.
/// An answer is kept as the earlier one with its label, and a new round of asks begins: `asks` 0, never asked (old
/// `evidence.rs` `superseded`, FIX 10868: the new caller's check is asked). Otherwise open, the count kept.
pub fn reopened(row: QuestionRow, ended: QuestionState) -> QuestionRow {
    match ended {
        QuestionState::Answered { verdict, by, at } => {
            QuestionRow { earlier: Some(Earlier { verdict, by, at, label: row.label.clone() }), label: None, asks: 0, last_asked: None, state: QuestionState::Open, ..row }
        }
        _ => QuestionRow { state: QuestionState::Open, ..row },
    }
}

/// Whether the sweep may ask the question now: open (an owed ask withdrawn first) and asked fewer than
/// `ASKS_AT_MOST` times.
pub fn may_ask(row: &QuestionRow) -> bool {
    row.state == QuestionState::Open && row.asks < ASKS_AT_MOST
}

/// The question after the sweep moved it to `state` at `at`: an ask made counts once more, with its moment.
pub fn moved(row: &QuestionRow, state: QuestionState, at: Moment) -> QuestionRow {
    let asked = matches!(state, QuestionState::Asked { .. });
    QuestionRow { asks: row.asks.saturating_add(u32::from(asked)), last_asked: if asked { Some(at) } else { row.last_asked }, state, ..row.clone() }
}

/// Folds one crossing into the question of its subject and kind (old `evidence.rs` `fold`): a question that is
/// open, or answered and still covering the crossing, counts it (one more crossing, the later of the two moments,
/// no new row); otherwise the crossing is a new open question in its place, and the answer, the answerer and the
/// label of the question it replaces are kept on it (`earlier`). Answers the row and whether it is new.
pub fn fold(existing: Option<QuestionRow>, report: &ReportArgs, at: Moment, t: &Thresholds) -> (QuestionRow, bool) {
    let earlier = match existing {
        Some(row) if covers(&row, at, t.covers_seconds) => return (counted(row, report, at, t), false),
        Some(QuestionRow { state: QuestionState::Answered { verdict, by, at }, label, .. }) => Some(Earlier { verdict, by, at, label }),
        // A lapsed question that nobody answered carries the answer before it: the last answer only.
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
            asks: 0,
            last_asked: None,
        },
        true,
    )
}

/// A crossing a standing question covers: one more crossing, the later moment, and the report's names folded into
/// the kept ones. A caller the question did not name before makes it a new check (old `evidence.rs` `superseded`,
/// FIX 10868; every caller the crossing keeps is judged, FIX 9531): an answer it held is kept as the earlier one
/// and it is open again with a new round of asks (`reopened`: the new caller's check is asked); an ask whose id is
/// known stays on the row, owed a withdrawal, until the sweep withdraws it (old `wire_health.rs`
/// `Superseded { question, unit }`). While asked or owed, a new name never resets `asks`: a round ends only at an
/// answer, so `ASKS_AT_MOST` holds under a flood whose callers churn through the kept names.
fn counted(mut row: QuestionRow, report: &ReportArgs, at: Moment, t: &Thresholds) -> QuestionRow {
    row.crossings = row.crossings.saturating_add(1);
    row.last_raised = Moment(row.last_raised.0.max(at.0));
    let before: Vec<Subject> = row.names.iter().map(|n| n.name.clone()).collect();
    row.names = kept_names(&[row.names.as_slice(), report.names.as_slice()].concat(), t.max_names);
    if row.names.iter().any(|n| matches!(n.name, Subject::Caller(_)) && !before.contains(&n.name)) {
        row.state = match row.state {
            QuestionState::Answered { .. } => return reopened(row.clone(), row.state),
            QuestionState::Asked { ask: Some(ask) } => QuestionState::Withdrawing { ask },
            QuestionState::Asked { ask: None } => QuestionState::Open,
            standing => standing,
        };
    }
    row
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

/// The ask of the last rung: about what it is (a caller, or the verb by its name), of which kind, the tally, the
/// window and the kept names with their counts. The text names no caller: no id and no name of a person or an
/// agent (a caller's ids stand on the question, read by `volume.questions` at the ask's place). The ask of a
/// caller's question is `about` that caller, so the caller's erase takes it in `tasks`; a verb's names nobody.
/// Counts and names of verbs and kinds: no content of any call.
pub fn ask_spec(row: &QuestionRow, who: Vec<Id>) -> AskSpec {
    let option = |v: Verdict| AskOption { id: v.option().to_string(), then: String::from("the question is answered; nothing else changes") };
    let said = |s: &Subject| match s {
        Subject::Caller(_) => String::from("a caller"),
        Subject::Verb(verb) => format!("the verb {verb}"),
    };
    let names: Vec<String> = row.names.iter().map(|n| format!("{} ({})", said(&n.name), n.count)).collect();
    let what = format!(
        "{WORDING} About {}: a crossing of the kind {}, first at {} ms, {} counted in {} seconds; it names: {}. The question and its ids: volume.questions at this place.",
        said(&row.subject),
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
        about: match row.subject {
            Subject::Caller(caller) => Some(caller),
            Subject::Verb(_) => None,
        },
    }
}

/// What an ask that was MADE makes of its question, in the act that made it: asked, with the ask's id when the
/// answer of `tasks.ask` reads back, and asked with no id when it does not (unreadable bytes, or done and not at
/// hand). Never open again: a question left open after its ask left would be asked a second time by the next sweep;
/// one asked with no id waits on nobody and lapses (`covers`).
pub fn asked(made: &InnerCall) -> QuestionState {
    let ask = match made {
        InnerCall::Done(bytes) => postcard::from_bytes::<Asked>(bytes).ok().map(|asked| asked.ask),
        _ => None,
    };
    QuestionState::Asked { ask }
}

/// What the settlement of its ask makes of an asked question: one of the two answers, given by a person, answers
/// it at the settlement's own moment (the old code kept the person's moment, not the sweep's); every other
/// settlement (decided otherwise, a third option, no answer, a default, a conflict, words of the person's own, which
/// are no verdict) puts it back to open: it is asked again once, `covers_seconds` after the first ask (`due`), then
/// left to a label, and it lapses (`covers`).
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

/// Where a question stands in the sweep's order: a fingerprint of its whole key, so that the row that keeps where
/// a sweep stopped holds no caller's id (an erase of the caller leaves nothing in it).
pub fn sweep_order(key: &[u8]) -> Vec<u8> {
    Id::of(PURPOSE_SWEEP_ORDER, &[key]).to_stored().to_vec()
}

/// The open questions one sweep takes: at most `page`, in the sweep's order, starting AFTER the last one the sweep
/// before took and going round to the first, so that a full page of questions that wait on people starves no other
/// (the old worker read every check, a page at a time: FIX 10866). Answers the positions taken, in the order taken.
/// `keys` (each a `sweep_order`) are in ascending order.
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

/// The ask to withdraw when an erase scrubs a question (old `wire_health.rs`, FIX 3520: the queued ask went with
/// the check): the ask of a question asked with its id known whose kept names held an erased id. The entry that
/// hears only marks it owed (`owed`); the sweep withdraws it.
pub fn ask_to_withdraw(before: &QuestionRow, gone: &[Id]) -> Option<Id> {
    let named = before.names.iter().any(|n| matches!(&n.name, Subject::Caller(id) if gone.contains(id)));
    match before.state {
        QuestionState::Asked { ask: Some(ask) } if named => Some(ask),
        _ => None,
    }
}

/// A question whose ask is owed a withdrawal: still asked, the ask's id kept, no word and no id of a person added.
pub fn owed(row: QuestionRow, ask: Id) -> QuestionRow {
    QuestionRow { state: QuestionState::Withdrawing { ask }, ..row }
}
