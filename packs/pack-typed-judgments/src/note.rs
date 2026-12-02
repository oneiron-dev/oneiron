//! The note beside an answer (PORT of the old `D/notes.rs`, FIX 3040 and 654). Kept: the answer is decided before
//! its note is asked, and a note never changes it; a model's note is asked only when its whole budget
//! (`judge.note.budget_ms`) fits in the time the decision left, so it never holds a decision past its clock; with no
//! model bound, a failed call or nothing usable, the template the decision gives stands; a task's text is cut to
//! `judge.note.task_max_bytes` on a character boundary. Replaced: the read of the clock (the time left is handed in).
//! The prompts of a critic review, a seat pick and a hold are their callers' own and are not carried.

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
