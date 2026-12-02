//! Labels and windows: the read `standq.labels` (the one way another pack reads a label row: `typed-judgments`' fit),
//! the reads of one version's labels and windows, and the close of a window at its end (the armed job `standq.close`,
//! and the refresh's sweep of windows past their end). The rules are `outcome_label`'s (PORT of `Q/windows.rs`).
//!
//! A label row and a window row are written with their sources named (the answer's claim, and the fact where there
//! is one), so the view shows them only to the readers of those sources and an erase of either takes them.

use super::{StandqBody, encode, in_form, reached, runs_for, version_of, writer};
use crate::forms::{LabelRow, LabelsAsked, LabelsShown, PlacedLabel, WindowClosed, WindowRow, question_name};
use crate::outcome_label::{FactSeen, FactSubject, FactValue, WindowOutcome, label_for_fact, silence_label_read, window_due, window_outcome};
use crate::{kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{BeliefState, ClaimBody, ClaimId, EntityId, Filter, TABLE_CLAIM, claim_key, claim_of_key};
use core_pack_api::rows::store::{Batch, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};

/// The most label rows one page of `standq.labels` answers. A ceiling that keeps one answer bounded, set high; the
/// caller asks the next page with the cursor.
pub const LABELS_PAGE: usize = 4_096;

/// The most windows one refresh closes. A ceiling that keeps one act bounded, set high; the next run closes the rest.
pub const WINDOWS_CLOSED_AT_MOST: usize = 16_384;

/// The key prefix of one version's rows in the label and window tables: `<question name>/<version>/`.
pub fn version_prefix(question: &EntityId, version: u32) -> Vec<u8> {
    [question_name(question).as_bytes(), b"/", &version.to_be_bytes(), b"/"].concat()
}

/// The key of a window: its version's prefix, then the answer's stored id.
pub fn window_key(question: &EntityId, version: u32, answer: &Id) -> RowKey {
    RowKey::new(kinds::TABLE_WINDOW, [version_prefix(question, version).as_slice(), &answer.to_stored()].concat())
}

/// The key of a label: its version's prefix, the answer, then the fact (the answer itself for a label by silence):
/// one label for one answer and one fact (STANDQ-I3).
pub fn label_key(question: &EntityId, version: u32, answer: &Id, fact: &Id) -> RowKey {
    RowKey::new(kinds::TABLE_LABEL, [version_prefix(question, version).as_slice(), &answer.to_stored(), b"/", &fact.to_stored()].concat())
}

/// The label a window's answer takes: the decision's numbers come from the window row.
pub fn label_of(window: &WindowRow, fact: Id, label: bool, weight_permille: u16) -> LabelRow {
    LabelRow {
        question: question_name(&window.question),
        version: window.version,
        answer: window.answer,
        fact,
        label,
        weight_permille,
        chance_permille: window.chance_permille,
        route: window.route,
        model: window.model,
        policy: window.policy,
        yes_no: window.yes_no,
    }
}

/// `standq.labels`: one page of label rows, in key order, of one question (and version) or of every question the
/// caller may read, each with its place; a row that does not read as its form is shown as `None`.
pub(super) fn read(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, asked: LabelsAsked) -> Result<Answer, Refusal> {
    let prefix: Vec<u8> = match (&asked.question, asked.version) {
        (Some(name), Some(version)) => [name.as_bytes(), b"/", &version.to_be_bytes(), b"/"].concat(),
        (Some(name), None) => [name.as_bytes(), b"/"].concat(),
        (None, _) => Vec::new(),
    };
    let from = asked.after.as_ref().map_or_else(|| prefix.clone(), |after| [after.as_slice(), &[0]].concat());
    if !from.starts_with(&prefix) {
        return Err(Refusal::new(words::INPUT_UNREADABLE, "the cursor is not of the question asked"));
    }
    let page = view.scan_range(&kinds::TABLE_LABEL, &from, None, LABELS_PAGE);
    let mut labels = Vec::new();
    let mut last = None;
    let full = page.len() == LABELS_PAGE;
    for (key, row) in page {
        if !key.starts_with(&prefix) {
            last = None;
            break;
        }
        last = Some(key);
        if !reached(cx, &row) {
            continue;
        }
        let label = row.read_in_form::<LabelRow>().ok();
        if label.as_ref().is_some_and(|l| asked.version.is_some_and(|v| v != l.version) || !shown(cx, view, core, l)) {
            continue;
        }
        labels.push(PlacedLabel { place: row.place, label });
    }
    let next = if full { last } else { None };
    Ok(Answer { output: encode(&LabelsShown { labels, next }), ..Answer::default() })
}

/// The labels and the windows of one version the act may read.
pub(super) fn of_version(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, question: &EntityId, version: u32) -> (Vec<LabelRow>, Vec<WindowRow>) {
    let prefix = version_prefix(question, version);
    let labels = view.scan(&kinds::TABLE_LABEL, &prefix).into_iter().filter(|(_, row)| reached(cx, row)).filter_map(|(_, row)| row.read_in_form::<LabelRow>().ok()).filter(|l| shown(cx, view, core, l)).collect();
    let windows = view.scan(&kinds::TABLE_WINDOW, &prefix).into_iter().filter(|(_, row)| reached(cx, row)).filter_map(|(_, row)| row.read_in_form().ok()).collect();
    (labels, windows)
}

/// Whether a label row is shown: a label by a fact always; a label by silence (its fact is its answer) only while its
/// answer still stands and no fact has labelled the answer since (the old read, `silence_label_read`: a fact inside
/// the window recorded after the close outranks the silence).
fn shown(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, label: &LabelRow) -> bool {
    if label.fact != label.answer {
        return true;
    }
    let of_answer = [label.question.as_bytes(), b"/", &label.version.to_be_bytes(), b"/", &label.answer.to_stored()].concat();
    let fact_since = view.scan(&kinds::TABLE_LABEL, &[of_answer.as_slice(), b"/"].concat()).iter().any(|(_, row)| reached(cx, row) && row.read_in_form::<LabelRow>().is_ok_and(|l| l.fact != l.answer));
    let window = view.get(&RowKey::new(kinds::TABLE_WINDOW, of_answer)).and_then(|row| row.read_in_form::<WindowRow>().ok());
    let stands = window.is_some_and(|w| answer_stands(view, core, &claim_key(w.unit, ClaimId(w.answer))));
    silence_label_read(WindowOutcome::Silence(label.label), stands, fact_since).is_some()
}

fn answer_stands(view: &dyn View, core: &dyn CoreCalls, answer: &RowKey) -> bool {
    core.memory().read_row(view, answer).and_then(|row| row.read::<ClaimBody>()).is_some_and(|claim| claim.belief == BeliefState::Believed)
}

/// The facts whose labels of the window's answer stand: the sources a window that closes after a fact names.
fn facts_labelled(view: &dyn View, window: &WindowRow) -> Vec<RowKey> {
    let of_answer = [version_prefix(&window.question, window.version).as_slice(), &window.answer.to_stored(), b"/"].concat();
    let labels = view.scan(&kinds::TABLE_LABEL, &of_answer).into_iter().filter_map(|(_, row)| row.read_in_form::<LabelRow>().ok());
    labels.filter(|l| l.fact != l.answer).map(|l| claim_key(window.unit, ClaimId(l.fact))).collect()
}

/// The armed job: closes the window at `key`. Only the pack's own act trusts the armed key (a call by hand carries the
/// caller's arguments), and only for a window that is due: anything else is refused and writes nothing. A window
/// already closed, or one of a question the job does not run for (`runs_for`, need G12), writes nothing.
pub(super) fn close(body: &StandqBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, key: &RowKey) -> Result<Answer, Refusal> {
    let not_due = || Refusal::new(words::WINDOW_NOT_DUE, "only the pack's own job closes a window, at its end");
    if !cx.is_own_act_of(&crate::PACK) {
        return Err(not_due());
    }
    let nothing = || Ok(Answer { output: encode(&WindowClosed::default()), ..Answer::default() });
    let Some(row) = view.get(key).filter(|row| row.kind == kinds::WINDOW && reached(cx, row)) else { return nothing() };
    let window = row.read_in_form::<WindowRow>().map_err(|_| super::unreadable("a window"))?;
    if !window_due(window.ends_at, cx.at) {
        return Err(not_due());
    }
    let owners = core.owners()?;
    if !version_of(cx, view, core, &window.question, window.version).is_ok_and(|q| runs_for(cx, &owners, q.asker)) {
        return nothing();
    }
    // Every fact inside the window labels the answer, whenever it was recorded; a fact outranks silence at the close.
    let (written, by_facts, facts) = label_by_facts(body, cx, view, core, row.place, &window)?;
    let (closed, batch) = close_one(body, cx, view, core, row.place, &window, facts)?;
    let ends_in = match closed {
        _ if written > 0 => Some(words::LABELLED),
        Some(WindowOutcome::Silence(_)) => Some(words::LABELLED),
        Some(WindowOutcome::Unknown) => Some(words::CLOSED_NO_FACT),
        _ => None,
    };
    let output = WindowClosed { closed: closed.is_some(), labelled_by_silence: matches!(closed, Some(WindowOutcome::Silence(_))) };
    Ok(Answer { output: encode(&output), batch: by_facts.and(batch), ends_in, ..Answer::default() })
}

/// The refresh's sweep over every open window the act reaches (the old arrival's match and `close_due_outcome_windows`,
/// while no entry hears the kinds a binding names, need G112): a fact about the answered unit that falls inside the
/// window writes one label, whichever was written first and whenever it was recorded, also after the window closed
/// (STANDQ-I3; the old pump judged such a fact on every pass); a window closes at its end, naming the facts that
/// labelled it, or with a label by silence when none did and the binding says what silence means (STANDQ-I4). A window of a question the
/// act does not run for (`runs_for`: the job, an Owner's question alone while G12 is open) is left as it is: the
/// job reads under the pack's own Grant, and the asker may not read the facts it sees. Answers the labels written
/// and the windows closed.
pub(super) fn sweep(body: &StandqBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, owners: &[Id]) -> Result<(u32, u32, Batch), Refusal> {
    let mut batch = Batch::new();
    let (mut labelled, mut closed) = (0u32, 0u32);
    for (_, row) in view.scan(&kinds::TABLE_WINDOW, b"") {
        if closed as usize >= WINDOWS_CLOSED_AT_MOST {
            break;
        }
        let Some(window) = reached(cx, &row).then(|| row.read_in_form::<WindowRow>().ok()).flatten() else { continue };
        if !version_of(cx, view, core, &window.question, window.version).is_ok_and(|q| runs_for(cx, owners, q.asker)) {
            continue;
        }
        let (written, more, facts) = label_by_facts(body, cx, view, core, row.place, &window)?;
        batch = batch.and(more);
        labelled += written;
        if window.closed_at.is_none()
            && window_due(window.ends_at, cx.at)
            && let (Some(outcome), more) = close_one(body, cx, view, core, row.place, &window, facts)?
        {
            batch = batch.and(more);
            labelled += u32::from(matches!(outcome, WindowOutcome::Silence(_)));
            closed += 1;
        }
    }
    Ok((labelled, closed, batch))
}

/// The claims about one unit one page of the sweep's read holds; the read goes on page after page to the prefix's end.
pub const FACTS_PAGE: usize = 65_536;

/// A claim as the label rule reads it: a fact about a row, its value as its text, when it holds (else when it was
/// written), and `question` when it is an answer of that question (an answer never labels its own question).
pub fn fact_of_claim<'a>(claim: &'a ClaimBody, kind: &Name, written_at: core_pack_api::rows::scope::Moment, question: &EntityId) -> FactSeen<'a> {
    let own = kind == &kinds::ANSWER && claim.predicate.as_str().strip_prefix(question_name(question).as_str()).is_some_and(|rest| rest.starts_with(".v"));
    FactSeen {
        predicate: claim.predicate.as_str(),
        subject: FactSubject::Row,
        value: FactValue::Text(&claim.value),
        occurred_at: claim.holds.from.unwrap_or(written_at),
        answer_of_question: own.then_some(*question),
    }
}

/// The labels the facts about the window's unit give its answer, open window or closed, and the keys of the facts
/// that labelled it in this act. A label that stands for that fact already is not written again; the window is
/// written only at its close.
fn label_by_facts(body: &StandqBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, place: core_pack_api::rows::scope::Place, window: &WindowRow) -> Result<(u32, Batch, Vec<RowKey>), Refusal> {
    let question = version_of(cx, view, core, &window.question, window.version)?;
    let Some(binding) = question.authored.binding.as_ref() else { return Ok((0, Batch::new(), Vec::new())) };
    let answered_at = core_pack_api::rows::scope::Moment(window.ends_at.0.saturating_sub(binding.horizon.saturating_mul(1_000)));
    let answer_key = claim_key(window.unit, ClaimId(window.answer));
    let filter = Filter { kinds: Vec::new(), inside: Some(cx.place), ..Filter::default() };
    let prefix = window.unit.id().to_stored();
    let writer = writer(cx, core);
    let mut batch = Batch::new();
    let mut written = 0u32;
    let mut labelled = Vec::new();
    let mut after: Option<Vec<u8>> = None;
    loop {
        let page = core.memory().read_rows_after(view, &TABLE_CLAIM, &filter, &prefix, after.as_deref(), FACTS_PAGE);
        let last_page = page.len() < FACTS_PAGE;
        after = page.last().map(|seen| seen.key.key.clone());
        for seen in page {
            let (Some(claim), Some((subject, fact))) = (seen.row.read::<ClaimBody>(), claim_of_key(&seen.key)) else { continue };
            if subject != window.unit || fact.0 == window.answer || claim.belief != BeliefState::Believed {
                continue;
            }
            let Some(label) = label_for_fact(window.question, binding, answered_at, &fact_of_claim(&claim, &seen.row.kind, seen.row.stamp.when, &window.question)) else { continue };
            let key = label_key(&window.question, window.version, &window.answer, &fact.0);
            if view.get(&key).is_some() {
                continue;
            }
            let row = label_of(window, fact.0, label, binding.weight_permille);
            batch = batch.and(core.memory().put_table_row(view, body.kind(&kinds::LABEL), &writer, in_form(key, kinds::LABEL, place, &row)?, &[answer_key.clone(), seen.key.clone()])?);
            labelled.push(seen.key);
            written += 1;
        }
        if last_page {
            break;
        }
    }
    Ok((written, batch, labelled))
}

/// Closes one open window: writes it closed, naming among its sources every fact that labelled its answer (those
/// standing and `labelled_now`, so the row that says a fact came is shown only to a reader of the facts), or with a
/// label by silence when no fact did, the binding maps silence and the answer still stands for its reader. `None`
/// when it was closed already.
fn close_one(body: &StandqBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, place: core_pack_api::rows::scope::Place, window: &WindowRow, labelled_now: Vec<RowKey>) -> Result<(Option<WindowOutcome>, Batch), Refusal> {
    if window.closed_at.is_some() {
        return Ok((None, Batch::new()));
    }
    let question = version_of(cx, view, core, &window.question, window.version)?;
    let answer_key = claim_key(window.unit, ClaimId(window.answer));
    let Some(binding) = question.authored.binding.as_ref() else { return Ok((None, Batch::new())) };
    let mut facts = facts_labelled(view, window);
    facts.extend(labelled_now);
    facts.sort();
    facts.dedup();
    let outcome = window_outcome(!facts.is_empty(), binding, || answer_stands(view, core, &answer_key));
    let writer = writer(cx, core);
    let closed = WindowRow { closed_at: Some(cx.at), fact_came: !facts.is_empty(), ..*window };
    let key = window_key(&window.question, window.version, &window.answer);
    let sources: Vec<RowKey> = std::iter::once(answer_key.clone()).chain(facts).collect();
    let mut batch = core.memory().put_table_row(view, body.kind(&kinds::WINDOW), &writer, in_form(key, kinds::WINDOW, place, &closed)?, &sources)?;
    if let WindowOutcome::Silence(label) = outcome {
        let row = label_of(window, window.answer, label, binding.weight_permille);
        let key = label_key(&window.question, window.version, &window.answer, &window.answer);
        batch = batch.and(core.memory().put_table_row(view, body.kind(&kinds::LABEL), &writer, in_form(key, kinds::LABEL, place, &row)?, std::slice::from_ref(&answer_key))?);
    }
    Ok((Some(outcome), batch))
}
