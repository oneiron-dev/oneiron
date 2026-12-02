//! Labels and windows: the read `standq.labels` (the one way another pack reads a label row: `typed-judgments`' fit),
//! the reads of one version's labels and windows, and the close of a window at its end (the armed job `standq.close`,
//! and the refresh's sweep of windows past their end). The rules are `outcome_label`'s (PORT of `Q/windows.rs`).
//!
//! A label row and a window row are written with their sources named (the answer's claim, and the fact where there
//! is one), so the view shows them only to the readers of those sources and an erase of either takes them.

use super::{StandqBody, encode, in_form, reached, version_of, writer};
use crate::forms::{LabelRow, LabelsAsked, LabelsShown, PlacedLabel, WindowClosed, WindowRow, question_name};
use crate::outcome_label::{WindowOutcome, window_due, window_outcome};
use crate::{kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{BeliefState, ClaimBody, ClaimId, EntityId, claim_key};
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
pub(super) fn read(cx: &ActContext, view: &dyn View, _core: &dyn CoreCalls, asked: LabelsAsked) -> Result<Answer, Refusal> {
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
        if label.as_ref().is_some_and(|l| asked.version.is_some_and(|v| v != l.version)) {
            continue;
        }
        labels.push(PlacedLabel { place: row.place, label });
    }
    let next = if full { last } else { None };
    Ok(Answer { output: encode(&LabelsShown { labels, next }), ..Answer::default() })
}

/// The labels and the windows of one version the act may read.
pub(super) fn of_version(cx: &ActContext, view: &dyn View, question: &EntityId, version: u32) -> (Vec<LabelRow>, Vec<WindowRow>) {
    let prefix = version_prefix(question, version);
    let labels = view.scan(&kinds::TABLE_LABEL, &prefix).into_iter().filter(|(_, row)| reached(cx, row)).filter_map(|(_, row)| row.read_in_form().ok()).collect();
    let windows = view.scan(&kinds::TABLE_WINDOW, &prefix).into_iter().filter(|(_, row)| reached(cx, row)).filter_map(|(_, row)| row.read_in_form().ok()).collect();
    (labels, windows)
}

/// The armed job: closes the window at `key`. A window already closed writes nothing (one row, closed once).
pub(super) fn close(body: &StandqBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, key: &RowKey) -> Result<Answer, Refusal> {
    let Some(row) = view.get(key).filter(|row| row.kind == kinds::WINDOW && reached(cx, row)) else {
        return Ok(Answer { output: encode(&WindowClosed::default()), ..Answer::default() });
    };
    let window = row.read_in_form::<WindowRow>().map_err(|_| super::unreadable("a window"))?;
    let (closed, batch) = close_one(body, cx, view, core, row.place, &window)?;
    let ends_in = match closed {
        Some(WindowOutcome::Silence(_)) => Some(words::LABELLED),
        Some(_) if !window.fact_came => Some(words::CLOSED_NO_FACT),
        _ => None,
    };
    let output = WindowClosed { closed: closed.is_some(), labelled_by_silence: matches!(closed, Some(WindowOutcome::Silence(_))) };
    Ok(Answer { output: encode(&output), batch, ends_in, ..Answer::default() })
}

/// Every open window past its end that the act reaches, closed (the refresh's sweep).
pub(super) fn close_due(body: &StandqBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls) -> Result<(u32, Batch), Refusal> {
    let mut batch = Batch::new();
    let mut closed = 0u32;
    for (_, row) in view.scan(&kinds::TABLE_WINDOW, b"") {
        if closed as usize >= WINDOWS_CLOSED_AT_MOST {
            break;
        }
        let Some(window) = reached(cx, &row).then(|| row.read_in_form::<WindowRow>().ok()).flatten() else { continue };
        if window.closed_at.is_some() || !window_due(window.ends_at, cx.at) {
            continue;
        }
        if let (Some(_), more) = close_one(body, cx, view, core, row.place, &window)? {
            batch = batch.and(more);
            closed += 1;
        }
    }
    Ok((closed, batch))
}

/// Closes one open window: writes it closed, and a label by silence when the binding maps silence and the answer
/// still stands for its reader. `None` when it was closed already.
fn close_one(body: &StandqBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, place: core_pack_api::rows::scope::Place, window: &WindowRow) -> Result<(Option<WindowOutcome>, Batch), Refusal> {
    if window.closed_at.is_some() {
        return Ok((None, Batch::new()));
    }
    let question = version_of(cx, view, &window.question, window.version)?;
    let answer_key = claim_key(window.unit, ClaimId(window.answer));
    let Some(binding) = question.authored.binding.as_ref() else { return Ok((None, Batch::new())) };
    let answer_stands = || core.memory().read_row(view, &answer_key).and_then(|row| row.read::<ClaimBody>()).is_some_and(|claim| claim.belief == BeliefState::Believed);
    let outcome = window_outcome(window.fact_came, binding, answer_stands);
    let writer = writer(cx, core);
    let closed = WindowRow { closed_at: Some(cx.at), ..*window };
    let key = window_key(&window.question, window.version, &window.answer);
    let mut batch = core.memory().put_table_row(view, body.kind(&kinds::WINDOW), &writer, in_form(key, kinds::WINDOW, place, &closed)?, std::slice::from_ref(&answer_key))?;
    if let WindowOutcome::Silence(label) = outcome {
        let row = label_of(window, window.answer, label, binding.weight_permille);
        let key = label_key(&window.question, window.version, &window.answer, &window.answer);
        batch = batch.and(core.memory().put_table_row(view, body.kind(&kinds::LABEL), &writer, in_form(key, kinds::LABEL, place, &row)?, std::slice::from_ref(&answer_key))?);
    }
    Ok((Some(outcome), batch))
}
