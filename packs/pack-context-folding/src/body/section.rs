//! The entry that fills the board's section FOLDS: the reader's pending marks and folds at the call's place, with
//! their handles and spans. No summary text and no note: the board shows the handles. Each line is about the first
//! turn of its span (a row of the log the board reads again through the caller's view: the board is shown no row
//! of this pack's own tables), so a reader who may not read that turn gets no line.

use super::ledger_rows::{PendingRow, StubRow};
use super::{Call, output};
use crate::fold_ledger::fold_handle;
use crate::forms::board_forms::{Cell, CellValue, Count, Part, SectionAnswer, SectionRequest, TypedRow};
use crate::kinds;
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Row, RowKey};


fn line(key: RowKey, fold: u64, from: u64, through: u64, state: &str) -> TypedRow {
    let text = |label: &str, value: String| Cell { label: label.into(), value: CellValue::Text(value) };
    TypedRow { key, cells: vec![text("fold", fold_handle(fold)), text("span", format!("t{from}–t{through}")), text("state", state.into())], verbs: Vec::new(), pinned: false }
}

pub(crate) fn fill(call: &Call<'_>, request: SectionRequest) -> Result<Answer, Refusal> {
    // The section rides the state part only; query frames omit FOLD and spend no budget.
    if request.part != Part::State {
        return Ok(Answer {
            output: output(&SectionAnswer::default()),
            ..Answer::default()
        });
    }
    // The reader's own rows: those its own act wrote, at the call's place.
    let reader = call.cx.for_whom.id;
    let own = |row: &Row| row.place.is_inside(&call.cx.place) && row.stamp.who == reader;
    let mut rows = Vec::new();
    for (_, row) in call.view.scan(&kinds::PENDING, &[]) {
        if let (true, Ok(pending)) = (own(&row) && row.kind == kinds::PENDING, row.read_in_form::<PendingRow>()) {
            if let Some(first) = pending.sources.first() {
                rows.push(line(first.clone(), pending.mark.fold, pending.mark.from, pending.mark.through, "pending"));
            }
        }
    }
    for (_, row) in call.view.scan(&kinds::STUB, &[]) {
        if let (true, Ok(stub)) = (own(&row) && row.kind == kinds::STUB, row.read_in_form::<StubRow>()) {
            let state = if stub.unfolds.is_empty() { "folded" } else { "unfolded" };
            if let Some(first) = stub.sources.first() {
                rows.push(line(first.clone(), stub.record.fold, stub.record.from, stub.record.through, state));
            }
        }
    }
    let count = |state: &str| rows.iter().filter(|row| matches!(&row.cells[2].value, CellValue::Text(value) if value == state)).count() as u64;
    let counts = ["pending", "folded", "unfolded"].iter().map(|state| Count { label: (*state).into(), count: count(state), rows: Vec::new() }).filter(|count| count.count > 0).collect();
    let total = rows.len() as u64;
    rows.sort_by(|a, b| a.key.cmp(&b.key));
    if let Some(after) = &request.after {
        rows.retain(|row| &row.key > after);
    }
    // Folded on the state part, it shows its counts and the rows it keeps open.
    if request.layout.folded {
        rows.retain(|row| request.layout.keep.contains(&row.key));
    }
    rows.truncate(request.rows_max as usize);
    Ok(Answer { output: output(&SectionAnswer { rows, total, counts }), ..Answer::default() })
}
