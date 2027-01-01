//! Notes are requested after the decision and cannot change it. The decision's
//! clock must cover the entire note budget before the writer can run.

use crate::state::cut_text;

/// The note: `write`'s text when the budget fits in `left_ms` and it gives a usable one, else `template`.
pub fn note(template: String, left_ms: u64, budget_ms: u64, write: impl FnOnce(u64) -> Option<String>) -> String {
    if left_ms < budget_ms {
        return template;
    }
    write(budget_ms).filter(|text| !text.trim().is_empty()).unwrap_or(template)
}

/// The task's text a note's call reads.
pub fn note_task(task: &str, task_max_bytes: usize) -> &str {
    cut_text(task, Some(task_max_bytes))
}
